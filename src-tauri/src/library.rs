//! Escaneo de la biblioteca: recorrer carpetas, identificar con TMDb, cachear imágenes y notas.
//! También las acciones sueltas sobre fichas: identificar a mano, añadir y actualizar.

use crate::tmdb::{self, Candidate, Details, Tmdb};
use crate::parse;
use crate::{AppState, db, frames, imdb, scanner};
use anyhow::{Result, anyhow, bail};
use futures::StreamExt;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// `scanning` | `matching` | `refreshing` | `frames` | `ratings` | `done` | `error`
    pub phase: &'static str,
    pub current: usize,
    pub total: usize,
    pub message: Option<String>,
}

pub fn emit(app: &AppHandle, phase: &'static str, current: usize, total: usize, message: Option<String>) {
    let _ = app.emit("scan-progress", Progress { phase, current, total, message });
}

/// Aviso para el usuario (se muestra como notificación en la interfaz).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    /// `pendingAvailable` | `alreadyWatched` | `transferDone` | `transferError` | `markedWatched` | `askFinished`
    pub kind: &'static str,
    pub title: String,
    pub item_id: Option<i64>,
    pub detail: Option<String>,
}

pub fn notice(app: &AppHandle, kind: &'static str, title: String, item_id: Option<i64>, detail: Option<String>) {
    let _ = app.emit("notice", Notice { kind, title, item_id, detail });
}

/// Avisa a la interfaz de que hay datos nuevos, como mucho una vez por segundo.
struct ChangeNotifier {
    app: AppHandle,
    last: Mutex<Instant>,
}

impl ChangeNotifier {
    fn notify(&self, force: bool) {
        let mut last = self.last.lock().unwrap();
        if force || last.elapsed() > Duration::from_millis(1000) {
            *last = Instant::now();
            let _ = self.app.emit("library-changed", ());
        }
    }
}

/// Idioma de los datos de TMDb: el elegido en Ajustes o, en "Automático", el que corresponde al
/// idioma de la interfaz (lo apunta la interfaz en `metadataLanguageAuto`).
fn metadata_language(settings: &HashMap<String, String>) -> String {
    let get = |k: &str| settings.get(k).filter(|v| !v.is_empty() && *v != "auto").cloned();
    get("metadataLanguage").or_else(|| get("metadataLanguageAuto")).unwrap_or_else(|| "en-US".into())
}

/// Cliente de TMDb con la clave guardada, y el idioma de los datos.
pub fn client(app: &AppHandle) -> Result<(Tmdb, String)> {
    let state = app.state::<AppState>();
    let settings = db::settings(&state.db())?;
    let key = settings.get("tmdbKey").filter(|k| !k.is_empty()).ok_or_else(|| anyhow!("tmdb_no_key"))?;
    Ok((Tmdb::new(state.http.clone(), key), metadata_language(&settings)))
}

/// Cada cuánto se vuelven a pedir a TMDb las recomendaciones de un título: apenas cambian.
const RECS_FRESH: Duration = Duration::from_secs(3 * 24 * 3600);

/// Recomendaciones de TMDb para un título, guardadas en la caché: Inicio las enseña cada vez que se
/// abre. Sin conexión valen las últimas que hubiera.
pub async fn recommendations(app: &AppHandle, kind: &str, tmdb_id: i64) -> Result<Vec<Candidate>> {
    let (client, language) = client(app)?;
    let dir = app.state::<AppState>().cache_dir.join("recs");
    let path = dir.join(format!("{kind}-{tmdb_id}-{language}.json"));
    let saved = || -> Option<Vec<Candidate>> { serde_json::from_slice(&std::fs::read(&path).ok()?).ok() };
    let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
    if age.is_some_and(|a| a < RECS_FRESH)
        && let Some(list) = saved()
    {
        return Ok(list);
    }
    match client.recommendations(kind, tmdb_id, &language).await {
        Ok(list) => {
            let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, serde_json::to_vec(&list)?));
            if let Err(e) = written {
                eprintln!("[recs] {e}");
            }
            Ok(list)
        }
        Err(e) => saved().ok_or(e),
    }
}

pub async fn scan(app: AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let (libraries, settings) = {
        let conn = state.db();
        (db::libraries(&conn)?, db::settings(&conn)?)
    };
    let key = settings.get("tmdbKey").cloned().unwrap_or_default();
    let language = metadata_language(&settings);
    let notifier = Arc::new(ChangeNotifier { app: app.clone(), last: Mutex::new(Instant::now()) });

    // 1. Recorrer carpetas y sincronizar la tabla de archivos.
    for (i, lib) in libraries.iter().enumerate() {
        emit(&app, "scanning", i, libraries.len(), Some(lib.path.clone()));
        let known = known_paths(&state.db())?;
        let (scanned, inner) = (lib.clone(), nested(lib, &libraries));
        let found = tauri::async_runtime::spawn_blocking(move || read_folder(&scanned, inner, &known)).await?;
        if let Some(found) = found {
            sync_files(&state.db(), lib, &found)?;
        }
    }
    notifier.notify(true);

    // 2. Identificar archivos nuevos o sin coincidencia.
    let pending = files_to_match(&state.db(), !key.is_empty())?;
    if !pending.is_empty() {
        let total = pending.len();
        let done = Arc::new(AtomicUsize::new(0));
        let client = (!key.is_empty()).then(|| Tmdb::new(state.http.clone(), &key));
        let unauthorized = Arc::new(std::sync::atomic::AtomicBool::new(false));
        emit(&app, "matching", 0, total, None);
        futures::stream::iter(pending)
            .map(|file| {
                let app = app.clone();
                let client = client.clone();
                let language = language.clone();
                let done = done.clone();
                let notifier = notifier.clone();
                let unauthorized = unauthorized.clone();
                async move {
                    let title = file.title.clone();
                    let client = client.filter(|_| !unauthorized.load(Ordering::Relaxed));
                    if let Err(e) = match_file(&app, client.as_ref(), &language, file).await {
                        if e.to_string() == "tmdb_unauthorized" {
                            unauthorized.store(true, Ordering::Relaxed);
                        }
                        eprintln!("[scan] {title}: {e:#}");
                    }
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    emit(&app, "matching", n, total, Some(title));
                    notifier.notify(false);
                }
            })
            .buffer_unordered(6)
            .collect::<Vec<()>>()
            .await;
        if unauthorized.load(Ordering::Relaxed) {
            emit(&app, "error", 0, 0, Some("tmdb_unauthorized".into()));
        }
    }

    // 2b. Series: se identifica cada serie una vez (no cada episodio).
    let groups = series_to_match(&state.db(), !key.is_empty())?;
    if !groups.is_empty() {
        let total = groups.len();
        let client = (!key.is_empty()).then(|| Tmdb::new(state.http.clone(), &key));
        emit(&app, "matching", 0, total, None);
        for (n, group) in groups.into_iter().enumerate() {
            let title = group.title.clone();
            if let Err(e) = match_series(&app, client.as_ref(), &language, group).await {
                eprintln!("[scan] serie {title}: {e:#}");
                if e.to_string() == "tmdb_unauthorized" {
                    emit(&app, "error", 0, 0, Some("tmdb_unauthorized".into()));
                    break;
                }
            }
            emit(&app, "matching", n + 1, total, Some(title));
            notifier.notify(false);
        }
    }

    // 3. Fichas descargadas en otro idioma (se ha cambiado el de la información o el de la
    //    interfaz en "Automático"): título, sinopsis, géneros y póster en el idioma nuevo.
    if !key.is_empty() {
        let stale = items_to_refresh(&state.db(), Some(&language))?;
        if !stale.is_empty() {
            let client = Tmdb::new(state.http.clone(), &key);
            refresh_items(&app, &client, &language, stale, &notifier).await;
        }
    }

    // 3b. Series en emisión: se actualiza la ficha cada pocos días para enterarse de episodios nuevos.
    if !key.is_empty() {
        let ongoing = ongoing_series(&state.db())?;
        if !ongoing.is_empty() {
            let client = Tmdb::new(state.http.clone(), &key);
            refresh_items(&app, &client, &language, ongoing, &notifier).await;
        }
    }
    if let Err(e) = new_episode_notices(&app) {
        eprintln!("[scan] episodios nuevos: {e:#}");
    }

    // 4. Imágenes que falten (p. ej. si se cortó la conexión en un escaneo anterior).
    download_missing_images(&app).await;

    // 5. Fotograma del vídeo para las que no tienen póster o fondo (las sin identificar, sobre todo).
    if let Err(e) = frames::missing(&app).await {
        eprintln!("[scan] fotogramas: {e:#}");
    }

    // 6. Notas de IMDb.
    emit(&app, "ratings", 0, 0, None);
    if let Err(e) = update_imdb_ratings(&app, None).await {
        eprintln!("[scan] notas de IMDb: {e:#}");
    }

    db::prune_orphans(&state.db())?;
    notifier.notify(true);
    emit(&app, "done", 0, 0, None);
    Ok(())
}

