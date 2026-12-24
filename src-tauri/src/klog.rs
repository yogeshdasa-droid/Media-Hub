//! K-Log: sincroniza el historial y Pendientes con la web K-Log (Ajustes → K-Log: dirección y clave).
//!
//! Lo de aquí se manda al momento y lo de K-Log se trae cada 30 s (y con «Sincronizar ahora»): primero se trae lo que ha cambiado allí desde la última vez (por número de
//! revisión) y luego se manda lo de aquí que está marcado (ver migrations/006_klog_sync.sql). Gana el cambio más
//! reciente; lo que vuelve rebotado no cambia nada. La primera vez, cada visionado de allí se enlaza con el mismo de
//! aquí (misma película y mismo día) y, antes, se guarda una copia de la base de datos.

use crate::{AppState, db, library};
use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

static RUNNING: AtomicBool = AtomicBool::new(false);

struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteMovie {
    tmdb: i64,
    watchlist: bool,
    watchlist_at: Option<String>,
    updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteViewing {
    uid: String,
    tmdb: i64,
    day: String,
    rating: Option<f64>,
    source: String,
    deleted: bool,
    updated_at: String,
}

#[derive(Deserialize)]
struct Changes {
    rev: i64,
    movies: Vec<RemoteMovie>,
    viewings: Vec<RemoteViewing>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub received: usize,
    pub sent: usize,
}

fn config(conn: &Connection) -> Result<Option<(String, String)>> {
    let url = db::setting(conn, "klogUrl")?.unwrap_or_default().trim().trim_end_matches('/').to_string();
    let key = db::setting(conn, "klogKey")?.unwrap_or_default().trim().to_string();
    Ok((!url.is_empty() && !key.is_empty()).then_some((url, key)))
}

fn item_of(conn: &Connection, tmdb: i64) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM items WHERE kind = 'movie' AND tmdb_id = ?1", [tmdb], |r| r.get(0))
        .optional()?)
}

async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
    match resp.status().as_u16() {
        401 => bail!("klog_bad_key"),
        200..=299 => Ok(resp),
        s => bail!("klog_http:{s}"),
    }
}

async fn get_changes(http: &reqwest::Client, url: &str, key: &str, since: i64) -> Result<Changes> {
    let resp = http.get(format!("{url}/sync/changes")).query(&[("since", since)]).bearer_auth(key).send().await?;
    // -- Otra cosa que no es K-Log (o la página de inicio de sesión de Authelia): no es JSON de cambios.
    let text = check(resp).await?.text().await?;
    serde_json::from_str(&text).map_err(|_| anyhow!("klog_not_klog"))
}

/// Comprueba la dirección y la clave sin cambiar nada.
pub async fn test(http: &reqwest::Client, url: &str, key: &str) -> Result<()> {
    get_changes(http, url.trim().trim_end_matches('/'), key.trim(), i64::from(i32::MAX)).await.map(|_| ())
}

pub async fn sync(app: &AppHandle) -> Result<SyncResult> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        bail!("klog_busy");
    }
    let _running = Running;
    let state = app.state::<AppState>();
    let (url, key, since) = {
        let conn = state.db();
        let (url, key) = config(&conn)?.ok_or_else(|| anyhow!("klog_not_configured"))?;
        let since = db::setting(&conn, "klogRev")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        (url, key, since)
    };
    let http = state.http.clone();
    let changes = get_changes(&http, &url, &key, since).await?;
    if since == 0 {
        let copy = state.data_dir.join("kmovies-before-klog.db");
        if !copy.exists() {
            state.db().execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
        }
    }
    // -- Películas que llegan y aquí no están: su ficha, de TMDb. Menos las que se quitaron aquí de Pendientes después.
    let missing: Vec<i64> = {
        let conn = state.db();
        let mut out = Vec::new();
        let wanted = changes.viewings.iter().filter(|v| !v.deleted).map(|v| v.tmdb);
        let mut listed = Vec::new();
        for m in changes.movies.iter().filter(|m| m.watchlist) {
            let gone: Option<String> =
                conn.query_row("SELECT updated_at FROM sync_unlisted WHERE tmdb = ?1", [m.tmdb], |r| r.get(0)).optional()?;
            if gone.is_none_or(|at| m.updated_at > at) {
                listed.push(m.tmdb);
            }
        }
        for t in wanted.chain(listed) {
            if !out.contains(&t) && item_of(&conn, t)?.is_none() {
                out.push(t);
            }
        }
        out
    };
    if !missing.is_empty() {
        let (client, language) = library::client(app)?;
        for t in &missing {
            library::ensure_item(app, &client, &language, "movie", *t, library::no_link).await?;
        }
    }
    let received = {
        let conn = state.db();
        // -- Hasta que se aplica lo recibido son fichas sin nada: si otra acción ha borrado alguna, a la próxima.
        for t in missing {
            if item_of(&conn, t)?.is_none() {
                bail!("klog_busy");
            }
        }
        let tx = conn.unchecked_transaction()?;
        let n = apply(&tx, &changes)?;
        db::set_setting(&tx, "klogRev", &changes.rev.to_string())?;
        tx.commit()?;
        n
    };
    let sent = push(app, &http, &url, &key).await?;
    {
        let conn = state.db();
        let now: String = conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0))?;
        db::set_setting(&conn, "klogLastSync", &now)?;
        conn.execute("DELETE FROM settings WHERE key = 'klogError'", [])?;
    }
    if received > 0 {
        let _ = app.emit("library-changed", ());
    }
    Ok(SyncResult { received, sent })
}

