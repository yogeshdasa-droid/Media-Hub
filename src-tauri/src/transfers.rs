//! Copias de archivos con progreso: importar a la biblioteca, "Copiar a…" y "Mover a…".
//! Se hacen de una en una (varias copias a la vez al mismo disco van más lentas, no más rápido).

use crate::{AppState, db, library, scanner};
use anyhow::{Result, bail};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Archivos que acompañan a un vídeo y viajan con él.
const COMPANION_EXT: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "vtt", "nfo"];
const BUFFER: usize = 8 * 1024 * 1024;

#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Import,
    Copy,
    Move,
}

/// Qué hacer si ya hay un archivo con ese nombre en el destino.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Conflict {
    #[default]
    Ask,
    /// Guardar como "Nombre (2).ext".
    Rename,
    /// Poner el nuevo en su lugar; el existente va a la papelera cuando el nuevo ya está entero en el disco.
    Replace,
}

#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Running,
    Done,
    Error,
    Cancelled,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TransferInfo {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub source: String,
    pub dest: String,
    pub total: u64,
    pub done: u64,
    pub state: State,
    pub error: Option<String>,
}

struct Job {
    info: TransferInfo,
    /// Archivo de la biblioteca que se copia o mueve (para actualizar la base de datos).
    file_id: Option<i64>,
    delete_source: bool,
    /// El destino ya existe y se ha pedido reemplazarlo.
    replace: bool,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
}

impl Job {
    fn is_active(&self) -> bool {
        matches!(self.info.state, State::Queued | State::Running)
    }
}

#[derive(Default)]
pub struct Transfers {
    jobs: Mutex<Vec<Job>>,
    next_id: AtomicU64,
    running: AtomicBool,
}

impl Transfers {
    fn snapshot(&self) -> Vec<TransferInfo> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .map(|j| TransferInfo { done: j.progress.load(Ordering::Relaxed), ..j.info.clone() })
            .collect()
    }
}

/// ¿Hay alguna copia en marcha o esperando? (antes de salir o de actualizar la app)
pub fn active(app: &AppHandle) -> bool {
    app.state::<AppState>().transfers.jobs.lock().unwrap().iter().any(Job::is_active)
}

/// Cancela todas las copias y espera (como mucho unos segundos) a que se borre lo que estuviera a medias.
pub async fn cancel_all(app: &AppHandle) {
    for id in list(app).iter().map(|t| t.id) {
        cancel(app, id);
    }
    for _ in 0..50 {
        if !active(app) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit("transfers", app.state::<AppState>().transfers.snapshot());
}

pub fn list(app: &AppHandle) -> Vec<TransferInfo> {
    app.state::<AppState>().transfers.snapshot()
}

/// Encola una transferencia. `dest_dir` es la carpeta de destino; el nombre se conserva.
pub fn enqueue(
    app: &AppHandle,
    kind: Kind,
    source: PathBuf,
    dest_dir: &Path,
    file_id: Option<i64>,
    delete_source: bool,
    conflict: Conflict,
) -> Result<()> {
    if !source.is_file() {
        bail!("file_missing");
    }
    let mut dest = dest_dir.join(source.file_name().unwrap_or_default());
    if same_path(&source, &dest) {
        bail!("same_folder");
    }
    let transfers = &app.state::<AppState>().transfers;
    let expected = |p: &Path| transfers.jobs.lock().unwrap().iter().any(|j| j.is_active() && same_path(Path::new(&j.info.dest), p));
    let taken = |p: &Path| p.exists() || expected(p);
    let mut replace = false;
    if taken(&dest) {
        match conflict {
            // La interfaz pregunta qué hacer y vuelve a llamar con la respuesta.
            Conflict::Ask => bail!("exists"),
            Conflict::Rename => dest = free_name(&dest, &taken),
            // El que hay no se toca todavía: si la copia falla o se cancela, sigue en su sitio.
            Conflict::Replace if !expected(&dest) => replace = true,
            Conflict::Replace => bail!("exists"),
        }
    }
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let total = std::fs::metadata(&source)?.len();
    let id = transfers.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    transfers.jobs.lock().unwrap().push(Job {
        info: TransferInfo {
            id,
            kind,
            name,
            source: source.to_string_lossy().into_owned(),
            dest: dest.to_string_lossy().into_owned(),
            total,
            done: 0,
            state: State::Queued,
            error: None,
        },
        file_id,
        delete_source,
        replace,
        cancel: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(AtomicU64::new(0)),
    });
    emit(app);
    if !transfers.running.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { worker(app).await });
    }
    Ok(())
}

