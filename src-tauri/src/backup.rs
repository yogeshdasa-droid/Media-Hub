//! Copias de seguridad de la base de datos (una al día, sola) y volver a una de ellas.

use crate::{AppState, db};
use anyhow::{Context, Result, bail};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Carpeta por defecto de las copias (la que pidió el usuario).
const DEFAULT_DIR: &str = r"G:\Series Hub Backup";
/// Cuántas copias diarias se guardan.
const KEEP: usize = 14;
/// Y cuántas de las que se hacen antes de volver a una copia.
const KEEP_BEFORE_RESTORE: usize = 5;
const DAILY: &str = "serieshub-";
const BEFORE_RESTORE: &str = "before-restore-";

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub path: String,
    /// `AAAA-MM-DD`, o `AAAA-MM-DD HH:MM` en las de antes de restaurar.
    pub date: String,
    pub size: u64,
    /// Se hizo sola antes de volver a otra copia (sirve para deshacerlo).
    pub before_restore: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub dir: String,
    pub last: Option<String>,
    pub copies: Vec<Copy>,
}

/// Dónde van las copias.
struct Places {
    /// La carpeta de los ajustes.
    main: PathBuf,
    /// ¿La ha elegido el usuario, o es la de por defecto?
    chosen: bool,
    /// En la carpeta de datos: cuando la otra no está disponible (la unidad sin conectar).
    local: PathBuf,
    db: PathBuf,
}

fn places(conn: &Connection, data_dir: &Path) -> Result<Places> {
    let chosen = db::setting(conn, "backupDir")?.filter(|d| !d.trim().is_empty());
    Ok(Places {
        chosen: chosen.is_some(),
        main: chosen.map_or_else(|| PathBuf::from(DEFAULT_DIR), PathBuf::from),
        local: data_dir.join("backups"),
        db: PathBuf::from(conn.path().unwrap_or_default()),
    })
}

/// ¿Está conectada la unidad de esa carpeta?
fn connected(dir: &Path) -> bool {
    dir.ancestors().last().is_none_or(|root| root.as_os_str().is_empty() || root.exists())
}

fn open_read_only(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

/// Copia coherente de la base de datos `db` (aunque se esté usando) en `dir`. Va con su propia conexión, para no
/// tener parada la app mientras se escribe en un disco lento; y con otro nombre hasta que está entera y comprobada,
/// para no perder la que ya hubiera si algo falla a medias.
fn copy(db: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).with_context(|| format!("backup_dir_unavailable: {}", dir.display()))?;
    let path = dir.join(name);
    let part = path.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let written = (|| {
        open_read_only(db)?.execute("VACUUM INTO ?1", [part.to_string_lossy()])?;
        check(&part)?;
        Ok(std::fs::rename(&part, &path)?)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(path)
}

/// ¿Es una base de datos de Media Hub, entera y que esta versión entiende?
fn check(path: &Path) -> Result<()> {
    let conn = open_read_only(path)?;
    let state: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).context("backup_corrupt")?;
    let ours: bool = conn.query_row(
        "SELECT COUNT(*) = 4 FROM sqlite_master WHERE type = 'table' AND name IN ('items', 'files', 'history', 'settings')",
        [],
        |r| r.get(0),
    )?;
    if state != "ok" || !ours {
        bail!("backup_corrupt");
    }
    if conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? > db::VERSION {
        bail!("backup_newer");
    }
    Ok(())
}

fn daily_name(day: &str) -> String {
    format!("{DAILY}{day}.db")
}

/// La fecha de una copia, por su nombre.
fn date_of(name: &str) -> Option<(String, bool)> {
    let stem = name.strip_suffix(".db")?;
    let digits = |s: &str, sizes: &[usize]| {
        let parts: Vec<&str> = s.split('-').collect();
        parts.len() == sizes.len() && parts.iter().zip(sizes).all(|(p, n)| p.len() == *n && p.bytes().all(|b| b.is_ascii_digit()))
    };
    if let Some(day) = stem.strip_prefix(DAILY).filter(|d| digits(d, &[4, 2, 2])) {
        return Some((day.to_string(), false));
    }
    let at = stem.strip_prefix(BEFORE_RESTORE).filter(|d| digits(d, &[4, 2, 2, 6]))?;
    Some((format!("{} {}:{}", &at[..10], &at[11..13], &at[13..15]), true))
}

/// Las copias de una carpeta, de la más reciente a la más antigua.
fn copies(dir: &Path) -> Vec<Copy> {
    if !connected(dir) {
        return vec![];
    }
    let mut out: Vec<Copy> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let (date, before_restore) = date_of(&e.file_name().to_string_lossy())?;
            let size = e.metadata().ok()?.len();
            Some(Copy { path: e.path().to_string_lossy().into_owned(), date, size, before_restore })
        })
        .collect();
    out.sort_by(|a, b| b.path.cmp(&a.path));
    out
}