/// Lo que llega de K-Log. Devuelve cuántos cambios ha habido aquí.
fn apply(tx: &Connection, ch: &Changes) -> Result<usize> {
    let day = db::LOCAL_DAY;
    let mut n = 0;
    let mut touched = Vec::new();
    for v in &ch.viewings {
        let local: Option<(i64, String, i64)> = tx
            .query_row("SELECT id, updated_at, item_id FROM history WHERE uid = ?1", [&v.uid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((id, at, old_item)) = local {
            tx.execute("UPDATE history SET synced = 1 WHERE id = ?1", [id])?;
            if v.updated_at <= at {
                continue;
            }
            if v.deleted {
                tx.execute("DELETE FROM history WHERE id = ?1", [id])?;
                tx.execute("DELETE FROM sync_deleted WHERE uid = ?1", [&v.uid])?;
            } else {
                let Some(item) = item_of(tx, v.tmdb)? else { continue };
                // -- La hora del reproductor se conserva si el día sigue siendo el mismo.
                tx.execute(
                    &format!("UPDATE history SET item_id = ?2, rating = ?3, watched_at = CASE WHEN {day} = ?4 THEN watched_at ELSE ?4 END WHERE id = ?1"),
                    params![id, item, v.rating, v.day],
                )?;
                tx.execute("UPDATE history SET updated_at = ?2, dirty = 0 WHERE id = ?1", params![id, v.updated_at])?;
                touched.push(item);
            }
            touched.push(old_item);
            n += 1;
            continue;
        }
        let Some(item) = item_of(tx, v.tmdb)? else { continue };
        // -- El mismo visionado que ya estaba aquí sin enlazar (la primera vez, o apuntado en los dos sitios).
        let twin: Option<(i64, String)> = tx
            .query_row(
                &format!("SELECT id, updated_at FROM history WHERE item_id = ?1 AND synced = 0 AND {day} = ?2 ORDER BY id LIMIT 1"),
                params![item, v.day],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if v.deleted {
            // -- Borrado allí antes de enlazarlo (p. ej. en la web antes de la primera sincronización): también aquí.
            if let Some((id, _)) = twin.filter(|t| v.updated_at > t.1) {
                tx.execute("DELETE FROM history WHERE id = ?1", [id])?;
                touched.push(item);
                n += 1;
            }
            continue;
        }
        match twin {
            Some((id, at)) => {
                tx.execute("UPDATE history SET uid = ?2, synced = 1 WHERE id = ?1", params![id, v.uid])?;
                if v.updated_at > at {
                    tx.execute("UPDATE history SET rating = ?2 WHERE id = ?1", params![id, v.rating])?;
                    tx.execute("UPDATE history SET updated_at = ?2, dirty = 0 WHERE id = ?1", params![id, v.updated_at])?;
                }
            }
            None => {
                let source = match v.source.as_str() {
                    s @ ("manual" | "player" | "letterboxd" | "kmovies4") => s,
                    _ => "klog",
                };
                tx.execute(
                    "INSERT INTO history (item_id, watched_at, rating, source, uid) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![item, v.day, v.rating, source, v.uid],
                )?;
                tx.execute("UPDATE history SET updated_at = ?2, dirty = 0, synced = 1 WHERE uid = ?1", params![v.uid, v.updated_at])?;
                n += 1;
            }
        }
        touched.push(item);
    }
    for m in &ch.movies {
        let Some(item) = item_of(tx, m.tmdb)? else { continue };
        let (on, at): (bool, String) =
            tx.query_row("SELECT watchlist, watchlist_updated_at FROM items WHERE id = ?1", [item], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if m.updated_at <= at {
            continue;
        }
        if on != m.watchlist {
            // -- K-Movies guarda «AAAA-MM-DD HH:MM:SS».
            let since = m.watchlist.then(|| m.watchlist_at.as_deref().unwrap_or(&m.updated_at).replace('T', " ").chars().take(19).collect::<String>());
            tx.execute("UPDATE items SET watchlist = ?2, watchlist_at = ?3 WHERE id = ?1", params![item, m.watchlist, since])?;
            n += 1;
        }
        tx.execute("UPDATE items SET watchlist_updated_at = ?2, watchlist_dirty = 0 WHERE id = ?1", params![item, m.updated_at])?;
    }
    touched.sort_unstable();
    touched.dedup();
    for item in touched {
        db::fix_rewatch(tx, item)?;
    }
    Ok(n)
}

/// La ficha de una película para K-Log (por si allí no está).
fn meta(conn: &Connection, item: i64) -> Result<Value> {
    let people = |role: &str| -> Result<Vec<String>> {
        let mut stmt = conn.prepare(
            "SELECT q.name FROM item_people p JOIN people q ON q.id = p.person_id WHERE p.item_id = ?1 AND p.role = ?2 ORDER BY p.ord LIMIT 15",
        )?;
        Ok(stmt.query_map(params![item, role], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    };
    let list = |s: String| serde_json::from_str::<Value>(&s).unwrap_or(json!([]));
    let mut m = conn.query_row(
        "SELECT tmdb_id, imdb_id, title, original_title, year, release_date, runtime, overview, genres, countries, original_language,
                poster_url, backdrop_url, tmdb_rating FROM items WHERE id = ?1",
        [item],
        |r| {
            Ok(json!({
                "tmdb": r.get::<_, i64>(0)?, "imdb": r.get::<_, Option<String>>(1)?, "title": r.get::<_, String>(2)?,
                "originalTitle": r.get::<_, Option<String>>(3)?, "year": r.get::<_, Option<i64>>(4)?, "releaseDate": r.get::<_, Option<String>>(5)?,
                "runtime": r.get::<_, Option<i64>>(6)?, "overview": r.get::<_, Option<String>>(7)?, "genres": list(r.get(8)?), "countries": list(r.get(9)?),
                "language": r.get::<_, Option<String>>(10)?, "poster": r.get::<_, Option<String>>(11)?, "backdrop": r.get::<_, Option<String>>(12)?,
                "tmdbRating": r.get::<_, Option<f64>>(13)?,
            }))
        },
    )?;
    m["directors"] = json!(people("director")?);
    m["cast"] = json!(people("cast")?);
    Ok(m)
}

/// Lo marcado de aquí, a K-Log. Devuelve cuántos cambios se han mandado.
async fn push(app: &AppHandle, http: &reqwest::Client, url: &str, key: &str) -> Result<usize> {
    let state = app.state::<AppState>();
    type Row = (i64, String, i64, String, Option<f64>, String, String, i64);
    let (body, rows, tombs, lists, count) = {
        let conn = state.db();
        let day = db::LOCAL_DAY.replace("watched_at", "h.watched_at");
        let rows: Vec<Row> = conn
            .prepare(&format!(
                "SELECT h.id, h.uid, i.tmdb_id, {day}, h.rating, h.source, h.updated_at, h.item_id
                 FROM history h JOIN items i ON i.id = h.item_id WHERE h.dirty = 1 AND i.tmdb_id IS NOT NULL"
            ))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let tombs: Vec<(String, String)> = conn
            .prepare("SELECT uid, deleted_at FROM sync_deleted")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let lists: Vec<(i64, bool, Option<String>, String)> = conn
            .prepare("SELECT id, watchlist, watchlist_at, watchlist_updated_at FROM items WHERE watchlist_dirty = 1 AND tmdb_id IS NOT NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        // -- Quitadas de Pendientes y borradas aquí (si la película ha vuelto, ya va con su propio estado).
        conn.execute("DELETE FROM sync_unlisted WHERE tmdb IN (SELECT tmdb_id FROM items WHERE tmdb_id IS NOT NULL)", [])?;
        let unlisted: Vec<(i64, String)> = conn
            .prepare("SELECT tmdb, updated_at FROM sync_unlisted")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let count = rows.len() + tombs.len() + lists.len() + unlisted.len();
        if count == 0 {
            return Ok(0);
        }
        let mut items: Vec<i64> = rows.iter().map(|r| r.7).chain(lists.iter().map(|l| l.0)).collect();
        items.sort_unstable();
        items.dedup();
        let mut movies = Vec::new();
        for id in items {
            let m = meta(&conn, id)?;
            let mut entry = json!({ "tmdb": m["tmdb"].clone(), "meta": m });
            if let Some((_, on, since, at)) = lists.iter().find(|l| l.0 == id) {
                entry["watchlist"] = json!(on);
                entry["watchlistAt"] = json!(since);
                entry["updatedAt"] = json!(at);
            }
            movies.push(entry);
        }
        for (tmdb, at) in &unlisted {
            movies.push(json!({ "tmdb": tmdb, "watchlist": false, "watchlistAt": null, "updatedAt": at }));
        }
        let viewings: Vec<Value> = rows
            .iter()
            .map(|r| json!({ "uid": r.1, "tmdb": r.2, "day": r.3, "rating": r.4, "source": r.5, "updatedAt": r.6 }))
            .chain(tombs.iter().map(|t| json!({ "uid": t.0, "deleted": true, "updatedAt": t.1 })))
            .collect();
        (json!({ "movies": movies, "viewings": viewings }), rows, tombs, (lists, unlisted), count)
    };
    check(http.post(format!("{url}/sync/push")).bearer_auth(key).json(&body).timeout(Duration::from_secs(120)).send().await?).await?;
    // -- Solo lo que no ha vuelto a cambiar mientras se mandaba.
    let conn = state.db();
    let tx = conn.unchecked_transaction()?;
    for r in &rows {
        tx.execute("UPDATE history SET dirty = 0, synced = 1 WHERE id = ?1 AND updated_at = ?2", params![r.0, r.6])?;
    }
    for t in &tombs {
        tx.execute("DELETE FROM sync_deleted WHERE uid = ?1 AND deleted_at = ?2", params![t.0, t.1])?;
    }
    for l in &lists.0 {
        tx.execute("UPDATE items SET watchlist_dirty = 0 WHERE id = ?1 AND watchlist_updated_at = ?2", params![l.0, l.3])?;
    }
    for (tmdb, at) in &lists.1 {
        tx.execute("DELETE FROM sync_unlisted WHERE tmdb = ?1 AND updated_at = ?2", params![tmdb, at])?;
    }
    tx.commit()?;
    Ok(count)
}

/// ¿Hay algo de aquí por mandar? (Lo mismo que manda push.)
fn pending(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM history h JOIN items i ON i.id = h.item_id WHERE h.dirty = 1 AND i.tmdb_id IS NOT NULL)
             OR EXISTS (SELECT 1 FROM sync_deleted)
             OR EXISTS (SELECT 1 FROM sync_unlisted)
             OR EXISTS (SELECT 1 FROM items WHERE watchlist_dirty = 1 AND tmdb_id IS NOT NULL)",
        [],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

/// Si está configurado: lo que cambia aquí se manda al momento (se mira cada 2 s) y lo de K-Log se trae cada 30 s.
/// Si falla, no se reintenta hasta pasados 30 s. Los errores quedan en el ajuste klogError (los enseña Ajustes → K-Log).
#[allow(dead_code)] // Media Hub no sincroniza con K-Log.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        let every = Duration::from_secs(30);
        let mut last: Option<Instant> = None;
        let mut failed = false;
        loop {
            let (configured, waiting) = {
                let state = app.state::<AppState>();
                let conn = state.db();
                (config(&conn).ok().flatten().is_some(), pending(&conn))
            };
            let since = last.map(|t| t.elapsed());
            let due = since.is_none_or(|d| d >= every) || (waiting && !failed);
            if configured && due {
                last = Some(Instant::now());
                failed = false;
                if let Err(e) = sync(&app).await {
                    let msg = e.to_string();
                    if msg != "klog_busy" {
                        failed = true;
                        let state = app.state::<AppState>();
                        let _ = db::set_setting(&state.db(), "klogError", &msg);
                    }
                }
                let _ = app.emit("klog-synced", ());
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

/// ¿Queda algo por mandar a K-Log? (Al cerrar K-Movies: entonces se espera a mandarlo, ver tray.rs.)
pub fn has_pending(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let conn = state.db();
    config(&conn).ok().flatten().is_some() && pending(&conn)
}

/// Manda lo que quede, como mucho 5 s (si no se puede, va la próxima vez que se abra K-Movies).
pub async fn flush(app: &AppHandle) {
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        // -- Si justo había una en marcha, se espera a que acabe y se manda lo que quede.
        loop {
            match sync(app).await {
                Err(e) if e.to_string() == "klog_busy" => tokio::time::sleep(Duration::from_millis(200)).await,
                _ => break,
            }
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let dir = std::env::temp_dir().join(format!("klog-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.db", rand_name()));
        let c = db::open(&path).unwrap();
        c.execute_batch(
            "INSERT INTO items (id, tmdb_id, title) VALUES (1, 10, 'Uno'), (2, 20, 'Dos');
             INSERT INTO history (item_id, watched_at, source) VALUES (1, '2024-05-01', 'letterboxd');
             UPDATE history SET updated_at = '1970-01-01T00:00:00.000Z';",
        )
        .unwrap();
        c
    }
    fn rand_name() -> String {
        format!("{:?}", std::time::SystemTime::now()).replace(|c: char| !c.is_ascii_digit(), "")
    }
    fn viewing(uid: &str, tmdb: i64, day: &str, rating: Option<f64>, deleted: bool, at: &str) -> RemoteViewing {
        RemoteViewing { uid: uid.into(), tmdb, day: day.into(), rating, source: "web".into(), deleted, updated_at: at.into() }
    }

    #[test]
    fn primera_vez_enlaza_y_luego_gana_lo_mas_reciente() {
        let c = conn();
        // -- La primera vez: el de allí se enlaza con el de aquí (mismo día) y manda su nota.
        let ch = Changes { rev: 5, movies: vec![], viewings: vec![viewing("web-1", 10, "2024-05-01", Some(4.0), false, "2026-12-03T10:00:00.000Z")] };
        apply(&c, &ch).unwrap();
        let (uid, rating, dirty): (String, Option<f64>, i64) =
            c.query_row("SELECT uid, rating, dirty FROM history WHERE item_id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((uid.as_str(), rating, dirty), ("web-1", Some(4.0), 0));
        // -- Uno nuevo de allí entra; uno nuevo de aquí queda marcado para mandar.
        apply(&c, &Changes { rev: 6, movies: vec![], viewings: vec![viewing("web-2", 20, "2025-01-01", None, false, "2026-12-03T10:00:00.000Z")] }).unwrap();
        c.execute("INSERT INTO history (item_id, watched_at, source) VALUES (2, '2026-12-01 20:00:00', 'player')", []).unwrap();
        let dirty: i64 = c.query_row("SELECT COUNT(*) FROM history WHERE dirty = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(dirty, 1);
        // -- Lo rebotado (misma hora) no cambia nada; uno más antiguo tampoco.
        assert_eq!(apply(&c, &ch).unwrap(), 0);
        apply(&c, &Changes { rev: 7, movies: vec![], viewings: vec![viewing("web-1", 10, "2024-05-01", Some(1.0), false, "2020-01-01T00:00:00.000Z")] }).unwrap();
        let rating: Option<f64> = c.query_row("SELECT rating FROM history WHERE uid = 'web-1'", [], |r| r.get(0)).unwrap();
        assert_eq!(rating, Some(4.0));
        // -- Borrado allí: se borra aquí sin dejar marca para devolverlo.
        apply(&c, &Changes { rev: 8, movies: vec![], viewings: vec![viewing("web-1", 10, "2024-05-01", None, true, "2026-12-04T00:00:00.000Z")] }).unwrap();
        let (rows, marks): (i64, i64) = c
            .query_row("SELECT (SELECT COUNT(*) FROM history WHERE item_id = 1), (SELECT COUNT(*) FROM sync_deleted)", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((rows, marks), (0, 0));
        // -- Borrado allí antes de enlazar: se borra aquí y no vuelve.
        c.execute("INSERT INTO history (item_id, watched_at, source) VALUES (1, '2023-03-03', 'letterboxd')", []).unwrap();
        c.execute("UPDATE history SET updated_at = '1970-01-01T00:00:00.000Z' WHERE watched_at = '2023-03-03'", []).unwrap();
        apply(&c, &Changes { rev: 9, movies: vec![], viewings: vec![viewing("web-3", 10, "2023-03-03", None, true, "2026-12-04T00:00:00.000Z")] }).unwrap();
        let left: i64 = c.query_row("SELECT COUNT(*) FROM history WHERE watched_at = '2023-03-03'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        // -- Borrado aquí uno que K-Log conoce: deja marca.
        c.execute("DELETE FROM history WHERE uid = 'web-2'", []).unwrap();
        let marks: i64 = c.query_row("SELECT COUNT(*) FROM sync_deleted WHERE uid = 'web-2'", [], |r| r.get(0)).unwrap();
        assert_eq!(marks, 1);
    }

    #[test]
    fn quitada_de_pendientes_y_borrada_se_avisa_y_no_vuelve() {
        let c = conn();
        c.execute("INSERT INTO items (id, tmdb_id, title, watchlist) VALUES (3, 30, 'Tres', 1)", []).unwrap();
        // -- Como hace K-Movies al quitarla de Pendientes (sin archivos ni historial): la desmarca y la borra.
        c.execute("UPDATE items SET watchlist = 0 WHERE id = 3", []).unwrap();
        db::prune_orphans(&c).unwrap();
        let at: String = c.query_row("SELECT updated_at FROM sync_unlisted WHERE tmdb = 30", [], |r| r.get(0)).unwrap();
        assert!(at.starts_with("20"));
        assert!(pending(&c));
        // -- Lo de allí, más antiguo, no la vuelve a poner (ni a crear).
        let old = RemoteMovie { tmdb: 30, watchlist: true, watchlist_at: None, updated_at: "2000-01-01T00:00:00.000Z".into() };
        apply(&c, &Changes { rev: 1, movies: vec![old], viewings: vec![] }).unwrap();
        let items: i64 = c.query_row("SELECT COUNT(*) FROM items WHERE tmdb_id = 30", [], |r| r.get(0)).unwrap();
        assert_eq!(items, 0);
    }

    #[test]
    fn identificar_otra_pelicula_vuelve_a_mandar_sus_visionados() {
        let c = conn();
        c.execute("UPDATE history SET dirty = 0, synced = 1", []).unwrap();
        c.execute("UPDATE items SET watchlist = 1 WHERE id = 1", []).unwrap();
        c.execute("UPDATE items SET watchlist_dirty = 0 WHERE id = 1", []).unwrap();
        assert!(!pending(&c));
        // -- Como hace «Identificar» (upsert_details): la misma ficha pasa a ser otra película.
        c.execute("UPDATE items SET tmdb_id = 11 WHERE id = 1", []).unwrap();
        let (dirty, list): (i64, i64) = c
            .query_row("SELECT (SELECT dirty FROM history WHERE item_id = 1), (SELECT watchlist_dirty FROM items WHERE id = 1)", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((dirty, list), (1, 1));
        let old: i64 = c.query_row("SELECT COUNT(*) FROM sync_unlisted WHERE tmdb = 10", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 1);
        // -- Rellenar la ficha con la misma película no marca nada.
        c.execute("UPDATE history SET dirty = 0", []).unwrap();
        c.execute("UPDATE items SET tmdb_id = 11 WHERE id = 1", []).unwrap();
        let dirty: i64 = c.query_row("SELECT dirty FROM history WHERE item_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(dirty, 0);
    }

    #[test]
    fn pendientes_en_los_dos_sentidos() {
        let c = conn();
        let m = |on: bool, at: &str| RemoteMovie { tmdb: 20, watchlist: on, watchlist_at: Some("2026-12-03T09:00:00.000Z".into()), updated_at: at.into() };
        apply(&c, &Changes { rev: 1, movies: vec![m(true, "2026-12-03T09:00:00.000Z")], viewings: vec![] }).unwrap();
        let (on, since, dirty): (bool, String, i64) =
            c.query_row("SELECT watchlist, watchlist_at, watchlist_dirty FROM items WHERE id = 2", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!((on, since.as_str(), dirty), (true, "2026-12-03 09:00:00", 0));
        // -- Cambiado aquí: queda marcado, y lo de allí más antiguo no lo pisa.
        c.execute("UPDATE items SET watchlist = 0 WHERE id = 2", []).unwrap();
        apply(&c, &Changes { rev: 2, movies: vec![m(true, "2026-12-03T09:00:00.000Z")], viewings: vec![] }).unwrap();
        let (on, dirty): (bool, i64) = c.query_row("SELECT watchlist, watchlist_dirty FROM items WHERE id = 2", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((on, dirty), (false, 1));
    }
}
