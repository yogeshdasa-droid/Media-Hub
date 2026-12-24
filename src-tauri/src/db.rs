//! SQLite: apertura, migraciones y consultas.

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_init.sql"),
    include_str!("../migrations/002_file_prefs.sql"),
    include_str!("../migrations/003_file_sub_style.sql"),
    include_str!("../migrations/004_item_frame.sql"),
    include_str!("../migrations/005_no_zero_rating.sql"),
    include_str!("../migrations/006_klog_sync.sql"),
    include_str!("../migrations/007_klog_unlisted.sql"),
    include_str!("../migrations/008_klog_identify.sql"),
    include_str!("../migrations/009_series.sql"),
    include_str!("../migrations/010_episode_links.sql"),
    include_str!("../migrations/011_podcasts.sql"),
    include_str!("../migrations/012_podcast_channels.sql"),
    include_str!("../migrations/013_repair.sql"),
];

/// Versión de la base de datos que entiende este programa.
pub const VERSION: i64 = MIGRATIONS.len() as i64;

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    // Antes de cambiarle nada a una base de datos con cosas, una copia al lado (`serieshub-v12.db`).
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > 0 && version < VERSION {
        let copy = path.with_file_name(format!("serieshub-v{version}.db"));
        if !copy.exists()
            && let Err(e) = conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])
        {
            eprintln!("[db] copia antes de actualizar: {e}");
        }
    }
    prepare(&conn)?;
    Ok(conn)
}

/// Deja la conexión lista para usarse y la base de datos en la última versión.
pub fn prepare(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
    migrate(conn)
}

#[cfg(test)]
pub fn migrate_for_tests(conn: &Connection) {
    migrate(conn).unwrap();
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Ajustes

pub fn settings(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Bibliotecas

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: i64,
    pub path: String,
    pub kind: String,
    pub last_scan: Option<String>,
    pub file_count: i64,
}

pub fn libraries(conn: &Connection) -> Result<Vec<Library>> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.path, l.kind, l.last_scan, (SELECT COUNT(*) FROM files f WHERE f.library_id = l.id)
         FROM libraries l ORDER BY l.path",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Library { id: r.get(0)?, path: r.get(1)?, kind: r.get(2)?, last_scan: r.get(3)?, file_count: r.get(4)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Borra los items que ya no pintan nada: sin archivos, sin historial y fuera de Pendientes.
pub fn prune_orphans(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM items WHERE watchlist = 0
           AND NOT EXISTS (SELECT 1 FROM files f WHERE f.item_id = items.id)
           AND NOT EXISTS (SELECT 1 FROM history h WHERE h.item_id = items.id)
           AND NOT EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = items.id)",
        [],
    )?)
}

// ---------------------------------------------------------------------------
// Items

/// Lo justo para la rejilla, la ordenación y los filtros (se filtra en el frontend).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemSummary {
    pub id: i64,
    pub kind: String,
    pub tmdb_id: Option<i64>,
    pub imdb_id: Option<String>,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub release_date: Option<String>,
    pub runtime: Option<i64>,
    pub certification: Option<String>,
    pub genres: serde_json::Value,
    pub countries: serde_json::Value,
    pub languages: serde_json::Value,
    pub imdb_rating: Option<f64>,
    pub imdb_votes: Option<i64>,
    pub tmdb_rating: Option<f64>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    /// Fotograma del vídeo, para las que no tienen póster o fondo de TMDb.
    pub frame: Option<String>,
    pub matched: i64,
    pub watchlist: bool,
    pub added_at: String,
    pub file_count: i64,
    pub total_size: i64,
    pub has_subs: bool,
    pub directors: serde_json::Value,
    pub cast: serde_json::Value,
    pub watch_count: i64,
    pub last_watched: Option<String>,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    /// Cuándo se guardó la posición (para ordenar "Seguir viendo").
    pub playback_at: Option<String>,
    /// Tu nota (0,5–5): la del visionado más reciente que tenga.
    pub my_rating: Option<f64>,
    /// Series: episodios en disco (sin especiales ni extras) y cuántos de ellos están vistos.
    pub episode_count: i64,
    pub watched_episodes: i64,
    pub season_count: Option<i64>,
    pub status: Option<String>,
    /// Series: el episodio que toca ver (el que está a medias o el siguiente sin ver).
    pub next_episode: Option<NextEpisode>,
    /// Series: episodios ya emitidos (sin especiales) que no tienes en disco.
    pub missing_episodes: i64,
    /// Series: el próximo episodio que se va a emitir, si TMDb lo sabe (`AAAA-MM-DD`).
    pub next_air: Option<NextAir>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NextAir {
    pub season: i64,
    pub episode: i64,
    pub air_date: String,
    pub title: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NextEpisode {
    pub file_id: i64,
    pub season: i64,
    pub episode: i64,
    pub title: Option<String>,
}

fn json_col(r: &rusqlite::Row, idx: usize) -> rusqlite::Result<serde_json::Value> {
    let s: Option<String> = r.get(idx)?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::Value::Array(vec![])))
}