/// Deja solo las últimas copias.
fn prune(dir: &Path) {
    let all = copies(dir);
    for (before_restore, keep) in [(false, KEEP), (true, KEEP_BEFORE_RESTORE)] {
        for old in all.iter().filter(|c| c.before_restore == before_restore).skip(keep) {
            let _ = std::fs::remove_file(&old.path);
        }
    }
}

fn today(conn: &Connection) -> Result<String> {
    Ok(conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?)
}

fn save_daily(places: &Places, dir: &Path, day: &str) -> Result<PathBuf> {
    let path = copy(&places.db, dir, &daily_name(day))?;
    prune(dir);
    Ok(path)
}

pub fn info(state: &AppState) -> Result<Info> {
    let (places, last) = {
        let conn = state.db();
        (places(&conn, &state.data_dir)?, db::setting(&conn, "lastBackup")?)
    };
    let mut all = copies(&places.main);
    all.extend(copies(&places.local));
    all.sort_by(|a, b| b.date.cmp(&a.date));
    let newest = all.iter().filter(|c| !c.before_restore).map(|c| c.date.clone()).max();
    // Sin la unidad de siempre, las copias van a la carpeta de datos: se enseña dónde están de verdad.
    let dir = if places.chosen || connected(&places.main) { places.main } else { places.local };
    Ok(Info { dir: dir.to_string_lossy().into_owned(), last: newest.max(last), copies: all })
}

/// La copia de hoy, pedida a mano. Si la carpeta la ha elegido el usuario y no está, se le dice.
pub fn now(state: &AppState) -> Result<PathBuf> {
    let (places, day) = {
        let conn = state.db();
        (places(&conn, &state.data_dir)?, today(&conn)?)
    };
    match save_daily(&places, &places.main, &day) {
        Ok(path) => {
            db::set_setting(&state.db(), "lastBackup", &day)?;
            Ok(path)
        }
        Err(e) if places.chosen => Err(e),
        Err(_) => save_daily(&places, &places.local, &day),
    }
}

/// Una copia al día como mucho (si no se ha desactivado). Con la unidad de siempre sin conectar se guarda en la
/// carpeta de datos, y en cuanto se conecte, también en la suya. Se llama cada hora: la app puede pasar días abierta.
pub fn auto(state: &AppState) -> Result<Option<PathBuf>> {
    let (places, day, last) = {
        let conn = state.db();
        if db::setting(&conn, "autoBackup")?.as_deref() == Some("false") {
            return Ok(None);
        }
        (places(&conn, &state.data_dir)?, today(&conn)?, db::setting(&conn, "lastBackup")?)
    };
    if last.as_deref() == Some(day.as_str()) {
        return Ok(None);
    }
    if connected(&places.main) {
        match save_daily(&places, &places.main, &day) {
            Ok(path) => {
                db::set_setting(&state.db(), "lastBackup", &day)?;
                return Ok(Some(path));
            }
            Err(e) => eprintln!("[backup] {}: {e:#}", places.main.display()),
        }
    }
    if places.local.join(daily_name(&day)).exists() {
        return Ok(None);
    }
    save_daily(&places, &places.local, &day).map(Some)
}

/// Vuelve a una de las copias de `info`. Antes guarda la base de datos de ahora en la carpeta de datos: también sale
/// en la lista, así que se puede deshacer.
pub fn restore(state: &AppState, path: &str) -> Result<()> {
    let places = places(&state.db(), &state.data_dir)?;
    if !copies(&places.main).into_iter().chain(copies(&places.local)).any(|c| c.path == path) {
        bail!("file_missing");
    }
    check(Path::new(path))?;
    let mut conn = state.db();
    let stamp: String = conn.query_row("SELECT strftime('%Y-%m-%d-%H%M%S', 'now', 'localtime')", [], |r| r.get(0))?;
    copy(&places.db, &places.local, &format!("{BEFORE_RESTORE}{stamp}.db"))?;
    prune(&places.local);
    load(&mut conn, Path::new(path))
}