pub fn cancel(app: &AppHandle, id: u64) {
    let transfers = &app.state::<AppState>().transfers;
    let mut jobs = transfers.jobs.lock().unwrap();
    if let Some(job) = jobs.iter_mut().find(|j| j.info.id == id) {
        job.cancel.store(true, Ordering::Relaxed);
        if job.info.state == State::Queued {
            job.info.state = State::Cancelled;
        }
    }
    drop(jobs);
    emit(app);
}

/// Quita de la lista las transferencias terminadas (y las fallidas, que se quedan hasta entonces).
pub fn dismiss(app: &AppHandle, id: Option<u64>) {
    let transfers = &app.state::<AppState>().transfers;
    transfers
        .jobs
        .lock()
        .unwrap()
        .retain(|j| matches!(j.info.state, State::Queued | State::Running) || id.is_some_and(|id| j.info.id != id));
    emit(app);
}

async fn worker(app: AppHandle) {
    let mut library_touched = false;
    loop {
        let next = {
            let transfers = &app.state::<AppState>().transfers;
            let mut jobs = transfers.jobs.lock().unwrap();
            let next = jobs.iter_mut().find(|j| j.info.state == State::Queued).map(|j| {
                j.info.state = State::Running;
                (j.info.clone(), j.file_id, j.delete_source, j.replace, j.cancel.clone(), j.progress.clone())
            });
            // Con la lista aún bloqueada: si no, una copia añadida justo ahora se quedaba esperando para siempre.
            if next.is_none() {
                transfers.running.store(false, Ordering::SeqCst);
            }
            next
        };
        let Some((info, file_id, delete_source, replace, cancel, progress)) = next else { break };
        emit(&app);

        let (src, dest) = (PathBuf::from(&info.source), PathBuf::from(&info.dest));
        let kind = info.kind;
        let task = tauri::async_runtime::spawn_blocking(move || run(kind, &src, &dest, delete_source, replace, &cancel, &progress));
        tokio::pin!(task);
        let result = loop {
            tokio::select! {
                r = &mut task => break r.map_err(anyhow::Error::from).and_then(|r| r),
                _ = tokio::time::sleep(Duration::from_millis(300)) => emit(&app),
            }
        };

        let (state, error) = match result {
            Ok(()) => {
                // Si no se ha podido apuntar, lo arregla el siguiente escaneo.
                library_touched |= after_success(&app, &info, file_id).unwrap_or_else(|e| {
                    eprintln!("[transfers] {}: {e:#}", info.name);
                    true
                });
                library::notice(&app, "transferDone", info.name.clone(), None, Some(info.dest.clone()));
                (State::Done, None)
            }
            Err(e) if e.to_string() == "cancelled" => (State::Cancelled, None),
            Err(e) => {
                library::notice(&app, "transferError", info.name.clone(), None, Some(e.to_string()));
                (State::Error, Some(e.to_string()))
            }
        };
        {
            let transfers = &app.state::<AppState>().transfers;
            if let Some(job) = transfers.jobs.lock().unwrap().iter_mut().find(|j| j.info.id == info.id) {
                job.info.state = state;
                job.info.error = error;
            }
        }
        emit(&app);
    }
    if library_touched {
        crate::spawn_scan(&app);
    }
    // Las terminadas se ven un momento con su marca y luego desaparecen.
    tokio::time::sleep(Duration::from_secs(4)).await;
    let transfers = &app.state::<AppState>().transfers;
    if !transfers.running.load(Ordering::SeqCst) {
        transfers.jobs.lock().unwrap().retain(|j| j.info.state != State::Done && j.info.state != State::Cancelled);
        emit(&app);
    }
}

/// Actualiza la base de datos tras copiar o mover. Devuelve `true` si hace falta reescanear.
fn after_success(app: &AppHandle, info: &TransferInfo, file_id: Option<i64>) -> Result<bool> {
    let rescan = record(&app.state::<AppState>().db(), info.kind, &info.dest, file_id)?;
    if file_id.is_some() {
        let _ = app.emit("library-changed", ());
    }
    Ok(rescan)
}