/// Vuelve a descargar la ficha de todas las películas identificadas (p. ej. tras cambiar el
/// idioma de los datos). Respeta las identificaciones hechas a mano.
pub async fn refresh_all(app: AppHandle) -> Result<()> {
    let (client, language) = client(&app)?;
    let items = items_to_refresh(&app.state::<AppState>().db(), None)?;
    let notifier = Arc::new(ChangeNotifier { app: app.clone(), last: Mutex::new(Instant::now()) });
    refresh_items(&app, &client, &language, items, &notifier).await;
    emit(&app, "ratings", 0, 0, None);
    if let Err(e) = update_imdb_ratings(&app, None).await {
        eprintln!("[refresh] notas de IMDb: {e:#}");
    }
    notifier.notify(true);
    emit(&app, "done", 0, 0, None);
    Ok(())
}

/// Películas identificadas que hay que volver a descargar: todas o, con `not_in`, las que se
/// descargaron en otro idioma.
fn items_to_refresh(conn: &Connection, not_in: Option<&str>) -> Result<Vec<(i64, i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, tmdb_id, title, kind FROM items
         WHERE tmdb_id IS NOT NULL AND (?1 IS NULL OR COALESCE(meta_language, '') != ?1)",
    )?;
    Ok(stmt.query_map([not_in], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// Series que no han terminado y cuya ficha tiene más de 3 días, y las que se quedaron a medias (sin fecha: alguna
/// temporada no se pudo descargar).
fn ongoing_series(conn: &Connection) -> Result<Vec<(i64, i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, tmdb_id, title, kind FROM items
         WHERE kind = 'series' AND tmdb_id IS NOT NULL
           AND (updated_at IS NULL
                OR (COALESCE(status, '') NOT IN ('Ended', 'Canceled') AND updated_at < datetime('now', '-3 days')))",
    )?;
    Ok(stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?)
}

/// Episodios ya emitidos que no tienes en disco y de los que aún no se ha avisado. Se avisa solo de
/// los recientes (últimos 14 días); los antiguos se apuntan sin aviso para no llenar la pantalla.
pub fn new_episode_notices(app: &AppHandle) -> Result<()> {
    let fresh: Vec<(i64, String, i64, i64, bool)> = {
        let state = app.state::<AppState>();
        let conn = state.db();
        let mut stmt = conn.prepare(
            "SELECT e.item_id, i.title, e.season, e.episode, e.air_date >= date('now', '-14 days')
             FROM episodes e JOIN items i ON i.id = e.item_id
             WHERE e.season > 0 AND e.air_date IS NOT NULL AND e.air_date <= date('now')
               AND NOT EXISTS (SELECT 1 FROM files f WHERE f.item_id = e.item_id AND f.season = e.season
                                 AND e.episode BETWEEN f.episode AND COALESCE(f.episode_end, f.episode))
               AND NOT EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = e.item_id
                                 AND w.season = e.season AND w.episode = e.episode)
               AND NOT EXISTS (SELECT 1 FROM episode_notices n WHERE n.item_id = e.item_id
                                 AND n.season = e.season AND n.episode = e.episode)
             ORDER BY i.title, e.season, e.episode",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
        let rows: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        let tx = conn.unchecked_transaction()?;
        for (item, _, season, episode, _) in &rows {
            tx.execute(
                "INSERT OR IGNORE INTO episode_notices (item_id, season, episode) VALUES (?1, ?2, ?3)",
                rusqlite::params![item, season, episode],
            )?;
        }
        tx.commit()?;
        rows
    };
    // Un aviso por serie (con el primero de los nuevos).
    let mut seen = HashSet::new();
    for (item, title, season, episode, recent) in fresh {
        if recent && seen.insert(item) {
            notice(app, "newEpisode", format!("{title} · S{season:02}E{episode:02}"), Some(item), None);
        }
    }
    Ok(())
}

/// Vuelve a descargar la ficha de esas películas (con el progreso en la esquina).
async fn refresh_items(app: &AppHandle, client: &Tmdb, language: &str, items: Vec<(i64, i64, String, String)>, notifier: &Arc<ChangeNotifier>) {
    let total = items.len();
    let done = Arc::new(AtomicUsize::new(0));
    emit(app, "refreshing", 0, total, None);
    futures::stream::iter(items)
        .map(|(id, tmdb_id, title, kind)| {
            let (app, client, language, done, notifier) =
                (app.clone(), client.clone(), language.to_string(), done.clone(), notifier.clone());
            async move {
                if let Err(e) = store_details(&app, &client, &kind, tmdb_id, &language, None, Some(id), no_link).await {
                    eprintln!("[refresh] {title}: {e:#}");
                }
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                emit(&app, "refreshing", n, total, Some(title));
                notifier.notify(false);
            }
        })
        .buffer_unordered(6)
        .collect::<Vec<()>>()
        .await;
}

/// Añade una carpeta a la biblioteca. Puede estar dentro de otra (p. ej. la de series dentro de la de vídeos), pero no
/// si las dos son de lo mismo: ya se está mirando.
pub fn add_folder(conn: &Connection, path: &str, kind: &str) -> Result<()> {
    let mut path = path.trim_end_matches(['\\', '/']).to_string();
    // "D:" a secas es la carpeta actual de esa unidad, no su raíz.
    if path.ends_with(':') {
        path.push('\\');
    }
    let known = db::libraries(conn)?.into_iter().any(|l| {
        scanner::is_inside(&path, &l.path) && (l.kind == kind || scanner::is_inside(&l.path, &path))
    });
    if known {
        bail!("folder_known");
    }
    conn.execute("INSERT INTO libraries (path, kind) VALUES (?1, ?2)", [path.as_str(), kind])?;
    Ok(())
}

/// Las demás carpetas de la biblioteca que están dentro de esta. Cada archivo es de la carpeta más concreta.
fn nested(lib: &db::Library, all: &[db::Library]) -> Vec<String> {
    all.iter()
        .filter(|l| l.id != lib.id && scanner::is_inside(&l.path, &lib.path) && !scanner::is_inside(&lib.path, &l.path))
        .map(|l| l.path.clone())
        .collect()
}

/// Rutas de todos los archivos conocidos, en minúsculas.
fn known_paths(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT path FROM files")?;
    let paths = stmt.query_map([], |r| Ok(r.get::<_, String>(0)?.to_lowercase()))?;
    Ok(paths.collect::<rusqlite::Result<_>>()?)
}

/// Lo que hay en el disco de una carpeta de la biblioteca.
struct Found {
    walk: scanner::Walk,
    /// Pistas (nombre, `.nfo`, `.txt`) de los vídeos que no se conocían, por ruta en minúsculas.
    hints: HashMap<String, scanner::Hints>,
    nested: Vec<String>,
}

/// Recorre una carpeta y lee las pistas de los vídeos nuevos. Aparte de la base de datos: en una unidad de red
/// tarda, y mientras tanto el resto de la app tiene que poder usarla. `None` si la carpeta no está disponible
/// (disco desconectado): se conserva lo que hay en vez de darlo todo por borrado.
fn read_folder(lib: &db::Library, nested: Vec<String>, known: &HashSet<String>) -> Option<Found> {
    let root = Path::new(&lib.path);
    if !root.is_dir() {
        return None;
    }
    let mut walk = scanner::walk(root, lib.kind == "series", &nested);
    if walk.unsure {
        let seen: HashSet<String> = walk.videos.iter().map(|v| v.path.to_string_lossy().to_lowercase()).collect();
        for path in known.iter().filter(|p| !seen.contains(*p) && scanner::is_inside(p, &lib.path)) {
            let gone = std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            if !gone {
                walk.failed.push(path.clone());
            }
        }
    }
    let hints = walk
        .videos
        .iter()
        .map(|v| (v.path.to_string_lossy().to_lowercase(), v))
        // En series no se usan: se identifica la serie entera por su carpeta.
        .filter(|(key, _)| lib.kind != "series" && !known.contains(key))
        .map(|(key, v)| (key, scanner::hints(&v.path, root, &walk)))
        .collect();
    // Otra vez: el disco se ha podido desconectar mientras se recorría.
    root.is_dir().then_some(Found { walk, hints, nested })
}

/// Un archivo de los que ya están en la base de datos.
struct Known {
    id: i64,
    size: i64,
    mtime: i64,
    has_subs: bool,
    library: Option<i64>,
    /// Tipo de su carpeta de la biblioteca (`movies` | `series`).
    kind: Option<String>,
}

fn sync_files(conn: &Connection, lib: &db::Library, found: &Found) -> Result<()> {
    let (root, walk) = (Path::new(&lib.path), &found.walk);
    let mut known: HashMap<String, Known> = HashMap::new();
    {
        // Los de todas las carpetas: con una dentro de otra, el archivo puede estar apuntado en la de fuera.
        let mut stmt = conn.prepare(
            "SELECT f.path, f.id, f.size, f.mtime, f.has_subs, f.library_id, l.kind
             FROM files f LEFT JOIN libraries l ON l.id = f.library_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?.to_lowercase(),
                Known {
                    id: r.get(1)?,
                    size: r.get(2)?,
                    mtime: r.get(3)?,
                    has_subs: r.get(4)?,
                    library: r.get(5)?,
                    kind: r.get(6)?,
                },
            ))
        })?;
        for row in rows {
            let (path, file) = row?;
            known.insert(path, file);
        }
    }
    // En el primer escaneo, la fecha de añadido es la de modificación del archivo, como en el
    // K-Movies 4.0 (así se conserva el orden de "añadidas recientemente"). Después, la actual.
    let first_scan = lib.last_scan.is_none();
    let tx = conn.unchecked_transaction()?;
    for video in &walk.videos {
        let path = video.path.to_string_lossy().into_owned();
        let key = path.to_lowercase();
        let has_subs = walk.has_subs(&video.path);
        match known.remove(&key) {
            Some(f) => {
                if f.size != video.size as i64 || f.mtime != video.mtime || f.has_subs != has_subs {
                    tx.execute(
                        "UPDATE files SET size = ?2, mtime = ?3, has_subs = ?4 WHERE id = ?1",
                        params![f.id, video.size as i64, video.mtime, has_subs],
                    )?;
                }
                if f.library != Some(lib.id) {
                    adopt(&tx, lib, &f, video)?;
                }
            }
            None if lib.kind == "series" => {
                let e = parse::parse_episode_path(&video.path, root);
                tx.execute(
                    "INSERT INTO files (library_id, path, size, mtime, parsed_title, parsed_year, has_subs, season, episode,
                                        episode_end, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                             CASE WHEN ?11 THEN datetime(?4, 'unixepoch') ELSE datetime('now') END)",
                    params![
                        lib.id, path, video.size as i64, video.mtime, e.title, e.year, has_subs, e.season, e.episode,
                        e.episode_end, first_scan && video.mtime > 0
                    ],
                )?;
            }
            None => {
                let read;
                let h = match found.hints.get(&key) {
                    Some(h) => h,
                    // Se conocía al empezar a recorrer la carpeta y ya no.
                    None => {
                        read = scanner::hints(&video.path, root, walk);
                        &read
                    }
                };
                tx.execute(
                    "INSERT INTO files (library_id, path, size, mtime, parsed_title, parsed_year, hint_imdb, hint_tmdb, has_subs, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                             CASE WHEN ?10 THEN datetime(?4, 'unixepoch') ELSE datetime('now') END)",
                    params![
                        lib.id, path, video.size as i64, video.mtime, h.parsed.title, h.parsed.year,
                        h.imdb_id, h.tmdb_id, has_subs, first_scan && video.mtime > 0
                    ],
                )?;
            }
        }
    }
    // Los de esta carpeta que quedan en `known` ya no están en disco, menos los que no se han podido mirar y los que
    // ahora le tocan a otra carpeta de la biblioteca.
    for (path, f) in &known {
        if f.library == Some(lib.id) && !walk.is_unknown(path) && !found.nested.iter().any(|n| scanner::is_inside(path, n)) {
            tx.execute("DELETE FROM files WHERE id = ?1", [f.id])?;
        }
    }
    tx.execute("UPDATE libraries SET last_scan = datetime('now') WHERE id = ?1", [lib.id])?;
    tx.commit()?;
    Ok(())
}

