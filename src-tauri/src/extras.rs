//! Copias de seguridad de la base de datos, estadísticas de lo visto y calendario de estrenos.

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Carpeta por defecto de las copias (la que pidió el usuario).
pub const DEFAULT_BACKUP_DIR: &str = r"G:\Series Hub Backup";
/// Cuántas copias diarias se guardan.
const KEEP: usize = 14;

// ---------------------------------------------------------------------------
// Copias de seguridad
// ---------------------------------------------------------------------------

pub fn backup_dir(conn: &Connection) -> PathBuf {
    crate::db::setting(conn, "backupDir")
        .ok()
        .flatten()
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_BACKUP_DIR))
}

/// Copia coherente de la base de datos (`VACUUM INTO`) como `serieshub-AAAA-MM-DD.db`; se quedan
/// las últimas 14.
pub fn backup(conn: &Connection, dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).with_context(|| format!("backup_dir_unavailable: {}", dir.display()))?;
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    let path = dir.join(format!("serieshub-{today}.db"));
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('lastBackup', ?1)",
        [&today],
    )?;
    prune(dir)?;
    Ok(path)
}

fn prune(dir: &Path) -> Result<()> {
    let mut copies: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("serieshub-") && n.ends_with(".db"))
        })
        .collect();
    copies.sort();
    while copies.len() > KEEP {
        let _ = std::fs::remove_file(copies.remove(0));
    }
    Ok(())
}

/// Una copia al día como mucho (si la unidad está conectada y no se ha desactivado).
pub fn auto_backup(conn: &Connection) -> Result<Option<PathBuf>> {
    if crate::db::setting(conn, "autoBackup")?.as_deref() == Some("false") {
        return Ok(None);
    }
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    if crate::db::setting(conn, "lastBackup")?.as_deref() == Some(today.as_str()) {
        return Ok(None);
    }
    let dir = backup_dir(conn);
    // Unidad desconectada (p. ej. G: sin montar): no se intenta.
    let root = dir.ancestors().last().map(Path::to_path_buf).unwrap_or_default();
    if !root.as_os_str().is_empty() && !root.exists() {
        return Ok(None);
    }
    backup(conn, &dir).map(Some)
}