/// Lo de `after_success` en la base de datos.
fn record(conn: &Connection, kind: Kind, dest: &str, file_id: Option<i64>) -> Result<bool> {
    // Con una carpeta dentro de otra, la más concreta (como en el escaneo).
    let library = db::libraries(conn)?
        .into_iter()
        .filter(|l| scanner::is_inside(dest, &l.path))
        .max_by_key(|l| l.path.len());
    // Importación: el escaneo la detecta e identifica.
    let Some(id) = file_id.filter(|_| kind != Kind::Import) else { return Ok(library.is_some()) };
    let tx = conn.unchecked_transaction()?;
    // El que había con ese nombre: se ha reemplazado, o un escaneo ya ha apuntado el nuevo por su cuenta.
    tx.execute("DELETE FROM files WHERE path = ?1 AND id != ?2", params![dest, id])?;
    match (kind, &library) {
        // Un archivo de la biblioteca cambia de sitio: se conserva su película (aunque se
        // hubiera identificado a mano). Si sale de las carpetas de la biblioteca, deja de estar.
        (Kind::Move, Some(lib)) => {
            tx.execute("UPDATE files SET path = ?2, library_id = ?3 WHERE id = ?1", params![id, dest, lib.id])?;
        }
        (Kind::Move, None) => {
            tx.execute("DELETE FROM files WHERE id = ?1", [id])?;
        }
        // Copia de un archivo de la biblioteca a otra carpeta de la biblioteca: misma película (o episodio).
        (_, Some(lib)) => {
            tx.execute(
                "INSERT INTO files (item_id, library_id, path, size, mtime, parsed_title, parsed_year, hint_imdb, hint_tmdb,
                                    has_subs, season, episode, episode_end, added_at)
                 SELECT item_id, ?3, ?2, size, mtime, parsed_title, parsed_year, hint_imdb, hint_tmdb,
                        has_subs, season, episode, episode_end, datetime('now')
                 FROM files WHERE id = ?1",
                params![id, dest, lib.id],
            )?;
        }
        (_, None) => {}
    }
    db::prune_orphans(&tx)?;
    tx.commit()?;
    Ok(false)
}

/// "Patata.mp4" → "Patata (2).mp4", "Patata (3).mp4"… el primero libre.
fn free_name(dest: &Path, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
    let ext = dest.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| dest.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|p| !taken(p))
        .unwrap()
}

/// Destino de un subtítulo: mismo sufijo, con el nombre nuevo del vídeo
/// ("Patata.es.srt" → "Patata (2).es.srt"). `None` si ya existe.
fn companion_dest(src: &Path, extra: &Path, dest: &Path) -> Option<PathBuf> {
    let src_stem = src.file_stem()?.to_string_lossy().chars().count();
    let rest: String = extra.file_name()?.to_string_lossy().chars().skip(src_stem).collect();
    let to = dest.with_file_name(format!("{}{rest}", dest.file_stem()?.to_string_lossy()));
    (!to.exists()).then_some(to)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Subtítulos y .nfo con el mismo nombre que el vídeo ("Peli.srt", "Peli.es.srt"…).
fn companions(video: &Path) -> Vec<PathBuf> {
    video.parent().map(|dir| companions_in(&possible_companions(dir), video)).unwrap_or_default()
}

/// Todo lo que hay en una carpeta que podría acompañar a un vídeo.
fn possible_companions(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries
        .flatten()
        .filter(|e| !e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            COMPANION_EXT.contains(&ext.as_str())
        })
        .collect()
}

fn companions_in(all: &[PathBuf], video: &Path) -> Vec<PathBuf> {
    let Some(stem) = video.file_stem() else { return vec![] };
    let stem = stem.to_string_lossy().to_lowercase();
    all.iter()
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            name.strip_prefix(&stem).is_some_and(|r| r.starts_with('.'))
        })
        .cloned()
        .collect()
}

/// Busca los subtítulos externos de muchos vídeos leyendo cada carpeta una sola vez: con una temporada
/// entera en una unidad de red, leerla por cada episodio tardaba mucho.
#[derive(Default)]
pub struct SubtitleFinder(HashMap<PathBuf, Vec<PathBuf>>);