/// Un archivo que estaba apuntado en otra carpeta de la biblioteca (una dentro de otra) pasa a esta. Si las dos son
/// de lo mismo conserva su ficha; si no (estaba como película y es un episodio, o al revés), se identifica de nuevo.
fn adopt(conn: &Connection, lib: &db::Library, file: &Known, video: &scanner::Video) -> Result<()> {
    conn.execute("UPDATE files SET library_id = ?2 WHERE id = ?1", [file.id, lib.id])?;
    if file.kind.as_deref().is_none_or(|k| k == lib.kind) {
        return Ok(());
    }
    let root = Path::new(&lib.path);
    if lib.kind == "series" {
        let e = parse::parse_episode_path(&video.path, root);
        conn.execute(
            "UPDATE files SET item_id = NULL, parsed_title = ?2, parsed_year = ?3, season = ?4, episode = ?5, episode_end = ?6
             WHERE id = ?1",
            params![file.id, e.title, e.year, e.season, e.episode, e.episode_end],
        )?;
    } else {
        let p = parse::parse_path(&video.path, root);
        conn.execute(
            "UPDATE files SET item_id = NULL, parsed_title = ?2, parsed_year = ?3, season = NULL, episode = NULL, episode_end = NULL
             WHERE id = ?1",
            params![file.id, p.title, p.year],
        )?;
    }
    Ok(())
}