// ---------------------------------------------------------------------------
// Estadísticas
// ---------------------------------------------------------------------------

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub series_minutes: i64,
    pub movie_minutes: i64,
    pub episodes: i64,
    pub movies: i64,
    pub series_started: i64,
    pub series_completed: i64,
    pub streak_current: i64,
    pub streak_best: i64,
    /// Últimos 12 meses (`AAAA-MM`), del más antiguo al actual.
    pub months: Vec<Month>,
    pub top_series: Vec<TopSeries>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Month {
    pub month: String,
    pub minutes: i64,
    pub episodes: i64,
    pub movies: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSeries {
    pub item_id: i64,
    pub title: String,
    pub episodes: i64,
    pub minutes: i64,
}

// Fecha local del visionado (las de `datetime('now')` van en UTC; las de solo día, tal cual).
const EP_DAY: &str = "CASE WHEN length(w.watched_at) > 10 THEN date(w.watched_at, 'localtime') ELSE w.watched_at END";
const MOVIE_DAY: &str = "CASE WHEN length(h.watched_at) > 10 THEN date(h.watched_at, 'localtime') ELSE substr(h.watched_at, 1, 10) END";
// Duración de un episodio: la suya, la de la serie o 40 min.
const EP_MIN: &str = "COALESCE(e.runtime, i.runtime, 40)";

pub fn stats(conn: &Connection) -> Result<Stats> {
    let mut s = Stats::default();
    let ep_from = format!(
        "FROM episode_watches w JOIN items i ON i.id = w.item_id
         LEFT JOIN episodes e ON e.item_id = w.item_id AND e.season = w.season AND e.episode = w.episode
         WHERE i.kind = 'series'"
    );
    (s.episodes, s.series_minutes, s.series_started) = conn.query_row(
        &format!("SELECT COUNT(*), COALESCE(SUM({EP_MIN}), 0), COUNT(DISTINCT w.item_id) {ep_from}"),
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    (s.movies, s.movie_minutes) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(COALESCE(i.runtime, 100)), 0)
         FROM history h JOIN items i ON i.id = h.item_id WHERE i.kind = 'movie'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Terminada: todos los episodios emitidos (sin especiales) vistos.
    s.series_completed = conn.query_row(
        "SELECT COUNT(*) FROM items i WHERE i.kind = 'series'
           AND EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = i.id)
           AND NOT EXISTS (SELECT 1 FROM episodes e WHERE e.item_id = i.id AND e.season > 0
                             AND e.air_date IS NOT NULL AND e.air_date <= date('now')
                             AND NOT EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = e.item_id
                                               AND w.season = e.season AND w.episode = e.episode))",
        [],
        |r| r.get(0),
    )?;

    // Meses.
    let mut months: Vec<Month> = conn
        .prepare(
            "WITH RECURSIVE m(n, month) AS (
                 SELECT 0, strftime('%Y-%m', 'now', 'localtime', 'start of month')
                 UNION ALL SELECT n + 1, strftime('%Y-%m', 'now', 'localtime', 'start of month', printf('-%d months', n + 1))
                 FROM m WHERE n < 11)
             SELECT month FROM m ORDER BY month",
        )?
        .query_map([], |r| Ok(Month { month: r.get(0)?, minutes: 0, episodes: 0, movies: 0 }))?
        .collect::<rusqlite::Result<_>>()?;
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT substr({EP_DAY}, 1, 7) AS m, COUNT(*), SUM({EP_MIN}) {ep_from} GROUP BY m"
        ))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        for row in rows {
            let (m, n, min) = row?;
            if let Some(month) = months.iter_mut().find(|x| x.month == m) {
                month.episodes += n;
                month.minutes += min;
            }
        }
        let mut stmt = conn.prepare(&format!(
            "SELECT substr({MOVIE_DAY}, 1, 7) AS m, COUNT(*), SUM(COALESCE(i.runtime, 100))
             FROM history h JOIN items i ON i.id = h.item_id WHERE i.kind = 'movie' GROUP BY m"
        ))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        for row in rows {
            let (m, n, min) = row?;
            if let Some(month) = months.iter_mut().find(|x| x.month == m) {
                month.movies += n;
                month.minutes += min;
            }
        }
    }
    s.months = months;

    s.top_series = conn
        .prepare(&format!(
            "SELECT i.id, i.title, COUNT(*) AS n, SUM({EP_MIN}) {ep_from} GROUP BY i.id ORDER BY n DESC, i.title LIMIT 8"
        ))?
        .query_map([], |r| Ok(TopSeries { item_id: r.get(0)?, title: r.get(1)?, episodes: r.get(2)?, minutes: r.get(3)? }))?
        .collect::<rusqlite::Result<_>>()?;

    // Rachas: días seguidos con algo visto.
    let days: Vec<String> = conn
        .prepare(&format!(
            "SELECT DISTINCT d FROM (
                 SELECT {EP_DAY} AS d FROM episode_watches w
                 UNION SELECT {MOVIE_DAY} FROM history h)
             WHERE d IS NOT NULL ORDER BY d"
        ))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let today: String = conn.query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?;
    (s.streak_current, s.streak_best) = streaks(&days, &today);
    Ok(s)
}

fn day_number(d: &str) -> Option<i64> {
    let mut it = d.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    // Días desde una fecha fija (algoritmo de los días civiles).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe)
}

/// (racha actual, mejor racha). La actual cuenta si el último día es hoy o ayer.
fn streaks(days: &[String], today: &str) -> (i64, i64) {
    let nums: Vec<i64> = days.iter().filter_map(|d| day_number(d)).collect();
    let (mut best, mut run) = (0, 0);
    let mut prev: Option<i64> = None;
    for &n in &nums {
        run = if prev == Some(n - 1) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(n);
    }
    let current = match (prev, day_number(today)) {
        (Some(last), Some(t)) if t - last <= 1 => run,
        _ => 0,
    };
    (current, best)
}