pub fn list_items(conn: &Connection, cache_dir: &Path) -> Result<Vec<ItemSummary>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.kind, i.tmdb_id, i.imdb_id, i.title, i.original_title, i.year, i.release_date, i.runtime,
                i.certification, i.genres, i.countries, i.languages, i.imdb_rating, i.imdb_votes, i.tmdb_rating,
                i.poster, i.backdrop, i.matched, i.watchlist,
                COALESCE((SELECT MIN(f.added_at) FROM files f WHERE f.item_id = i.id), i.watchlist_at, i.added_at),
                (SELECT COUNT(*) FROM files f WHERE f.item_id = i.id),
                (SELECT COALESCE(SUM(f.size), 0) FROM files f WHERE f.item_id = i.id),
                (SELECT COALESCE(MAX(f.has_subs), 0) FROM files f WHERE f.item_id = i.id),
                (SELECT json_group_array(name) FROM (
                    SELECT p.name FROM item_people ip JOIN people p ON p.id = ip.person_id
                    WHERE ip.item_id = i.id AND ip.role = 'director' ORDER BY ip.ord)),
                (SELECT json_group_array(name) FROM (
                    SELECT p.name FROM item_people ip JOIN people p ON p.id = ip.person_id
                    WHERE ip.item_id = i.id AND ip.role = 'cast' ORDER BY ip.ord LIMIT 15)),
                (SELECT COUNT(*) FROM history h WHERE h.item_id = i.id),
                (SELECT MAX(h.watched_at) FROM history h WHERE h.item_id = i.id),
                pb.position, pb.duration, pb.updated_at,
                (SELECT h.rating FROM history h WHERE h.item_id = i.id AND h.rating IS NOT NULL
                 ORDER BY h.watched_at DESC, h.id DESC LIMIT 1),
                NULLIF(i.frame, ''),
                (SELECT COUNT(DISTINCT f.season * 10000 + f.episode) FROM files f
                  WHERE f.item_id = i.id AND f.season > 0 AND f.episode IS NOT NULL),
                (SELECT COUNT(*) FROM episode_watches w WHERE w.item_id = i.id AND w.season > 0 AND EXISTS (
                    SELECT 1 FROM files f WHERE f.item_id = i.id AND f.season = w.season AND f.episode = w.episode)),
                (SELECT COUNT(*) FROM episode_watches w WHERE w.item_id = i.id),
                (SELECT MAX(w.watched_at) FROM episode_watches w WHERE w.item_id = i.id),
                i.season_count, i.status,
                (SELECT COUNT(*) FROM episodes e WHERE e.item_id = i.id AND e.season > 0
                   AND e.air_date IS NOT NULL AND e.air_date <= date('now')
                   AND NOT EXISTS (SELECT 1 FROM files f WHERE f.item_id = i.id AND f.season = e.season
                                     AND e.episode BETWEEN f.episode AND COALESCE(f.episode_end, f.episode)))
         FROM items i LEFT JOIN playback pb ON pb.item_id = i.id",
    )?;
    let cache = |name: Option<String>| name.map(|n| cache_dir.join(n).to_string_lossy().into_owned());
    let rows = stmt.query_map([], |r| {
        Ok(ItemSummary {
            id: r.get(0)?,
            kind: r.get(1)?,
            tmdb_id: r.get(2)?,
            imdb_id: r.get(3)?,
            title: r.get(4)?,
            original_title: r.get(5)?,
            year: r.get(6)?,
            release_date: r.get(7)?,
            runtime: r.get(8)?,
            certification: r.get(9)?,
            genres: json_col(r, 10)?,
            countries: json_col(r, 11)?,
            languages: json_col(r, 12)?,
            imdb_rating: r.get(13)?,
            imdb_votes: r.get(14)?,
            tmdb_rating: r.get(15)?,
            poster: cache(r.get(16)?),
            backdrop: cache(r.get(17)?),
            matched: r.get(18)?,
            watchlist: r.get(19)?,
            added_at: r.get(20)?,
            file_count: r.get(21)?,
            total_size: r.get(22)?,
            has_subs: r.get(23)?,
            directors: json_col(r, 24)?,
            cast: json_col(r, 25)?,
            watch_count: r.get(26)?,
            last_watched: r.get(27)?,
            position: r.get(28)?,
            duration: r.get(29)?,
            playback_at: r.get(30)?,
            my_rating: r.get(31)?,
            frame: cache(r.get(32)?),
            episode_count: r.get(33)?,
            watched_episodes: r.get(34)?,
            season_count: r.get(37)?,
            status: r.get(38)?,
            next_episode: None,
            missing_episodes: r.get(39)?,
            next_air: None,
        })
        .map(|mut it: ItemSummary| {
            // En series, "vista" es cualquier episodio visto.
            if it.kind == "series" {
                it.watch_count = r.get(35).unwrap_or(0);
                it.last_watched = r.get(36).unwrap_or(None);
            }
            it
        })
    })?;
    let mut items: Vec<ItemSummary> = rows.collect::<rusqlite::Result<_>>()?;
    for it in items.iter_mut().filter(|i| i.kind == "series" && i.file_count > 0) {
        it.next_episode = next_episode(conn, it.id)?;
    }
    for it in items.iter_mut().filter(|i| i.kind == "series") {
        it.next_air = conn
            .query_row(
                // El próximo que se emite y que aún no tienes (a veces el archivo llega antes del estreno).
                "SELECT e.season, e.episode, e.air_date, e.title FROM episodes e
                 WHERE e.item_id = ?1 AND e.season > 0 AND e.air_date > date('now', 'localtime')
                   AND NOT EXISTS (SELECT 1 FROM files f WHERE f.item_id = e.item_id AND f.season = e.season
                                     AND e.episode BETWEEN f.episode AND COALESCE(f.episode_end, f.episode))
                 ORDER BY e.air_date, e.season, e.episode LIMIT 1",
                [it.id],
                |r| Ok(NextAir { season: r.get(0)?, episode: r.get(1)?, air_date: r.get(2)?, title: r.get(3)? }),
            )
            .optional()?;
    }
    Ok(items)
}