impl SubtitleFinder {
    /// Solo los subtítulos (sin el `.nfo`), ordenados por nombre.
    pub fn find(&mut self, video: &Path) -> Vec<PathBuf> {
        let Some(dir) = video.parent() else { return vec![] };
        let all = self.0.entry(dir.to_path_buf()).or_insert_with(|| possible_companions(dir));
        let mut subs = companions_in(all, video);
        subs.retain(|p| !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nfo")));
        subs.sort();
        subs
    }
}

fn run(
    kind: Kind,
    src: &Path,
    dest: &Path,
    delete_source: bool,
    replace: bool,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<()> {
    if dest.exists() && !replace {
        bail!("exists");
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let extras = companions(src);
    let remove_source = kind == Kind::Move || (kind == Kind::Import && delete_source);

    let part = dest.with_file_name(format!("{}.kmpart", dest.file_name().unwrap().to_string_lossy()));

    // Mover dentro del mismo disco es instantáneo.
    if remove_source && std::fs::rename(src, &part).is_ok() {
        if let Err(e) = put_in_place(&part, dest) {
            let _ = std::fs::rename(&part, src);
            return Err(e);
        }
        progress.store(std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0), Ordering::Relaxed);
        for extra in &extras {
            if let Some(to) = companion_dest(src, extra, dest) {
                let _ = std::fs::rename(extra, to);
            }
        }
        return Ok(());
    }
    copy(src, dest, &part, &extras, remove_source, cancel, progress)
}

/// Copia entre discos; con `remove_source`, al acabar borra el original.
fn copy(
    src: &Path,
    dest: &Path,
    part: &Path,
    extras: &[PathBuf],
    remove_source: bool,
    cancel: &AtomicBool,
    progress: &AtomicU64,
) -> Result<()> {
    let copied = (|| -> Result<()> {
        let mut input = std::fs::File::open(src)?;
        let mut output = std::fs::File::create(part)?;
        let mut buf = vec![0u8; BUFFER];
        loop {
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            progress.fetch_add(n as u64, Ordering::Relaxed);
        }
        output.sync_all()?;
        Ok(())
    })();
    if let Err(e) = copied.and_then(|()| put_in_place(part, dest)) {
        let _ = std::fs::remove_file(part);
        return Err(e);
    }
    // De los que acompañan al vídeo solo se borra el original de los que se han copiado enteros: si en el
    // destino ya había uno con ese nombre, o no se ha podido copiar, el original se queda donde estaba.
    let mut done = Vec::new();
    for extra in extras {
        let Some(to) = companion_dest(src, extra, dest) else { continue };
        match copy_companion(extra, &to) {
            Ok(()) => done.push(extra),
            Err(e) => {
                eprintln!("[transfers] {}: {e}", extra.display());
                let _ = std::fs::remove_file(&to);
            }
        }
    }
    if remove_source {
        std::fs::remove_file(src)?;
        for extra in done {
            let _ = std::fs::remove_file(extra);
        }
    }
    Ok(())
}

fn copy_companion(from: &Path, to: &Path) -> std::io::Result<()> {
    let size = std::fs::metadata(from)?.len();
    if std::fs::copy(from, to)? != size {
        return Err(std::io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

/// El vídeo ya está entero en `part`: pasa a llamarse `dest`. Si hay uno que reemplazar, ahora (y no antes)
/// va a la papelera, con sus subtítulos.
fn put_in_place(part: &Path, dest: &Path) -> Result<()> {
    if dest.exists() {
        delete_to_trash(dest)?;
    }
    std::fs::rename(part, dest)?;
    Ok(())
}

/// Manda un archivo de la biblioteca (y sus subtítulos) a la papelera de reciclaje.
pub fn delete_to_trash(path: &Path) -> Result<()> {
    let mut all = vec![path.to_path_buf()];
    all.extend(companions(path));
    trash::delete_all(&all)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kmovies-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("dst")).unwrap();
        dir
    }

    fn run_simple(kind: Kind, src: &Path, dest: &Path, delete: bool) -> Result<()> {
        run(kind, src, dest, delete, false, &AtomicBool::new(false), &AtomicU64::new(0))
    }

    /// Mover a otro disco: se llama a `copy` directamente, que `run` en el mismo disco solo renombra.
    fn move_across_disks(src: &Path, dest: &Path, cancel: bool) -> Result<()> {
        let part = dest.with_extension("kmpart");
        copy(src, dest, &part, &companions(src), true, &AtomicBool::new(cancel), &AtomicU64::new(0))
    }

    #[test]
    fn copy_keeps_source_and_brings_subtitles() {
        let dir = tmp("copy");
        let src = dir.join("src/Peli (2010).mkv");
        std::fs::write(&src, vec![7u8; 10 * 1024 * 1024 + 3]).unwrap();
        std::fs::write(dir.join("src/Peli (2010).es.srt"), "1").unwrap();
        std::fs::write(dir.join("src/Peli (2010) 2.srt"), "otra peli").unwrap();
        let dest = dir.join("dst/Peli (2010).mkv");
        run_simple(Kind::Copy, &src, &dest, false).unwrap();
        assert!(src.exists());
        assert_eq!(std::fs::metadata(&dest).unwrap().len(), 10 * 1024 * 1024 + 3);
        assert!(dir.join("dst/Peli (2010).es.srt").exists());
        assert!(!dir.join("dst/Peli (2010) 2.srt").exists());
        assert!(!dir.join("dst/Peli (2010).mkv.kmpart").exists());
        // No sobrescribe.
        assert_eq!(run_simple(Kind::Copy, &src, &dest, false).unwrap_err().to_string(), "exists");
    }

    #[test]
    fn move_and_import_remove_source() {
        let dir = tmp("move");
        let src = dir.join("src/A.mp4");
        std::fs::write(&src, b"video").unwrap();
        std::fs::write(dir.join("src/A.srt"), b"sub").unwrap();
        run_simple(Kind::Move, &src, &dir.join("dst/A.mp4"), false).unwrap();
        assert!(!src.exists() && !dir.join("src/A.srt").exists());
        assert!(dir.join("dst/A.mp4").exists() && dir.join("dst/A.srt").exists());

        let src = dir.join("src/B.mp4");
        std::fs::write(&src, b"video").unwrap();
        run_simple(Kind::Import, &src, &dir.join("dst/B.mp4"), false).unwrap();
        assert!(src.exists(), "importar sin borrar el original lo conserva");
    }

    #[test]
    fn cancel_leaves_nothing_behind() {
        let dir = tmp("cancel");
        let src = dir.join("src/C.mkv");
        std::fs::write(&src, b"video").unwrap();
        let dest = dir.join("dst/C.mkv");
        let err = run(Kind::Copy, &src, &dest, false, false, &AtomicBool::new(true), &AtomicU64::new(0)).unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        assert!(src.exists());
        assert!(std::fs::read_dir(dir.join("dst")).unwrap().next().is_none());
    }

    #[test]
    fn moving_to_another_disk_keeps_the_subtitles_it_could_not_copy() {
        let dir = tmp("cross");
        std::fs::write(dir.join("src/A.mkv"), b"video").unwrap();
        std::fs::write(dir.join("src/A.es.srt"), b"los corregidos").unwrap();
        std::fs::write(dir.join("src/A.en.srt"), b"english").unwrap();
        // En el destino ya hay uno con ese nombre: no se pisa, así que el de aquí no se puede borrar.
        std::fs::write(dir.join("dst/A.es.srt"), b"otros").unwrap();
        move_across_disks(&dir.join("src/A.mkv"), &dir.join("dst/A.mkv"), false).unwrap();
        assert_eq!(std::fs::read(dir.join("src/A.es.srt")).unwrap(), b"los corregidos");
        assert_eq!(std::fs::read(dir.join("dst/A.es.srt")).unwrap(), b"otros");
        assert_eq!(std::fs::read(dir.join("dst/A.en.srt")).unwrap(), b"english");
        assert!(!dir.join("src/A.mkv").exists() && !dir.join("src/A.en.srt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Reemplazar": si la copia no llega a acabar, el que había sigue en su sitio con sus subtítulos.
    #[test]
    fn a_failed_replacement_keeps_the_old_file() {
        let dir = tmp("replace-fails");
        let (src, dest) = (dir.join("src/A.mkv"), dir.join("dst/A.mkv"));
        std::fs::write(&src, b"nuevo").unwrap();
        std::fs::write(&dest, b"viejo").unwrap();
        std::fs::write(dir.join("dst/A.srt"), b"sub").unwrap();
        let replace = |src: &Path, cancel: bool| {
            run(Kind::Copy, src, &dest, false, true, &AtomicBool::new(cancel), &AtomicU64::new(0)).unwrap_err()
        };
        assert_eq!(replace(&src, true).to_string(), "cancelled");
        replace(&dir.join("src/no-existe.mkv"), false);
        assert!(move_across_disks(&src, &dest, true).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"viejo");
        assert_eq!(std::fs::read_dir(dir.join("dst")).unwrap().count(), 2);
        assert!(src.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Manda dos archivos de prueba a la papelera: `cargo test replaces_the_old -- --ignored`.
    #[test]
    #[ignore]
    fn replaces_the_old_file() {
        let dir = tmp("replace");
        for kind in [Kind::Copy, Kind::Move] {
            let (src, dest) = (dir.join("src/prueba-mediahub.mkv"), dir.join("dst/prueba-mediahub.mkv"));
            std::fs::write(&src, b"nuevo").unwrap();
            std::fs::write(&dest, b"viejo").unwrap();
            run(kind, &src, &dest, false, true, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
            assert_eq!(std::fs::read(&dest).unwrap(), b"nuevo");
            assert_eq!(std::fs::read_dir(dir.join("dst")).unwrap().count(), 1);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subtitles_of_many_videos() {
        let dir = tmp("subs");
        for f in ["S01E01.mkv", "S01E01.es.srt", "S01E01.en.srt", "S01E01.nfo", "S01E02.mkv", "S01E02.srt", "S01E011.srt"] {
            std::fs::write(dir.join("src").join(f), b"x").unwrap();
        }
        let mut finder = SubtitleFinder::default();
        let mut names = |video: &str| -> Vec<String> {
            let found = finder.find(&dir.join("src").join(video));
            found.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names("S01E01.mkv"), ["S01E01.en.srt", "S01E01.es.srt"]);
        assert_eq!(names("S01E02.mkv"), ["S01E02.srt"]);
        assert!(names("S01E03.mkv").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn library() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        db::migrate_for_tests(&conn);
        conn.execute_batch(
            "INSERT INTO libraries (id, path, kind) VALUES (1, 'D:\\Series', 'series'), (2, 'E:\\Series', 'series');
             INSERT INTO items (id, kind, title) VALUES (1, 'series', 'Una'), (2, 'series', 'Otra');
             INSERT INTO files (id, item_id, library_id, path, season, episode, episode_end, added_at) VALUES
               (1, 1, 1, 'D:\\Series\\Una\\S01E01E02.mkv', 1, 1, 2, '2026-01-01'),
               (2, 2, 2, 'E:\\Series\\Una\\S01E01E02.mkv', 1, 1, NULL, '2026-01-01');",
        )
        .unwrap();
        conn
    }

    type Row = (i64, i64, i64, String, Option<i64>, Option<i64>, Option<i64>);

    fn files(conn: &Connection) -> Vec<Row> {
        conn.prepare("SELECT id, item_id, library_id, path, season, episode, episode_end FROM files ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_copied_episode_is_still_that_episode() {
        let conn = library();
        let dest = r"E:\Series\Una 4K\S01E01E02.mkv";
        assert!(!record(&conn, Kind::Copy, dest, Some(1)).unwrap());
        assert_eq!(files(&conn)[2], (3, 1, 2, dest.into(), Some(1), Some(1), Some(2)));
        // Fuera de la biblioteca no se apunta nada.
        record(&conn, Kind::Copy, r"F:\Copias\S01E01E02.mkv", Some(1)).unwrap();
        assert_eq!(files(&conn).len(), 3);
    }

    #[test]
    fn a_moved_file_takes_the_place_of_the_replaced_one() {
        let conn = library();
        let dest = r"E:\Series\Una\S01E01E02.mkv";
        record(&conn, Kind::Move, dest, Some(1)).unwrap();
        assert_eq!(files(&conn), [(1, 1, 2, dest.into(), Some(1), Some(1), Some(2))]);
        // La serie del reemplazado se queda sin nada y desaparece.
        let items: i64 = conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0)).unwrap();
        assert_eq!(items, 1);
        // Importar reemplazando no toca lo que había apuntado: el escaneo pone al día el tamaño.
        assert!(record(&conn, Kind::Import, dest, None).unwrap());
        assert_eq!(files(&conn).len(), 1);
        // Y al salir de las carpetas de la biblioteca, deja de estar.
        record(&conn, Kind::Move, r"F:\Copias\S01E01E02.mkv", Some(1)).unwrap();
        assert!(files(&conn).is_empty());
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn repeated_names() {
        let dir = std::env::temp_dir().join(format!("kmovies-test-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Patata.mp4"), b"1").unwrap();
        std::fs::write(dir.join("Patata (2).mp4"), b"2").unwrap();
        let free = free_name(&dir.join("Patata.mp4"), &|p: &Path| p.exists());
        assert_eq!(free.file_name().unwrap(), "Patata (3).mp4");

        // El subtítulo sigue al vídeo renombrado y no pisa el de la otra película.
        let src = Path::new("C:/inbox/Patata.mp4");
        let to = companion_dest(src, Path::new("C:/inbox/Patata.es.srt"), &dir.join("Patata (3).mp4")).unwrap();
        assert_eq!(to.file_name().unwrap(), "Patata (3).es.srt");
        std::fs::write(dir.join("Patata.srt"), b"s").unwrap();
        assert!(companion_dest(src, Path::new("C:/inbox/Patata.srt"), &dir.join("Patata.mp4")).is_none());
    }
}