// ---------------------------------------------------------------------------
// Calendario
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEntry {
    pub item_id: i64,
    pub show: String,
    pub season: i64,
    pub episode: i64,
    pub title: Option<String>,
    pub air_date: String,
    pub on_disk: bool,
    pub watched: bool,
}

/// Episodios de tus series emitidos en los últimos 14 días o que se emiten en los próximos 120.
pub fn calendar(conn: &Connection) -> Result<Vec<CalendarEntry>> {
    let mut stmt = conn.prepare(
        "SELECT e.item_id, i.title, e.season, e.episode, e.title, e.air_date,
                EXISTS (SELECT 1 FROM files f WHERE f.item_id = e.item_id AND f.season = e.season
                          AND e.episode BETWEEN f.episode AND COALESCE(f.episode_end, f.episode)),
                EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = e.item_id
                          AND w.season = e.season AND w.episode = e.episode)
         FROM episodes e JOIN items i ON i.id = e.item_id
         WHERE i.kind = 'series' AND e.season > 0 AND e.air_date IS NOT NULL
           AND e.air_date BETWEEN date('now', 'localtime', '-14 days') AND date('now', 'localtime', '+120 days')
         ORDER BY e.air_date, i.title, e.season, e.episode",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(CalendarEntry {
            item_id: r.get(0)?,
            show: r.get(1)?,
            season: r.get(2)?,
            episode: r.get(3)?,
            title: r.get(4)?,
            air_date: r.get(5)?,
            on_disk: r.get(6)?,
            watched: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// El id de la ficha con ese TMDb (para las recomendaciones que ya tienes).
pub fn item_by_tmdb(conn: &Connection, kind: &str, tmdb: i64) -> Result<Option<(i64, bool)>> {
    Ok(conn
        .query_row(
            "SELECT id, watchlist FROM items WHERE kind = ?1 AND tmdb_id = ?2",
            params![kind, tmdb],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_counting() {
        let d = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(streaks(&d(&["2026-12-16", "2026-12-17", "2026-12-18"]), "2026-12-18"), (3, 3));
        assert_eq!(streaks(&d(&["2026-12-16", "2026-12-17"]), "2026-12-18"), (2, 2));
        assert_eq!(streaks(&d(&["2026-11-29", "2026-11-30", "2026-12-01", "2026-12-10"]), "2026-12-18"), (0, 3));
        assert_eq!(streaks(&d(&["2024-02-28", "2024-02-29", "2024-03-01"]), "2024-03-01"), (3, 3));
        assert_eq!(streaks(&[], "2026-12-18"), (0, 0));
    }

    #[test]
    fn stats_calendar_and_backup_on_test_db() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        conn.execute_batch(
            "INSERT INTO items (id, kind, tmdb_id, title, runtime) VALUES (1, 'series', 10, 'Show', 30);
             INSERT INTO episodes (item_id, season, episode, title, air_date, runtime) VALUES
               (1, 1, 1, 'A', '2020-01-01', 25), (1, 1, 2, 'B', '2020-01-08', NULL),
               (1, 1, 3, 'C', date('now', '+3 days'), NULL);
             INSERT INTO episode_watches (item_id, season, episode, watched_at, source) VALUES
               (1, 1, 1, datetime('now'), 'manual'), (1, 1, 2, datetime('now'), 'manual');",
        )
        .unwrap();
        let s = stats(&conn).unwrap();
        assert_eq!((s.episodes, s.series_minutes, s.series_completed), (2, 55, 1));
        assert_eq!(s.months.len(), 12);
        assert_eq!(s.months.last().unwrap().episodes, 2);
        assert_eq!(s.streak_current, 1);
        let cal = calendar(&conn).unwrap();
        assert_eq!(cal.len(), 1);
        assert_eq!((cal[0].episode, cal[0].on_disk), (3, false));

        let dir = std::env::temp_dir().join("serieshub-backup-test");
        let _ = std::fs::remove_dir_all(&dir);
        let path = backup(&conn, &dir).unwrap();
        assert!(path.exists());
        backup(&conn, &dir).unwrap(); // el mismo día: se reemplaza
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