struct PendingFile {
    id: i64,
    item_id: Option<i64>,
    title: String,
    year: Option<i32>,
    hint_imdb: Option<String>,
    hint_tmdb: Option<i64>,
}

/// Archivos sin item, y (si hay clave) archivos cuyo item aún no se ha buscado en TMDb.
fn files_to_match(conn: &Connection, with_key: bool) -> Result<Vec<PendingFile>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.item_id, f.parsed_title, f.parsed_year, f.hint_imdb, f.hint_tmdb
         FROM files f LEFT JOIN items i ON i.id = f.item_id LEFT JOIN libraries l ON l.id = f.library_id
         WHERE COALESCE(l.kind, 'movies') != 'series'
           AND (f.item_id IS NULL OR (?1 AND i.matched = 0 AND i.match_failed = 0))",
    )?;
    let rows = stmt.query_map([with_key], |r| {
        Ok(PendingFile {
            id: r.get(0)?,
            item_id: r.get(1)?,
            title: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            year: r.get(3)?,
            hint_imdb: r.get(4)?,
            hint_tmdb: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

async fn match_file(app: &AppHandle, client: Option<&Tmdb>, language: &str, file: PendingFile) -> Result<()> {
    let state = app.state::<AppState>();
    let Some(client) = client else {
        // Sin clave de TMDb: la película aparece igualmente, con el título del archivo.
        if file.item_id.is_none() {
            let conn = state.db();
            let item = insert_placeholder(&conn, "movie", &file.title, file.year, file.hint_imdb.as_deref())?;
            conn.execute("UPDATE files SET item_id = ?2 WHERE id = ?1", params![file.id, item])?;
        }
        return Ok(());
    };

    let mut tmdb_id = file.hint_tmdb;
    if tmdb_id.is_none()
        && let Some(imdb) = &file.hint_imdb
    {
        tmdb_id = client.find_by_imdb(imdb).await?;
    }
    if tmdb_id.is_none() && !file.title.is_empty() {
        let candidates = client.search(&file.title, file.year, language).await?;
        tmdb_id = tmdb::best_match(&candidates, &file.title, file.year);
    }

    let Some(tmdb_id) = tmdb_id else {
        let conn = state.db();
        match file.item_id {
            Some(item) => conn.execute("UPDATE items SET match_failed = 1 WHERE id = ?1", [item])?,
            None => {
                let item = insert_placeholder(&conn, "movie", &file.title, file.year, file.hint_imdb.as_deref())?;
                conn.execute("UPDATE items SET match_failed = 1 WHERE id = ?1", [item])?;
                conn.execute("UPDATE files SET item_id = ?2 WHERE id = ?1", params![file.id, item])?
            }
        };
        return Ok(());
    };

    // ¿Ya la conocíamos? (otra copia, una pendiente o una vista cuyo archivo se borró)
    let existing: Option<(i64, String, bool, i64)> = {
        // El archivo se enlaza sin soltar la base de datos: una ficha sin archivos ni historial la borra
        // cualquier limpieza que se cruce (`prune_orphans`).
        let conn = state.db();
        let found = conn
            .query_row(
                "SELECT id, title, watchlist, (SELECT COUNT(*) FROM history h WHERE h.item_id = items.id)
                 FROM items WHERE kind = 'movie' AND tmdb_id = ?1 AND matched > 0",
                [tmdb_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if let Some((item, _, watchlist, _)) = &found {
            assign_files(&conn, &[file.id], *item)?;
            if *watchlist {
                // Era una pendiente y ya la tienes: sale de Pendientes, como ofrecía el 4.0.
                conn.execute("UPDATE items SET watchlist = 0, watchlist_at = NULL WHERE id = ?1", [item])?;
            }
        }
        found
    };
    let Some((item, title, watchlist, watched)) = existing else {
        let link = |conn: &Connection, item: i64| assign_files(conn, &[file.id], item);
        store_details(app, client, "movie", tmdb_id, language, file.item_id, None, link).await?;
        return Ok(());
    };
    if watchlist {
        notice(app, "pendingAvailable", title.clone(), Some(item), None);
    }
    if watched > 0 {
        notice(app, "alreadyWatched", title, Some(item), None);
    }
    Ok(())
}

fn insert_placeholder(conn: &Connection, kind: &str, title: &str, year: Option<i32>, imdb: Option<&str>) -> Result<i64> {
    conn.execute("INSERT INTO items (kind, title, year, imdb_id) VALUES (?1, ?2, ?3, ?4)", params![kind, title, year, imdb])?;
    Ok(conn.last_insert_rowid())
}

/// Los archivos de una serie sin identificar (los de la misma carpeta van juntos).
pub struct SeriesGroup {
    title: String,
    year: Option<i32>,
    files: Vec<i64>,
    /// Ficha provisional que ya tenían (se reutiliza).
    item_id: Option<i64>,
}

fn series_to_match(conn: &Connection, with_key: bool) -> Result<Vec<SeriesGroup>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.item_id, COALESCE(f.parsed_title, ''), f.parsed_year
         FROM files f JOIN libraries l ON l.id = f.library_id LEFT JOIN items i ON i.id = f.item_id
         WHERE l.kind = 'series' AND (f.item_id IS NULL OR (?1 AND i.matched = 0 AND i.match_failed = 0))
         ORDER BY f.path",
    )?;
    let rows = stmt.query_map([with_key], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i32>>(3)?))
    })?;
    let mut groups: Vec<SeriesGroup> = Vec::new();
    for row in rows {
        let (id, item, title, year) = row?;
        let key = parse::normalize(&title);
        match groups.iter_mut().find(|g| parse::normalize(&g.title) == key && g.year == year) {
            Some(g) => {
                g.files.push(id);
                g.item_id = g.item_id.or(item);
            }
            None => groups.push(SeriesGroup { title, year, files: vec![id], item_id: item }),
        }
    }
    Ok(groups)
}

fn assign_files(conn: &Connection, files: &[i64], item: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for f in files {
        tx.execute("UPDATE files SET item_id = ?2 WHERE id = ?1", params![f, item])?;
    }
    tx.commit()?;
    Ok(())
}

/// Identifica una serie: si ya hay otro archivo suyo identificado (un episodio nuevo), va a esa
/// ficha; si no, se busca en TMDb por el nombre de la carpeta.
async fn match_series(app: &AppHandle, client: Option<&Tmdb>, language: &str, g: SeriesGroup) -> Result<()> {
    let state = app.state::<AppState>();
    {
        let conn = state.db();
        let known: Option<i64> = conn
            .query_row(
                "SELECT f.item_id FROM files f JOIN items i ON i.id = f.item_id
                 WHERE i.kind = 'series' AND f.parsed_title = ?1 COLLATE NOCASE AND f.parsed_year IS ?2
                   AND (i.matched > 0 OR ?3 OR i.match_failed = 1) LIMIT 1",
                params![g.title, g.year, client.is_none()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(item) = known {
            return assign_files(&conn, &g.files, item);
        }
    }
    let placeholder = |failed: bool| -> Result<()> {
        let conn = state.db();
        let item = match g.item_id {
            Some(id) => id,
            None => insert_placeholder(&conn, "series", &g.title, g.year, None)?,
        };
        if failed {
            conn.execute("UPDATE items SET match_failed = 1 WHERE id = ?1", [item])?;
        }
        assign_files(&conn, &g.files, item)
    };
    let Some(client) = client else { return placeholder(false) };
    let candidates = client.search_tv(&g.title, g.year, language).await?;
    let Some(tmdb_id) = tmdb::best_match(&candidates, &g.title, g.year) else { return placeholder(true) };
    {
        let conn = state.db();
        let existing: Option<i64> = conn
            .query_row("SELECT id FROM items WHERE kind = 'series' AND tmdb_id = ?1 AND matched > 0", [tmdb_id], |r| r.get(0))
            .optional()?;
        if let Some(item) = existing {
            return assign_files(&conn, &g.files, item);
        }
    }
    let link = |conn: &Connection, item: i64| assign_files(conn, &g.files, item);
    store_details(app, client, "series", tmdb_id, language, g.item_id, None, link).await?;
    Ok(())
}

/// Ficha completa de TMDb; en series, con los episodios de todas sus temporadas.
pub async fn fetch_details(client: &Tmdb, kind: &str, tmdb_id: i64, language: &str) -> Result<Details> {
    if kind != "series" {
        return client.details(tmdb_id, language).await;
    }
    let mut d = client.tv_details(tmdb_id, language).await?;
    if let Some(tv) = d.tv.as_mut() {
        let seasons = tv.seasons.clone();
        let results = futures::future::join_all(seasons.iter().map(|s| client.season(tmdb_id, *s, language))).await;
        for (season, r) in seasons.iter().zip(results) {
            match r {
                Ok(eps) => tv.episodes.extend(eps),
                // TMDb la anuncia pero aún no la tiene: volver a pedirla en cada escaneo no serviría de nada.
                Err(e) if tmdb::not_found(&e) => {}
                Err(e) => {
                    eprintln!("[tmdb] temporada {season} de {tmdb_id}: {e:#}");
                    tv.failed.push(*season);
                }
            }
        }
    }
    Ok(d)
}

/// Tipo de ficha de un item (`movie` | `series`).
pub fn item_kind(conn: &Connection, item_id: i64) -> Result<String> {
    Ok(conn.query_row("SELECT kind FROM items WHERE id = ?1", [item_id], |r| r.get(0))?)
}

/// Descarga la ficha de TMDb, la guarda y baja sus imágenes. Devuelve el id del item.
/// `reuse`: item provisional que pasa a ser esta película. `keep_match`: actualización de un
/// item existente (no cambia su nivel de coincidencia). `link` enlaza la ficha con lo suyo (archivos, historial,
/// Pendientes) nada más guardarla y sin soltar la base de datos: hasta entonces es una ficha huérfana, y si se
/// dejara para después de las imágenes la podría borrar otra acción.
#[allow(clippy::too_many_arguments)]
async fn store_details(
    app: &AppHandle,
    client: &Tmdb,
    kind: &str,
    tmdb_id: i64,
    language: &str,
    reuse: Option<i64>,
    keep_match: Option<i64>,
    link: impl FnOnce(&Connection, i64) -> Result<()>,
) -> Result<i64> {
    let details = fetch_details(client, kind, tmdb_id, language).await?;
    let item = {
        let state = app.state::<AppState>();
        let conn = state.db();
        let item = upsert_details(&conn, &details, language, 1, keep_match.or(reuse))?;
        link(&conn, item)?;
        item
    };
    download_images(app, item, &details).await;
    Ok(item)
}

/// Para `store_details` cuando la ficha ya estaba enlazada.
pub fn no_link(_: &Connection, _: i64) -> Result<()> {
    Ok(())
}

/// Guarda la ficha de TMDb. Si ya hay un item con ese `tmdb_id` lo actualiza; si no, reutiliza
/// `reuse` (el item provisional del archivo) o crea uno nuevo.
pub fn upsert_details(conn: &Connection, d: &Details, language: &str, matched: i64, reuse: Option<i64>) -> Result<i64> {
    let tx = conn.unchecked_transaction()?;
    let by_tmdb: Option<i64> = tx
        .query_row("SELECT id FROM items WHERE kind = ?2 AND tmdb_id = ?1", params![d.tmdb_id, d.kind], |r| r.get(0))
        .optional()?;
    let id = match by_tmdb.or(reuse) {
        Some(id) => id,
        None => {
            tx.execute("INSERT INTO items (title, kind) VALUES (?1, ?2)", params![&d.title, d.kind])?;
            tx.last_insert_rowid()
        }
    };
    let json = |v: &Vec<String>| serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
    // Si el item era otra película (identificación corregida), se descartan su póster, fondo y
    // nota antiguos. En SQLite todas las expresiones ven los valores previos de la fila.
    tx.execute(
        "UPDATE items SET
            imdb_id = CASE WHEN tmdb_id = ?2 OR tmdb_id IS NULL THEN COALESCE(?3, imdb_id) ELSE ?3 END,
            imdb_rating = CASE WHEN tmdb_id = ?2 OR tmdb_id IS NULL THEN imdb_rating END,
            imdb_votes = CASE WHEN tmdb_id = ?2 OR tmdb_id IS NULL THEN imdb_votes END,
            poster = CASE WHEN tmdb_id = ?2 THEN poster END,
            backdrop = CASE WHEN tmdb_id = ?2 THEN backdrop END,
            tmdb_id = ?2, title = ?4, original_title = ?5, year = ?6,
            release_date = ?7, runtime = ?8, overview = ?9, tagline = ?10, certification = ?11,
            original_language = ?12, genres = ?13, countries = ?14, languages = ?15, tmdb_rating = ?16,
            tmdb_votes = ?17, trailer_key = ?18, poster_url = ?19, backdrop_url = ?20,
            matched = MAX(matched, ?21), match_failed = 0, meta_language = ?22, updated_at = datetime('now'),
            kind = ?23, status = ?24, season_count = ?25, episode_total = ?26
         WHERE id = ?1",
        params![
            id, d.tmdb_id, d.imdb_id, d.title, d.original_title, d.year, d.release_date, d.runtime, d.overview,
            d.tagline, d.certification, d.original_language, json(&d.genres), json(&d.countries),
            json(&d.languages), d.rating, d.votes, d.trailer_key, d.poster_path, d.backdrop_path, matched, language,
            d.kind, d.tv.as_ref().and_then(|t| t.status.clone()), d.tv.as_ref().and_then(|t| t.season_count),
            d.tv.as_ref().and_then(|t| t.episode_total)
        ],
    )?;
    if let Some(tv) = &d.tv {
        // Los de una temporada que no se ha podido descargar se quedan como estaban, y la ficha sin fecha para
        // volver a intentarlo en el próximo escaneo.
        let failed = serde_json::to_string(&tv.failed)?;
        tx.execute(
            "DELETE FROM episodes WHERE item_id = ?1 AND season NOT IN (SELECT value FROM json_each(?2))",
            params![id, failed],
        )?;
        if !tv.failed.is_empty() {
            tx.execute("UPDATE items SET updated_at = NULL WHERE id = ?1", [id])?;
        }
        for e in &tv.episodes {
            tx.execute(
                "INSERT OR REPLACE INTO episodes (item_id, season, episode, title, overview, air_date, runtime, still_url, rating)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, e.season, e.episode, e.title, e.overview, e.air_date, e.runtime, e.still_path, e.rating],
            )?;
        }
    }
    tx.execute("DELETE FROM item_people WHERE item_id = ?1", [id])?;
    for (role, people) in [("director", &d.directors), ("cast", &d.cast)] {
        for (ord, p) in people.iter().enumerate() {
            let person: i64 = tx.query_row(
                "INSERT INTO people (tmdb_id, name, profile_url) VALUES (?1, ?2, ?3)
                 ON CONFLICT(tmdb_id) DO UPDATE SET name = excluded.name, profile_url = excluded.profile_url
                 RETURNING id",
                params![p.tmdb_id, p.name, p.profile_path],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO item_people (item_id, person_id, role, character, ord) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, person, role, p.character, ord as i64],
            )?;
        }
    }
    tx.commit()?;
    Ok(id)
}

/// Pasa archivos, historial, progreso y "Pendiente" de `from` a `into` y borra `from`.
fn merge_items(conn: &Connection, from: i64, into: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE files SET item_id = ?2 WHERE item_id = ?1", [from, into])?;
    tx.execute("UPDATE history SET item_id = ?2 WHERE item_id = ?1", [from, into])?;
    tx.execute("UPDATE OR IGNORE episode_watches SET item_id = ?2 WHERE item_id = ?1", [from, into])?;
    tx.execute(
        "INSERT OR IGNORE INTO playback (item_id, file_id, position, duration, updated_at)
         SELECT ?2, file_id, position, duration, updated_at FROM playback WHERE item_id = ?1",
        [from, into],
    )?;
    tx.execute(
        "UPDATE items SET watchlist = MAX(watchlist, (SELECT watchlist FROM items WHERE id = ?1)),
                          watchlist_at = COALESCE(watchlist_at, (SELECT watchlist_at FROM items WHERE id = ?1))
         WHERE id = ?2",
        [from, into],
    )?;
    tx.execute("DELETE FROM items WHERE id = ?1", [from])?;
    tx.commit()?;
    Ok(())
}

/// Corrige a mano la película de un item. Si esa película ya existía en otro item, se fusionan.
/// Devuelve el id con el que queda la película.
pub async fn identify(app: &AppHandle, item_id: i64, tmdb_id: i64) -> Result<i64> {
    let (client, language) = client(app)?;
    let kind = item_kind(&app.state::<AppState>().db(), item_id)?;
    let details = fetch_details(&client, &kind, tmdb_id, &language).await?;
    let state = app.state::<AppState>();
    let target = {
        let conn = state.db();
        let other: Option<i64> = conn
            .query_row(
                "SELECT id FROM items WHERE kind = ?3 AND tmdb_id = ?1 AND id != ?2",
                params![tmdb_id, item_id, kind],
                |r| r.get(0),
            )
            .optional()?;
        let target = upsert_details(&conn, &details, &language, 2, Some(other.unwrap_or(item_id)))?;
        if target != item_id {
            merge_items(&conn, item_id, target)?;
        }
        conn.execute("UPDATE items SET matched = 2 WHERE id = ?1", [target])?;
        target
    };
    download_images(app, target, &details).await;
    if let Some(imdb) = details.imdb_id {
        let _ = update_imdb_ratings(app, Some(vec![imdb])).await;
    }
    let _ = app.emit("library-changed", ());
    Ok(target)
}

/// Corrige la película de un solo archivo (p. ej. dos películas distintas que se llamaban igual
/// y acabaron en la misma ficha). Si es el único archivo de su ficha, equivale a `identify`.
pub async fn identify_file(app: &AppHandle, file_id: i64, tmdb_id: i64) -> Result<i64> {
    let (item_id, siblings): (i64, i64) = app.state::<AppState>().db().query_row(
        "SELECT item_id, (SELECT COUNT(*) FROM files g WHERE g.item_id = f.item_id) FROM files f WHERE id = ?1",
        [file_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if siblings <= 1 || item_kind(&app.state::<AppState>().db(), item_id)? == "series" {
        return identify(app, item_id, tmdb_id).await;
    }
    let (client, language) = client(app)?;
    let details = client.details(tmdb_id, &language).await?;
    let state = app.state::<AppState>();
    let target = {
        let conn = state.db();
        // Sin `reuse`: si la película no existía se crea una ficha nueva para este archivo.
        let target = upsert_details(&conn, &details, &language, 2, None)?;
        conn.execute("UPDATE files SET item_id = ?2 WHERE id = ?1", [file_id, target])?;
        conn.execute("UPDATE items SET matched = 2 WHERE id = ?1", [target])?;
        target
    };
    download_images(app, target, &details).await;
    if let Some(imdb) = details.imdb_id {
        let _ = update_imdb_ratings(app, Some(vec![imdb])).await;
    }
    let _ = app.emit("library-changed", ());
    Ok(target)
}

/// Enlaza con `link` el item de esa película o serie de TMDb; si no existe, se crea antes (con su ficha e
/// imágenes). Devuelve el id y si es nuevo.
pub async fn ensure_item(
    app: &AppHandle,
    client: &Tmdb,
    language: &str,
    kind: &str,
    tmdb_id: i64,
    link: impl FnOnce(&Connection, i64) -> Result<()>,
) -> Result<(i64, bool)> {
    {
        let state = app.state::<AppState>();
        let conn = state.db();
        let existing: Option<i64> = conn
            .query_row("SELECT id FROM items WHERE kind = ?2 AND tmdb_id = ?1", params![tmdb_id, kind], |r| r.get(0))
            .optional()?;
        if let Some(id) = existing {
            link(&conn, id)?;
            return Ok((id, false));
        }
    }
    Ok((store_details(app, client, kind, tmdb_id, language, None, None, link).await?, true))
}

/// Añade una película que no está en disco, a Pendientes (`pending`) o a Vistas (`watched`).
pub async fn add(app: &AppHandle, tmdb_id: i64, list: &str, kind: &str) -> Result<i64> {
    let (client, language) = client(app)?;
    let link = |conn: &Connection, item: i64| -> Result<()> {
        if list == "watched" && kind == "series" {
            db::set_series_watched(conn, item, None, true)?;
        } else if list == "watched" {
            db::add_watch(conn, item, None, "manual")?;
        } else {
            conn.execute("UPDATE items SET watchlist = 1, watchlist_at = datetime('now') WHERE id = ?1", [item])?;
        }
        Ok(())
    };
    let (item, new) = ensure_item(app, &client, &language, kind, tmdb_id, link).await?;
    if new {
        let imdb: Option<String> = app.state::<AppState>().db().query_row("SELECT imdb_id FROM items WHERE id = ?1", [item], |r| r.get(0))?;
        if let Some(imdb) = imdb {
            let _ = update_imdb_ratings(app, Some(vec![imdb])).await;
        }
    }
    let _ = app.emit("library-changed", ());
    Ok(item)
}

/// Vuelve a descargar la ficha de un item ya identificado.
pub async fn refresh(app: &AppHandle, item_id: i64) -> Result<()> {
    let (client, language) = client(app)?;
    let tmdb_id: Option<i64> = app
        .state::<AppState>()
        .db()
        .query_row("SELECT tmdb_id FROM items WHERE id = ?1", [item_id], |r| r.get(0))?;
    let tmdb_id = tmdb_id.ok_or_else(|| anyhow!("not_identified"))?;
    let kind = item_kind(&app.state::<AppState>().db(), item_id)?;
    store_details(app, &client, &kind, tmdb_id, &language, None, Some(item_id), no_link).await?;
    let imdb: Option<String> =
        app.state::<AppState>().db().query_row("SELECT imdb_id FROM items WHERE id = ?1", [item_id], |r| r.get(0))?;
    if let Some(imdb) = imdb {
        let _ = update_imdb_ratings(app, Some(vec![imdb])).await;
    }
    let _ = app.emit("library-changed", ());
    Ok(())
}

/// Descarga una imagen de TMDb a la caché. Devuelve la ruta relativa a la caché.
pub async fn fetch_image(http: &reqwest::Client, cache_dir: &Path, remote: &str, size: &str, folder: &str) -> Option<String> {
    let name = remote.trim_start_matches('/');
    let rel = format!("{folder}/{name}");
    let dest = cache_dir.join(&rel);
    if dest.exists() {
        return Some(rel);
    }
    let resp = http.get(format!("{}/{size}/{name}", tmdb::IMAGE_BASE)).send().await.ok()?.error_for_status().ok()?;
    let bytes = resp.bytes().await.ok()?;
    if let Some(dir) = dest.parent() {
        tokio::fs::create_dir_all(dir).await.ok()?;
    }
    let tmp = dest.with_extension("part");
    tokio::fs::write(&tmp, &bytes).await.ok()?;
    tokio::fs::rename(&tmp, &dest).await.ok()?;
    Some(rel)
}

async fn download_images(app: &AppHandle, item: i64, d: &Details) {
    let state = app.state::<AppState>();
    let (http, cache) = (state.http.clone(), state.cache_dir.clone());
    let poster = match &d.poster_path {
        Some(p) => fetch_image(&http, &cache, p, "w500", "posters").await,
        None => None,
    };
    let backdrop = match &d.backdrop_path {
        Some(p) => fetch_image(&http, &cache, p, "w1280", "backdrops").await,
        None => None,
    };
    let _ = state.db().execute(
        "UPDATE items SET poster = COALESCE(?2, poster), backdrop = COALESCE(?3, backdrop) WHERE id = ?1",
        params![item, poster, backdrop],
    );
}

async fn download_missing_images(app: &AppHandle) {
    let state = app.state::<AppState>();
    let missing: Vec<(i64, Option<String>, Option<String>)> = {
        let conn = state.db();
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, CASE WHEN poster IS NULL THEN poster_url END, CASE WHEN backdrop IS NULL THEN backdrop_url END
             FROM items WHERE (poster IS NULL AND poster_url IS NOT NULL) OR (backdrop IS NULL AND backdrop_url IS NOT NULL)",
        ) else {
            return;
        };
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    };
    let (http, cache) = (state.http.clone(), state.cache_dir.clone());
    futures::stream::iter(missing)
        .map(|(id, poster_url, backdrop_url)| {
            let (http, cache, app) = (http.clone(), cache.clone(), app.clone());
            async move {
                let poster = match poster_url {
                    Some(p) => fetch_image(&http, &cache, &p, "w500", "posters").await,
                    None => None,
                };
                let backdrop = match backdrop_url {
                    Some(p) => fetch_image(&http, &cache, &p, "w1280", "backdrops").await,
                    None => None,
                };
                let _ = app.state::<AppState>().db().execute(
                    "UPDATE items SET poster = COALESCE(?2, poster), backdrop = COALESCE(?3, backdrop) WHERE id = ?1",
                    params![id, poster, backdrop],
                );
            }
        })
        .buffer_unordered(6)
        .collect::<Vec<()>>()
        .await;
}

/// Actualiza las notas de IMDb de `only` (o de todas las películas si es `None`).
pub async fn update_imdb_ratings(app: &AppHandle, only: Option<Vec<String>>) -> Result<()> {
    let state = app.state::<AppState>();
    let ids: Vec<String> = match only {
        Some(ids) => ids,
        None => {
            let conn = state.db();
            let mut stmt = conn.prepare("SELECT DISTINCT imdb_id FROM items WHERE imdb_id IS NOT NULL")?;
            stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        }
    };
    if ids.is_empty() {
        return Ok(());
    }
    let path = state.cache_dir.join("title.ratings.tsv.gz");
    imdb::ensure_dataset(&state.http, &path).await?;
    let ratings = tauri::async_runtime::spawn_blocking(move || imdb::lookup(&path, &ids)).await??;
    let conn = state.db();
    let tx = conn.unchecked_transaction()?;
    for (id, (rating, votes)) in ratings {
        tx.execute("UPDATE items SET imdb_rating = ?2, imdb_votes = ?3 WHERE imdb_id = ?1", params![id, rating, votes])?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmdb::{EpisodeInfo, TvInfo};
    use std::path::PathBuf;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        db::migrate_for_tests(&conn);
        conn
    }

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mediahub-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, file: &str) {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"video").unwrap();
    }

    fn add(conn: &Connection, path: &Path, kind: &str) {
        add_folder(conn, &path.to_string_lossy(), kind).unwrap();
    }

    /// Lo que hace `scan` con las carpetas.
    fn scan_folders(conn: &Connection) {
        let all = db::libraries(conn).unwrap();
        for lib in &all {
            if let Some(found) = read_folder(lib, nested(lib, &all), &known_paths(conn).unwrap()) {
                sync_files(conn, lib, &found).unwrap();
            }
        }
    }

    /// Los archivos que hay, como `carpeta/archivo tipo-de-biblioteca`.
    fn files(conn: &Connection) -> Vec<String> {
        conn.prepare("SELECT f.path, l.kind FROM files f JOIN libraries l ON l.id = f.library_id ORDER BY f.path")
            .unwrap()
            .query_map([], |r| {
                let (path, kind): (String, String) = (r.get(0)?, r.get(1)?);
                let mut parts: Vec<&str> = path.rsplit('\\').take(2).collect();
                parts.reverse();
                Ok(format!("{} {kind}", parts.join("/")))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn number(conn: &Connection, sql: &str) -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn finds_changes_and_new_subtitles() {
        let (conn, dir) = (conn(), tmp("changes"));
        write(&dir, "Pelis/A (2001).mkv");
        write(&dir, "Pelis/B (2002).mkv");
        add(&conn, &dir, "movies");
        scan_folders(&conn);
        assert_eq!(files(&conn), ["Pelis/A (2001).mkv movies", "Pelis/B (2002).mkv movies"]);
        assert_eq!(number(&conn, "SELECT SUM(has_subs) FROM files"), 0);

        std::fs::remove_file(dir.join("Pelis/A (2001).mkv")).unwrap();
        write(&dir, "Pelis/B (2002).es.srt");
        write(&dir, "Pelis/C (2003).mkv");
        let id = number(&conn, "SELECT id FROM files WHERE path LIKE '%B (2002).mkv'");
        scan_folders(&conn);
        assert_eq!(files(&conn), ["Pelis/B (2002).mkv movies", "Pelis/C (2003).mkv movies"]);
        assert_eq!(number(&conn, "SELECT id FROM files WHERE has_subs = 1"), id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_inside_another() {
        let (conn, dir) = (conn(), tmp("nested"));
        write(&dir, "Pelis/A (2001).mkv");
        write(&dir, "Pelis/Saga/B (2002).mkv");
        write(&dir, "Series/Una/Una S01E02.mkv");
        // Primero solo la de fuera, de películas: el episodio entra como película.
        add(&conn, &dir, "movies");
        scan_folders(&conn);
        conn.execute("INSERT INTO items (id, title, matched) VALUES (5, 'A mano', 2)", []).unwrap();
        conn.execute("UPDATE files SET item_id = 5", []).unwrap();
        // Ya se está mirando: ni la misma ni una de dentro del mismo tipo.
        for known in [dir.clone(), dir.join("Pelis")] {
            assert_eq!(add_folder(&conn, &known.to_string_lossy(), "movies").unwrap_err().to_string(), "folder_known");
        }
        // Pero sí la de series.
        add(&conn, &dir.join("Series"), "series");
        for _ in 0..2 {
            scan_folders(&conn);
            assert_eq!(files(&conn), ["Pelis/A (2001).mkv movies", "Saga/B (2002).mkv movies", "Una/Una S01E02.mkv series"]);
        }
        // El episodio se identifica de nuevo como tal; las películas conservan su ficha.
        assert_eq!(number(&conn, "SELECT COUNT(*) FROM files WHERE item_id = 5"), 2);
        assert_eq!(number(&conn, "SELECT season * 100 + episode FROM files WHERE item_id IS NULL"), 102);

        // Y al revés: la de dentro ya estaba (así podía quedar en versiones anteriores) y se añade una más amplia.
        conn.execute("INSERT INTO libraries (path, kind) VALUES (?1, 'movies')", [dir.join("Pelis").to_string_lossy()]).unwrap();
        scan_folders(&conn);
        assert_eq!(files(&conn).len(), 3);
        assert_eq!(number(&conn, "SELECT COUNT(*) FROM files WHERE item_id = 5"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_whole_drive_keeps_its_slash() {
        let conn = conn();
        add_folder(&conn, "Q:\\", "movies").unwrap();
        add_folder(&conn, "R:", "movies").unwrap();
        add_folder(&conn, "R:\\Series\\", "series").unwrap();
        let paths: Vec<String> = db::libraries(&conn).unwrap().into_iter().map(|l| l.path).collect();
        assert_eq!(paths, ["Q:\\", "R:\\", "R:\\Series"]);
    }

    /// Una carpeta que no se deja leer no es una carpeta vacía.
    #[test]
    fn an_unreadable_folder_is_not_an_empty_one() {
        let (conn, dir) = (conn(), tmp("denied"));
        write(&dir, "Saga/B (2002).mkv");
        write(&dir, "C (2003).mkv");
        add(&conn, &dir, "movies");
        scan_folders(&conn);
        std::fs::remove_file(dir.join("C (2003).mkv")).unwrap();
        let icacls = |args: &[&str]| assert!(std::process::Command::new("icacls").args(args).output().unwrap().status.success());
        let saga = dir.join("Saga").to_string_lossy().into_owned();
        let user = std::env::var("USERNAME").unwrap();
        icacls(&[&saga, "/deny", &format!("{user}:(RD)")]);
        scan_folders(&conn);
        icacls(&[&saga, "/remove:d", &user]);
        // El que sí se sabe que no está, fuera; del otro no se sabe nada.
        assert_eq!(files(&conn), ["Saga/B (2002).mkv movies"]);
        std::fs::remove_file(dir.join("Saga/B (2002).mkv")).unwrap();
        scan_folders(&conn);
        assert!(files(&conn).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_drive_changes_nothing() {
        let (conn, dir) = (conn(), tmp("offline"));
        write(&dir, "A (2001).mkv");
        add(&conn, &dir, "movies");
        scan_folders(&conn);
        std::fs::rename(&dir, dir.with_extension("off")).unwrap();
        scan_folders(&conn);
        assert_eq!(files(&conn).len(), 1);
        let _ = std::fs::remove_dir_all(dir.with_extension("off"));
    }

    fn series(episodes: &[(i64, i64)], failed: &[i64]) -> Details {
        let episode = |&(season, episode): &(i64, i64)| EpisodeInfo {
            season,
            episode,
            title: None,
            overview: None,
            air_date: None,
            runtime: None,
            still_path: None,
            rating: None,
        };
        let tv = TvInfo {
            status: Some("Ended".into()),
            episodes: episodes.iter().map(episode).collect(),
            failed: failed.to_vec(),
            ..Default::default()
        };
        Details { kind: "series", tmdb_id: 1, title: "S".into(), tv: Some(tv), ..Default::default() }
    }

    /// Al actualizar la ficha, una temporada no se ha podido descargar.
    #[test]
    fn a_failed_season_keeps_its_episodes() {
        let conn = conn();
        let episodes = |c: &Connection| number(c, "SELECT SUM(season * 10 + episode) FROM episodes");
        let id = upsert_details(&conn, &series(&[(1, 1), (1, 2), (2, 1)], &[]), "es-ES", 1, None).unwrap();
        assert!(ongoing_series(&conn).unwrap().is_empty(), "terminada y completa: no se vuelve a pedir");
        upsert_details(&conn, &series(&[(1, 1)], &[2]), "es-ES", 1, Some(id)).unwrap();
        assert_eq!(episodes(&conn), 11 + 21, "la 1 se actualiza y la 2 se queda como estaba");
        assert_eq!(ongoing_series(&conn).unwrap().len(), 1, "se reintenta en el próximo escaneo");
        upsert_details(&conn, &series(&[(1, 1)], &[]), "es-ES", 1, Some(id)).unwrap();
        assert_eq!(episodes(&conn), 11);
        assert!(ongoing_series(&conn).unwrap().is_empty());
    }
}
