//! Importar la biblioteca de K-Movies (`%LOCALAPPDATA%\kmovies\kmovies.db`): carpetas, películas, archivos,
//! reparto, historial con notas, Pendientes, por dónde ibas y las pistas elegidas en el reproductor, y su
//! caché de imágenes. La base de datos de K-Movies solo se lee.
//!
//! Los ids se desplazan (para no chocar con lo que ya haya en Series Hub); carpetas y personas se
//! emparejan por ruta y por id de TMDb. Solo se hace si aún no hay películas en Series Hub.

use anyhow::{Result, anyhow, bail};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub libraries: usize,
    pub movies: usize,
    pub files: usize,
    pub viewings: usize,
}

/// Dónde está la base de datos de K-Movies, si está instalado.
pub fn source() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("kmovies").join("kmovies.db");
    path.is_file().then_some(path)
}

/// Columnas que tienen las dos tablas (K-Movies puede ser de otra versión).
fn common_columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let cols = |schema: &str| -> Result<Vec<String>> {
        let mut stmt = conn.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
        let names = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names)
    };
    let theirs = cols("km")?;
    Ok(cols("main")?.into_iter().filter(|c| theirs.contains(c)).collect())
}

/// `INSERT INTO main.table (cols) SELECT exprs FROM km.table k [extra]`, con `overrides` para las
/// columnas que cambian (ids desplazados o emparejados).
fn copy_table(conn: &Connection, table: &str, overrides: &HashMap<&str, String>, extra: &str) -> Result<usize> {
    let cols = common_columns(conn, table)?;
    if cols.is_empty() {
        return Ok(0);
    }
    let exprs: Vec<String> =
        cols.iter().map(|c| overrides.get(c.as_str()).cloned().unwrap_or_else(|| format!("k.\"{c}\""))).collect();
    let quoted: Vec<String> = cols.iter().map(|c| format!("\"{c}\"")).collect();
    let sql = format!(
        "INSERT OR IGNORE INTO main.\"{table}\" ({}) SELECT {} FROM km.\"{table}\" k {extra}",
        quoted.join(", "),
        exprs.join(", ")
    );
    Ok(conn.execute(&sql, [])?)
}

fn max_id(conn: &Connection, table: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("SELECT COALESCE(MAX(id), 0) FROM main.\"{table}\""), [], |r| r.get(0))?)
}

pub fn import(conn: &Connection, source: &Path, cache_dir: &Path) -> Result<ImportResult> {
    let movies: i64 = conn.query_row("SELECT COUNT(*) FROM items WHERE kind = 'movie'", [], |r| r.get(0))?;
    if movies > 0 {
        bail!("kmovies_has_movies");
    }
    let uri = format!("file:{}?mode=ro", source.to_string_lossy().replace('\\', "/"));
    conn.execute("ATTACH DATABASE ?1 AS km", [&uri])?;
    let result = import_attached(conn);
    let _ = conn.execute("DETACH DATABASE km", []);
    let result = result?;
    if let Some(src_cache) = source.parent().map(|p| p.join("cache")) {
        for dir in ["posters", "backdrops", "frames", "tmdb"] {
            if let Err(e) = copy_dir(&src_cache.join(dir), &cache_dir.join(dir)) {
                eprintln!("[k-movies] caché {dir}: {e:#}");
            }
        }
    }
    Ok(result)
}

fn import_attached(conn: &Connection) -> Result<ImportResult> {
    let tx = conn.unchecked_transaction()?;
    let (items_off, files_off, history_off) = (max_id(&tx, "items")?, max_id(&tx, "files")?, max_id(&tx, "history")?);
    let o = |pairs: &[(&'static str, String)]| pairs.iter().cloned().collect::<HashMap<_, _>>();
    let mut r = ImportResult::default();

    // Carpetas: por ruta (si ya estaba añadida, se usa esa).
    let before: i64 = tx.query_row("SELECT COUNT(*) FROM main.libraries", [], |r| r.get(0))?;
    copy_table(&tx, "libraries", &o(&[("id", "NULL".into()), ("kind", "'movies'".into())]), "")?;
    let after: i64 = tx.query_row("SELECT COUNT(*) FROM main.libraries", [], |r| r.get(0))?;
    r.libraries = (after - before) as usize;
    let library = "(SELECT m.id FROM main.libraries m WHERE m.path = (SELECT l.path FROM km.libraries l WHERE l.id = k.library_id))";

    // Solo películas (K-Movies no tiene otra cosa, pero por si acaso).
    r.movies = copy_table(
        &tx,
        "items",
        &o(&[("id", format!("k.id + {items_off}")), ("kind", "'movie'".into())]),
        "WHERE k.kind = 'movie'",
    )?;
    let item = |col: &str| format!("CASE WHEN k.{col} IS NULL THEN NULL ELSE k.{col} + {items_off} END");
    r.files = copy_table(
        &tx,
        "files",
        &o(&[("id", format!("k.id + {files_off}")), ("item_id", item("item_id")), ("library_id", library.into())]),
        "",
    )?;

    // Personas por id de TMDb; el reparto se empareja con ellas.
    copy_table(&tx, "people", &o(&[("id", "NULL".into())]), "")?;
    copy_table(
        &tx,
        "item_people",
        &o(&[
            ("item_id", item("item_id")),
            ("person_id", "(SELECT m.id FROM main.people m WHERE m.tmdb_id = (SELECT p.tmdb_id FROM km.people p WHERE p.id = k.person_id))".into()),
        ]),
        "WHERE (SELECT p.tmdb_id FROM km.people p WHERE p.id = k.person_id) IS NOT NULL",
    )?;

    copy_table(
        &tx,
        "playback",
        &o(&[
            ("item_id", item("item_id")),
            ("file_id", format!("CASE WHEN k.file_id IS NULL THEN NULL ELSE k.file_id + {files_off} END")),
        ]),
        "",
    )?;
    r.viewings = copy_table(&tx, "history", &o(&[("id", format!("k.id + {history_off}")), ("item_id", item("item_id"))]), "")?;
    copy_table(&tx, "file_prefs", &o(&[("file_id", format!("k.file_id + {files_off}"))]), "")?;

    // El historial no se manda a ningún sitio desde aquí: que no quede "pendiente de mandar".
    tx.execute("UPDATE history SET dirty = 0", [])?;
    tx.execute("UPDATE items SET watchlist_dirty = 0", [])?;
    tx.execute("DELETE FROM sync_unlisted", [])?;
    tx.commit()?;
    if r.movies == 0 && r.files == 0 && r.viewings == 0 {
        return Err(anyhow!("kmovies_empty"));
    }
    Ok(r)
}

/// Copia una carpeta (sin pisar lo que ya haya).
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else if !dest.exists() {
            std::fs::copy(entry.path(), &dest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prueba con la base de datos real de K-Movies, en copia: `cargo test real_kmovies -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_kmovies_import() {
        let Some(src) = source() else { return };
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        let dir = std::env::temp_dir().join(format!("serieshub-import-test-{}", std::process::id()));
        let r = import(&conn, &src, &dir).unwrap();
        println!("{r:?}");
        let orphans: i64 = conn
            .query_row("SELECT COUNT(*) FROM files WHERE item_id IS NOT NULL AND item_id NOT IN (SELECT id FROM items)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(orphans, 0);
        let no_lib: i64 = conn.query_row("SELECT COUNT(*) FROM files WHERE library_id IS NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(no_lib, 0);
        assert!(import(&conn, &src, &dir).is_err(), "la segunda vez no duplica");
        let _ = std::fs::remove_dir_all(dir);
    }
}