/// Un episodio de la ficha de una serie: lo de TMDb, su archivo (si lo tienes) y si está visto.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRow {
    pub season: i64,
    pub episode: i64,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime: Option<i64>,
    pub still_url: Option<String>,
    pub rating: Option<f64>,
    pub file_id: Option<i64>,
    pub path: Option<String>,
    pub size: Option<i64>,
    pub watched_at: Option<String>,
    /// Vídeo de YouTube vinculado (para verlo si no está en disco).
    pub youtube: Option<String>,
}

/// Todos los episodios de una serie: los de TMDb y los que solo están en disco, por orden.
pub fn episodes(conn: &Connection, item_id: i64) -> Result<Vec<EpisodeRow>> {
    let mut stmt = conn.prepare(
        "WITH keys AS (
             SELECT season, episode FROM episodes WHERE item_id = ?1
             UNION SELECT season, episode FROM files WHERE item_id = ?1 AND season IS NOT NULL AND episode IS NOT NULL
         )
         SELECT k.season, k.episode, e.title, e.overview, e.air_date, e.runtime, e.still_url, e.rating,
                f.id, f.path, f.size, w.watched_at, y.youtube
         FROM keys k
         LEFT JOIN episodes e ON e.item_id = ?1 AND e.season = k.season AND e.episode = k.episode
         LEFT JOIN files f ON f.id = (SELECT id FROM files g WHERE g.item_id = ?1 AND g.season = k.season
                                         AND k.episode BETWEEN g.episode AND COALESCE(g.episode_end, g.episode)
                                       ORDER BY g.size DESC LIMIT 1)
         LEFT JOIN episode_watches w ON w.item_id = ?1 AND w.season = k.season AND w.episode = k.episode
         LEFT JOIN episode_links y ON y.item_id = ?1 AND y.season = k.season AND y.episode = k.episode
         ORDER BY k.season = 0, k.season, k.episode",
    )?;
    let rows = stmt.query_map([item_id], |r| {
        Ok(EpisodeRow {
            season: r.get(0)?,
            episode: r.get(1)?,
            title: r.get(2)?,
            overview: r.get(3)?,
            air_date: r.get(4)?,
            runtime: r.get(5)?,
            still_url: r.get(6)?,
            rating: r.get(7)?,
            file_id: r.get(8)?,
            path: r.get(9)?,
            size: r.get(10)?,
            watched_at: r.get(11)?,
            youtube: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// El episodio que toca: el que está a medias; si no, el siguiente sin ver después del último
/// visto; si no, el primero sin ver. Los especiales (temporada 0) no cuentan. `None` si está todo visto.
pub fn next_episode(conn: &Connection, item_id: i64) -> Result<Option<NextEpisode>> {
    let pick = |sql: &str| -> Result<Option<NextEpisode>> {
        Ok(conn
            .query_row(sql, [item_id], |r| {
                Ok(NextEpisode { file_id: r.get(0)?, season: r.get(1)?, episode: r.get(2)?, title: r.get(3)? })
            })
            .optional()?)
    };
    let base = "SELECT f.id, f.season, f.episode, e.title FROM files f
                LEFT JOIN episodes e ON e.item_id = f.item_id AND e.season = f.season AND e.episode = f.episode
                WHERE f.item_id = ?1 AND f.episode IS NOT NULL";
    if let Some(n) = pick(&format!("{base} AND f.id = (SELECT file_id FROM playback WHERE item_id = ?1)"))? {
        return Ok(Some(n));
    }
    let unwatched = "AND f.season > 0 AND NOT EXISTS (SELECT 1 FROM episode_watches w WHERE w.item_id = f.item_id
                     AND w.season = f.season AND w.episode = f.episode)";
    let order = "ORDER BY f.season, f.episode, f.size DESC LIMIT 1";
    let after_last = format!(
        "{base} {unwatched} AND f.season * 10000 + f.episode >
            (SELECT MAX(season * 10000 + episode) FROM episode_watches WHERE item_id = ?1 AND season > 0) {order}"
    );
    if let Some(n) = pick(&after_last)? {
        return Ok(Some(n));
    }
    pick(&format!("{base} {unwatched} {order}"))
}

/// El episodio que sigue a ese archivo (visto o no), para encadenar episodios.
pub fn episode_after(conn: &Connection, file_id: i64) -> Result<Option<i64>> {
    let Some((item, season, _, last)) = file_episode(conn, file_id)? else { return Ok(None) };
    // Los especiales no encadenan con la temporada 1.
    Ok(conn
        .query_row(
            "SELECT id FROM files WHERE item_id = ?1 AND episode IS NOT NULL
               AND ((season = ?2 AND episode > ?3) OR (?2 > 0 AND season > ?2))
             ORDER BY season, episode, size DESC LIMIT 1",
            params![item, season, last],
            |r| r.get(0),
        )
        .optional()?)
}

/// Temporada y episodios (de-a) de un archivo; `None` si no es un episodio.
pub fn file_episode(conn: &Connection, file_id: i64) -> Result<Option<(i64, i64, i64, i64)>> {
    Ok(conn
        .query_row(
            "SELECT item_id, season, episode, COALESCE(episode_end, episode) FROM files
             WHERE id = ?1 AND item_id IS NOT NULL AND season IS NOT NULL AND episode IS NOT NULL",
            [file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?)
}

/// Marca o desmarca un episodio como visto.
pub fn set_episode_watched(conn: &Connection, item_id: i64, season: i64, episode: i64, value: bool, source: &str) -> Result<()> {
    if value {
        conn.execute(
            "INSERT OR IGNORE INTO episode_watches (item_id, season, episode, watched_at, source)
             VALUES (?1, ?2, ?3, datetime('now'), ?4)",
            params![item_id, season, episode, source],
        )?;
    } else {
        conn.execute(
            "DELETE FROM episode_watches WHERE item_id = ?1 AND season = ?2 AND episode = ?3",
            params![item_id, season, episode],
        )?;
    }
    Ok(())
}

/// Marca o desmarca una temporada entera (`Some`) o toda la serie (`None`): los episodios de TMDb ya
/// emitidos y los que tengas en disco. Al marcar, se olvida el episodio a medias.
pub fn set_series_watched(conn: &Connection, item_id: i64, season: Option<i64>, value: bool) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    if value {
        tx.execute(
            "INSERT OR IGNORE INTO episode_watches (item_id, season, episode, watched_at, source)
             SELECT ?1, season, episode, datetime('now'), 'manual' FROM (
                 SELECT season, episode FROM episodes
                  WHERE item_id = ?1 AND (air_date IS NULL OR air_date <= date('now'))
                 UNION SELECT season, episode FROM files WHERE item_id = ?1 AND season IS NOT NULL AND episode IS NOT NULL)
             WHERE (?2 IS NULL AND season > 0) OR season = ?2",
            params![item_id, season],
        )?;
        tx.execute("DELETE FROM playback WHERE item_id = ?1", [item_id])?;
    } else {
        tx.execute(
            "DELETE FROM episode_watches WHERE item_id = ?1 AND (?2 IS NULL OR season = ?2)",
            params![item_id, season],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: i64,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub path: String,
    pub size: i64,
    pub has_subs: bool,
    pub added_at: String,
    /// Subtítulos externos junto al vídeo (rutas). Se rellenan al pedir la ficha.
    pub subs: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: i64,
    pub tmdb_id: Option<i64>,
    pub name: String,
    pub role: String,
    pub character: Option<String>,
    pub profile_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDetail {
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub original_language: Option<String>,
    pub tmdb_votes: Option<i64>,
    pub trailer_key: Option<String>,
    pub files: Vec<FileInfo>,
    pub people: Vec<Person>,
    /// Solo en series.
    pub episodes: Vec<EpisodeRow>,
}

pub fn item_detail(conn: &Connection, id: i64) -> Result<ItemDetail> {
    let (overview, tagline, original_language, tmdb_votes, trailer_key) = conn.query_row(
        "SELECT overview, tagline, original_language, tmdb_votes, trailer_key FROM items WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let mut stmt =
        conn.prepare("SELECT id, path, size, has_subs, added_at, season, episode FROM files WHERE item_id = ?1
                      ORDER BY season IS NULL, season, episode, size DESC, path")?;
    let files = stmt
        .query_map([id], |r| {
            Ok(FileInfo {
                id: r.get(0)?,
                path: r.get(1)?,
                size: r.get(2)?,
                has_subs: r.get(3)?,
                added_at: r.get(4)?,
                season: r.get(5)?,
                episode: r.get(6)?,
                subs: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare(
        "SELECT p.id, p.tmdb_id, p.name, ip.role, ip.character, p.profile_url
         FROM item_people ip JOIN people p ON p.id = ip.person_id
         WHERE ip.item_id = ?1 ORDER BY ip.role DESC, ip.ord",
    )?;
    let people = stmt
        .query_map([id], |r| {
            Ok(Person {
                id: r.get(0)?,
                tmdb_id: r.get(1)?,
                name: r.get(2)?,
                role: r.get(3)?,
                character: r.get(4)?,
                profile_url: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let is_series: bool = conn.query_row("SELECT kind = 'series' FROM items WHERE id = ?1", [id], |r| r.get(0))?;
    let episodes = if is_series { episodes(conn, id)? } else { Vec::new() };
    Ok(ItemDetail { overview, tagline, original_language, tmdb_votes, trailer_key, files, people, episodes })
}

/// Una película de una persona, con su papel.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    pub item_id: i64,
    /// `director` | `cast`
    pub role: String,
    pub character: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonPage {
    pub id: i64,
    pub tmdb_id: Option<i64>,
    pub name: String,
    pub profile_url: Option<String>,
    /// Sus películas en K-Movies (las de disco, Pendientes y Vistas).
    pub credits: Vec<Credit>,
}

pub fn person(conn: &Connection, id: i64) -> Result<PersonPage> {
    let (tmdb_id, name, profile_url) =
        conn.query_row("SELECT tmdb_id, name, profile_url FROM people WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let mut stmt = conn.prepare(
        "SELECT item_id, role, character FROM item_people WHERE person_id = ?1 ORDER BY role = 'cast', item_id",
    )?;
    let credits = stmt
        .query_map([id], |r| Ok(Credit { item_id: r.get(0)?, role: r.get(1)?, character: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(PersonPage { id, tmdb_id, name, profile_url, credits })
}

pub fn largest_file(conn: &Connection, item_id: i64) -> Result<Option<(i64, String)>> {
    Ok(conn
        .query_row("SELECT id, path FROM files WHERE item_id = ?1 ORDER BY size DESC LIMIT 1", [item_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?)
}

// ---------------------------------------------------------------------------
// Historial y progreso

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub item_id: i64,
    pub watched_at: String,
    pub rating: Option<f64>,
    pub rewatch: bool,
    pub source: String,
}

/// Visionados, del más reciente al más antiguo. Con `item_id`, solo los de esa película.
pub fn history(conn: &Connection, item_id: Option<i64>) -> Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, item_id, watched_at, rating, rewatch, source FROM history
         WHERE ?1 IS NULL OR item_id = ?1 ORDER BY watched_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([item_id], |r| {
        Ok(HistoryEntry {
            id: r.get(0)?,
            item_id: r.get(1)?,
            watched_at: r.get(2)?,
            rating: r.get(3)?,
            rewatch: r.get(4)?,
            source: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Añade un visionado. Sin `date` (`AAAA-MM-DD`) es ahora mismo, y entonces la película deja de
/// estar "a medias": se borra la posición guardada. Devuelve el id del visionado.
pub fn add_watch(conn: &Connection, item_id: i64, date: Option<&str>, source: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO history (item_id, watched_at, source) VALUES (?1, COALESCE(?2, datetime('now')), ?3)",
        params![item_id, date, source],
    )?;
    let id = conn.last_insert_rowid();
    if date.is_none() {
        conn.execute("DELETE FROM playback WHERE item_id = ?1", [item_id])?;
    }
    fix_rewatch(conn, item_id)?;
    Ok(id)
}

/// Día del visionado en hora local: las fechas puestas a mano ya son solo el día; las del
/// reproductor van con hora en UTC. Para usar en SQL con la columna `watched_at`.
pub const LOCAL_DAY: &str = "CASE WHEN length(watched_at) > 10 THEN date(watched_at, 'localtime') ELSE watched_at END";

/// Nota de un visionado (0,5–5 en medias estrellas, como Letterboxd). `None` o 0 la quitan.
pub fn set_rating(conn: &Connection, history_id: i64, rating: Option<f64>) -> Result<()> {
    let rating = rating.map(|r| ((r * 2.0).round() / 2.0).min(5.0)).filter(|r| *r > 0.0);
    conn.execute("UPDATE history SET rating = ?2 WHERE id = ?1", params![history_id, rating])?;
    Ok(())
}

/// Todos los visionados de una película son "revisionado" menos el primero (por fecha).
pub fn fix_rewatch(conn: &Connection, item_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE history SET rewatch = EXISTS (
             SELECT 1 FROM history h WHERE h.item_id = history.item_id
               AND (h.watched_at < history.watched_at OR (h.watched_at = history.watched_at AND h.id < history.id)))
         WHERE item_id = ?1",
        [item_id],
    )?;
    Ok(())
}

/// Lo que se cambió en el reproductor integrado para un archivo: pistas, retardos y aspecto de los
/// subtítulos. Los `None` de aspecto siguen a Ajustes generales.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FilePrefs {
    pub aid: Option<String>,
    pub sid: Option<String>,
    pub audio_delay: f64,
    pub sub_delay: f64,
    pub sub_scale: Option<f64>,
    pub sub_margin: Option<f64>,
    pub sub_background: Option<bool>,
}

pub fn file_prefs(conn: &Connection, file_id: i64) -> Result<Option<FilePrefs>> {
    Ok(conn
        .query_row(
            "SELECT aid, sid, audio_delay, sub_delay, sub_scale, sub_margin, sub_background FROM file_prefs WHERE file_id = ?1",
            [file_id],
            |r| {
                Ok(FilePrefs {
                    aid: r.get(0)?,
                    sid: r.get(1)?,
                    audio_delay: r.get(2)?,
                    sub_delay: r.get(3)?,
                    sub_scale: r.get(4)?,
                    sub_margin: r.get(5)?,
                    sub_background: r.get(6)?,
                })
            },
        )
        .optional()?)
}

pub fn save_file_prefs(conn: &Connection, file_id: i64, p: &FilePrefs) -> Result<()> {
    conn.execute(
        "INSERT INTO file_prefs (file_id, aid, sid, audio_delay, sub_delay, sub_scale, sub_margin, sub_background)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(file_id) DO UPDATE SET aid = excluded.aid, sid = excluded.sid,
             audio_delay = excluded.audio_delay, sub_delay = excluded.sub_delay, sub_scale = excluded.sub_scale,
             sub_margin = excluded.sub_margin, sub_background = excluded.sub_background",
        params![file_id, p.aid, p.sid, p.audio_delay, p.sub_delay, p.sub_scale, p.sub_margin, p.sub_background],
    )?;
    Ok(())
}

pub fn save_position(conn: &Connection, item_id: i64, file_id: i64, position: f64, duration: f64) -> Result<()> {
    conn.execute(
        "INSERT INTO playback (item_id, file_id, position, duration, updated_at)
         VALUES (?1, ?2, ?3, ?4, datetime('now'))
         ON CONFLICT(item_id) DO UPDATE SET file_id = excluded.file_id, position = excluded.position,
             duration = excluded.duration, updated_at = excluded.updated_at",
        params![item_id, file_id, position, duration],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una biblioteca de la 5.8.0 (versión 12): se conserva todo, se arregla lo que toca y queda una copia de antes.
    #[test]
    fn upgrades_an_existing_library() {
        let dir = std::env::temp_dir().join(format!("mediahub-upgrade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("serieshub.db");
        {
            let conn = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..12] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 12).unwrap();
            conn.execute_batch(
                "INSERT INTO libraries (id, path) VALUES (1, 'D:'), (2, 'E:\\Pelis');
                 INSERT INTO items (id, title, frame) VALUES (1, 'A', ''), (2, 'B', 'frames/2.jpg');
                 INSERT INTO files (item_id, library_id, path, added_at) VALUES
                   (1, 1, 'D:Pelis\\A.mkv', '2026-01-01'), (2, 2, 'E:\\Pelis\\B.mkv', '2026-01-01');
                 INSERT INTO history (item_id, watched_at, rating) VALUES (1, '2026-02-03', 4.5);",
            )
            .unwrap();
        }
        let text = |conn: &Connection, sql: &str| -> String { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        let conn = open(&path).unwrap();
        assert_eq!(text(&conn, "SELECT group_concat(path, '|') FROM (SELECT path FROM libraries ORDER BY id)"), "D:\\|E:\\Pelis");
        assert_eq!(text(&conn, "SELECT group_concat(path, '|') FROM (SELECT path FROM files ORDER BY id)"), "D:\\Pelis\\A.mkv|E:\\Pelis\\B.mkv");
        assert_eq!(text(&conn, "SELECT group_concat(COALESCE(frame, 'NULL'), '|') FROM items"), "NULL|frames/2.jpg");
        assert_eq!(text(&conn, "SELECT watched_at || ' ' || rating FROM history"), "2026-02-03 4.5");
        drop(conn);
        let before = Connection::open(dir.join("serieshub-v12.db")).unwrap();
        assert_eq!(text(&before, "SELECT path FROM files WHERE id = 1"), "D:Pelis\\A.mkv");
        // La segunda vez ya no hay nada que hacer.
        assert_eq!(open(&path).unwrap().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), VERSION);
        drop(before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn conn_with_item() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn.execute("INSERT INTO items (id, title) VALUES (1, 'Buddy')", []).unwrap();
        conn.execute("INSERT INTO files (id, item_id, path, added_at) VALUES (7, 1, 'C:/Buddy.mp4', '2026-01-01')", [])
            .unwrap();
        conn
    }

    /// Rendimiento con una biblioteca grande: `cargo test --release big_library -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn big_library() {
        const N: i64 = 5000;
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        for p in 0..20_000 {
            tx.execute("INSERT INTO people (id, tmdb_id, name) VALUES (?1, ?1, ?2)", params![p, format!("Persona {p}")]).unwrap();
        }
        for i in 0..N {
            tx.execute(
                "INSERT INTO items (id, tmdb_id, title, original_title, year, genres, countries, languages, imdb_rating, matched)
                 VALUES (?1, ?1, ?2, ?2, 2000, '[\"Drama\",\"Comedia\"]', '[\"US\"]', '[\"en\"]', 7.1, 1)",
                params![i, format!("Película número {i}")],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO files (item_id, path, size, added_at) VALUES (?1, ?2, 1000000, '2024-01-01')",
                params![i, format!("V:/Peliculas/{i}.mkv")],
            )
            .unwrap();
            for (ord, p) in (0..16).map(|k| (k, (i * 7 + k * 131) % 20_000)).collect::<Vec<_>>() {
                let role = if ord == 0 { "director" } else { "cast" };
                tx.execute(
                    "INSERT OR IGNORE INTO item_people (item_id, person_id, role, ord) VALUES (?1, ?2, ?3, ?4)",
                    params![i, p, role, ord],
                )
                .unwrap();
            }
            if i % 3 == 0 {
                tx.execute("INSERT INTO history (item_id, watched_at, rating) VALUES (?1, '2024-05-05', 4)", [i]).unwrap();
            }
        }
        tx.commit().unwrap();
        let start = std::time::Instant::now();
        let items = list_items(&conn, Path::new("C:/cache")).unwrap();
        let query = start.elapsed();
        let start = std::time::Instant::now();
        let json = serde_json::to_string(&items).unwrap();
        println!(
            "{} películas: consulta {query:?}, JSON {:?} ({} KB)",
            items.len(),
            start.elapsed(),
            json.len() / 1024
        );
    }

    #[test]
    fn series_next_episode_and_watches() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn.execute("INSERT INTO items (id, kind, title) VALUES (1, 'series', 'Plebs')", []).unwrap();
        for (id, s, e) in [(10, 1, 1), (11, 1, 2), (12, 2, 1), (13, 0, 1)] {
            conn.execute(
                "INSERT INTO files (id, item_id, path, season, episode, added_at) VALUES (?1, 1, ?2, ?3, ?4, '2026-01-01')",
                params![id, format!("G:/P/{id}.mkv"), s, e],
            )
            .unwrap();
        }
        conn.execute("INSERT INTO episodes (item_id, season, episode, title, air_date) VALUES (1, 2, 2, 'Futuro', '2999-01-01')", [])
            .unwrap();
        let next = |c: &Connection| next_episode(c, 1).unwrap().map(|n| n.file_id);
        assert_eq!(next(&conn), Some(10));
        set_episode_watched(&conn, 1, 1, 1, true, "manual").unwrap();
        assert_eq!(next(&conn), Some(11));
        // A medias manda.
        save_position(&conn, 1, 12, 300.0, 1500.0).unwrap();
        assert_eq!(next(&conn), Some(12));
        conn.execute("DELETE FROM playback", []).unwrap();
        assert_eq!(episode_after(&conn, 11).unwrap(), Some(12));
        assert_eq!(episode_after(&conn, 13).unwrap(), None);
        // Marcar la serie entera: no los especiales ni lo que aún no se ha emitido.
        set_series_watched(&conn, 1, None, true).unwrap();
        assert_eq!(next(&conn), None);
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM episode_watches", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 3);
        assert_eq!(episodes(&conn, 1).unwrap().len(), 5);
        set_series_watched(&conn, 1, Some(1), false).unwrap();
        assert_eq!(next(&conn), Some(10));
    }

    /// Con una copia de la base de datos real de Media Hub: `cargo test real_db -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_db_queries() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let src = std::path::PathBuf::from(local).join("serieshub").join("serieshub.db");
        if !src.exists() {
            return;
        }
        let conn = Connection::open_in_memory().unwrap();
        conn.execute("ATTACH DATABASE ?1 AS src", [format!("file:{}?mode=ro", src.to_string_lossy().replace('\\', "/"))]).unwrap();
        conn.execute("VACUUM src INTO 'file:copy?mode=memory&cache=shared'", []).ok();
        drop(conn);
        // Copia en un archivo temporal (así la real no se toca).
        let tmp = std::env::temp_dir().join(format!("serieshub-copy-{}.db", std::process::id()));
        let c = Connection::open(&src).unwrap();
        c.execute("VACUUM INTO ?1", [tmp.to_string_lossy()]).unwrap();
        drop(c);
        let conn = Connection::open(&tmp).unwrap();
        migrate(&conn).unwrap();
        let items = list_items(&conn, Path::new("C:/cache")).unwrap();
        let (movies, series): (Vec<_>, Vec<_>) = items.iter().partition(|i| i.kind == "movie");
        println!("{} películas, {} series", movies.len(), series.len());
        let st = crate::extras::stats(&conn).unwrap();
        println!(
            "stats: {} episodios ({} min), {} películas ({} min), {} terminadas, racha {}/{}, top {:?}",
            st.episodes, st.series_minutes, st.movies, st.movie_minutes, st.series_completed,
            st.streak_current, st.streak_best, st.top_series.iter().map(|t| (&t.title, t.episodes)).collect::<Vec<_>>()
        );
        for e in crate::extras::calendar(&conn).unwrap().iter().take(8) {
            println!("cal: {} {} S{:02}E{:02} disk={} seen={}", e.air_date, e.show, e.season, e.episode, e.on_disk, e.watched);
        }
        for i in &series {
            let d = item_detail(&conn, i.id).unwrap();
            let next = i.next_episode.as_ref().map(|n| format!("S{:02}E{:02}", n.season, n.episode));
            println!(
                "  {:<35} tmdb={:<7} matched={} archivos={:<3} eps_disco={:<3} vistos={:<3} tmdb_eps={:<3} extras={:<3} siguiente={:?}",
                i.title,
                i.tmdb_id.map(|t| t.to_string()).unwrap_or("-".into()),
                i.matched,
                i.file_count,
                i.episode_count,
                i.watched_episodes,
                d.episodes.len(),
                d.files.iter().filter(|f| f.episode.is_none()).count(),
                next
            );
        }
        for i in &movies {
            item_detail(&conn, i.id).unwrap();
        }
        drop(conn);
        let _ = std::fs::remove_file(tmp);
    }

    fn rewatch_flags(conn: &Connection) -> Vec<(String, bool)> {
        history(conn, Some(1)).unwrap().into_iter().map(|e| (e.watched_at, e.rewatch)).collect()
    }

    #[test]
    fn watching_now_clears_the_saved_position() {
        let conn = conn_with_item();
        save_position(&conn, 1, 7, 1800.0, 6000.0).unwrap();
        save_position(&conn, 1, 7, 2400.0, 6000.0).unwrap();
        let pos: f64 = conn.query_row("SELECT position FROM playback WHERE item_id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(pos, 2400.0);

        add_watch(&conn, 1, None, "player").unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM playback", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        assert_eq!(history(&conn, Some(1)).unwrap()[0].source, "player");
    }

    #[test]
    fn file_prefs_round_trip_and_go_with_the_file() {
        let conn = conn_with_item();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        assert_eq!(file_prefs(&conn, 7).unwrap(), None);
        let mut p = FilePrefs {
            aid: Some("2".into()),
            sid: Some("no".into()),
            audio_delay: 0.15,
            sub_delay: -0.3,
            sub_scale: Some(1.25),
            sub_margin: None,
            sub_background: Some(false),
        };
        save_file_prefs(&conn, 7, &p).unwrap();
        assert_eq!(file_prefs(&conn, 7).unwrap(), Some(p.clone()));
        p.sid = Some("3".into());
        save_file_prefs(&conn, 7, &p).unwrap();
        assert_eq!(file_prefs(&conn, 7).unwrap().unwrap().sid.as_deref(), Some("3"));
        conn.execute("DELETE FROM files WHERE id = 7", []).unwrap();
        assert_eq!(file_prefs(&conn, 7).unwrap(), None);
    }

    #[test]
    fn a_past_date_keeps_the_position() {
        let conn = conn_with_item();
        save_position(&conn, 1, 7, 1800.0, 6000.0).unwrap();
        add_watch(&conn, 1, Some("2019-05-01"), "manual").unwrap();
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM playback", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn only_the_earliest_viewing_is_not_a_rewatch() {
        let conn = conn_with_item();
        add_watch(&conn, 1, Some("2024-03-10"), "manual").unwrap();
        add_watch(&conn, 1, Some("2021-07-02"), "manual").unwrap();
        // La de 2021 se añadió después pero es la primera: la de 2024 pasa a ser revisionado.
        assert_eq!(
            rewatch_flags(&conn),
            vec![("2024-03-10".into(), true), ("2021-07-02".into(), false)]
        );

        let first: i64 =
            conn.query_row("SELECT id FROM history WHERE watched_at = '2021-07-02'", [], |r| r.get(0)).unwrap();
        conn.execute("DELETE FROM history WHERE id = ?1", [first]).unwrap();
        fix_rewatch(&conn, 1).unwrap();
        assert_eq!(rewatch_flags(&conn), vec![("2024-03-10".into(), false)]);
    }
}