/// Cambia todo el contenido de `conn` por el de esa copia, de una vez: si falla a medias, SQLite lo deja como estaba.
fn load(conn: &mut Connection, path: &Path) -> Result<()> {
    let source = open_read_only(path)?;
    {
        let backup = Backup::new(&source, conn)?;
        let mut tries = 0;
        while !matches!(backup.step(-1)?, StepResult::Done) {
            tries += 1;
            if tries > 50 {
                bail!("busy");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    // Una copia de una versión anterior: se pone al día.
    db::prepare(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mediahub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn titles(conn: &Connection) -> Vec<String> {
        let mut stmt = conn.prepare("SELECT title FROM items ORDER BY id").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn copies_while_in_use_and_goes_back() {
        let dir = dir("backup");
        let file = dir.join("serieshub.db");
        let mut conn = db::open(&file).unwrap();
        conn.execute("INSERT INTO items (title) VALUES ('Antes')", []).unwrap();
        let copies_dir = dir.join("copias");
        let path = copy(&file, &copies_dir, &daily_name("2026-12-24")).unwrap();
        // El mismo día otra vez: se cambia por la nueva y no queda nada a medias.
        copy(&file, &copies_dir, &daily_name("2026-12-24")).unwrap();
        assert_eq!(std::fs::read_dir(&copies_dir).unwrap().count(), 1);

        conn.execute("INSERT INTO items (title) VALUES ('Después')", []).unwrap();
        check(&path).unwrap();
        load(&mut conn, &path).unwrap();
        assert_eq!(titles(&conn), ["Antes"]);
        // Sigue sirviendo para escribir, y lo escrito está al volver a abrirla.
        conn.execute("INSERT INTO items (title) VALUES ('Nueva')", []).unwrap();
        drop(conn);
        assert_eq!(titles(&db::open(&file).unwrap()), ["Antes", "Nueva"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_copies_are_refused() {
        let dir = dir("backup-bad");
        let file = dir.join("serieshub.db");
        let conn = db::open(&file).unwrap();
        for i in 0..500 {
            conn.execute("INSERT INTO items (title, overview) VALUES (?1, ?2)", (i, "x".repeat(400))).unwrap();
        }
        let good = copy(&file, &dir, &daily_name("2026-01-01")).unwrap();
        // Cortada a medias (una unidad que se desconecta).
        let mut bytes = std::fs::read(&good).unwrap();
        bytes.truncate(bytes.len() / 2);
        let cut = dir.join(daily_name("2026-01-02"));
        std::fs::write(&cut, &bytes).unwrap();
        assert!(check(&cut).is_err());
        // Otra base de datos cualquiera.
        let other = dir.join(daily_name("2026-01-03"));
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE a (b)").unwrap();
        assert_eq!(check(&other).unwrap_err().to_string(), "backup_corrupt");
        // De una versión más nueva de la app.
        Connection::open(&good).unwrap().pragma_update(None, "user_version", db::VERSION + 1).unwrap();
        assert_eq!(check(&good).unwrap_err().to_string(), "backup_newer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_latest_and_ignores_other_files() {
        let dir = dir("backup-prune");
        for d in 1..=20 {
            std::fs::write(dir.join(daily_name(&format!("2026-11-{d:02}"))), b"x").unwrap();
        }
        for h in 1..=7 {
            std::fs::write(dir.join(format!("{BEFORE_RESTORE}2026-12-24-1{h}3005.db")), b"x").unwrap();
        }
        std::fs::write(dir.join("serieshub-mia.db"), b"x").unwrap();
        prune(&dir);
        let all = copies(&dir);
        let daily: Vec<&str> = all.iter().filter(|c| !c.before_restore).map(|c| c.date.as_str()).collect();
        assert_eq!((daily.len(), daily[0], daily[13]), (KEEP, "2026-11-20", "2026-11-07"));
        let before: Vec<&str> = all.iter().filter(|c| c.before_restore).map(|c| c.date.as_str()).collect();
        assert_eq!((before.len(), before[0]), (KEEP_BEFORE_RESTORE, "2026-12-24 17:30"));
        assert!(dir.join("serieshub-mia.db").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
