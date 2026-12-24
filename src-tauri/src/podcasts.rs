//! Podcasts que acompañan a una serie o película: una lista de YouTube que se sigue como un podcast.
//! Se lee el feed RSS público de la lista (título, autor, descripciones y fechas; hasta 15 vídeos) y la
//! página de la lista (orden completo y duraciones, hasta 100). No se descarga nada: los episodios se ven
//! en el reproductor de YouTube de la app.

use crate::youtube::unescape;
use anyhow::{Result, bail};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub published: Option<String>,
    pub duration: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Feed {
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub videos: Vec<Video>,
    /// La lista entera (se pueden borrar los episodios que ya no están).
    pub complete: bool,
}

static RSS_ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<entry>(.*?)</entry>").unwrap());
static RSS_VIDEO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<yt:videoId>([A-Za-z0-9_-]{11})</yt:videoId>").unwrap());
static RSS_TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<title>(.*?)</title>").unwrap());
static RSS_AUTHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<author>\s*<name>(.*?)</name>").unwrap());
static RSS_PUBLISHED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<published>(.*?)</published>").unwrap());
static RSS_DESC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<media:description>(.*?)</media:description>").unwrap());
static OG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<meta property="og:(title|description|image)" content="([^"]*)""#).unwrap());
static PAGE_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(?:lockupViewModel|playlistVideoRenderer)""#).unwrap());
static PAGE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""contentId":"([A-Za-z0-9_-]{11})"|^:\{"videoId":"([A-Za-z0-9_-]{11})""#).unwrap());
static PAGE_TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""title":\{"content":"((?:[^"\\]|\\.)*)"|"title":\{"runs":\[\{"text":"((?:[^"\\]|\\.)*)""#).unwrap()
});
static PAGE_LENGTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""lengthSeconds":"(\d+)"|"text":"(\d{1,2}:\d{2}(?::\d{2})?)""#).unwrap());

fn json_str(raw: &str) -> String {
    serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or_else(|_| raw.to_string())
}

fn clock_secs(s: &str) -> Option<i64> {
    s.split(':').try_fold(0i64, |acc, p| p.parse::<i64>().ok().map(|n| acc * 60 + n))
}

fn non_empty(s: String) -> Option<String> {
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Feed RSS: (título, autor, vídeos).
fn parse_rss(xml: &str) -> (Option<String>, Option<String>, Vec<Video>) {
    let head = xml.split("<entry>").next().unwrap_or("");
    let title = RSS_TITLE.captures(head).and_then(|c| non_empty(unescape(&c[1])));
    let author = RSS_AUTHOR.captures(head).and_then(|c| non_empty(unescape(&c[1])));
    let videos = RSS_ENTRY
        .captures_iter(xml)
        .filter_map(|e| {
            let e = &e[1];
            Some(Video {
                id: RSS_VIDEO.captures(e)?[1].to_string(),
                title: unescape(&RSS_TITLE.captures(e)?[1]),
                description: RSS_DESC.captures(e).and_then(|c| non_empty(unescape(&c[1]))),
                published: RSS_PUBLISHED.captures(e).map(|c| c[1].to_string()),
                duration: None,
            })
        })
        .collect();
    (title, author, videos)
}

struct Page {
    title: Option<String>,
    description: Option<String>,
    cover: Option<String>,
    videos: Vec<Video>,
}

/// El trozo de la página que va de `start` hasta el siguiente vídeo o lista, de 20 000 bytes como mucho y sin
/// cortar una letra por la mitad.
fn chunk(text: &str, start: usize, next: Option<usize>) -> &str {
    let mut end = next.unwrap_or(text.len()).min(start + 20_000);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[start..end]
}

/// Página de la lista: metadatos `og:` y cada vídeo con su duración.
fn parse_page(html: &str) -> Page {
    let mut page = Page { title: None, description: None, cover: None, videos: Vec::new() };
    for c in OG.captures_iter(html) {
        let value = non_empty(unescape(&c[2]));
        match &c[1] {
            "title" => page.title = page.title.take().or(value),
            "description" => page.description = page.description.take().or(value),
            // Hay varias, de menor a mayor: la última es la más grande.
            _ => page.cover = value.or(page.cover.take()),
        }
    }
    let mut seen = HashSet::new();
    let starts: Vec<usize> = PAGE_ITEM.find_iter(html).map(|m| m.end()).collect();
    for (i, &start) in starts.iter().enumerate() {
        let chunk = chunk(html, start, starts.get(i + 1).copied());
        let Some(id) = PAGE_ID.captures(chunk).and_then(|c| c.get(1).or(c.get(2))).map(|m| m.as_str().to_string()) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let title = PAGE_TITLE
            .captures(chunk)
            .and_then(|c| c.get(1).or(c.get(2)))
            .map(|m| json_str(m.as_str()))
            .unwrap_or_default();
        let duration = PAGE_LENGTH.captures(chunk).and_then(|c| match (c.get(1), c.get(2)) {
            (Some(s), _) => s.as_str().parse().ok(),
            (_, Some(t)) => clock_secs(t.as_str()),
            _ => None,
        });
        page.videos.push(Video { id, title, duration, ..Default::default() });
    }
    page
}

/// Junta el RSS y la página: el orden y las duraciones de la página; descripciones y fechas del RSS.
fn merge(rss: Option<(Option<String>, Option<String>, Vec<Video>)>, page: Option<Page>) -> Result<Feed> {
    let (rss_title, author, rss_videos) = rss.unwrap_or_default();
    let page = page.unwrap_or(Page { title: None, description: None, cover: None, videos: Vec::new() });
    let (mut videos, complete) = if page.videos.is_empty() {
        let complete = !rss_videos.is_empty() && rss_videos.len() < 15;
        (rss_videos.clone(), complete)
    } else {
        let complete = page.videos.len() < 100;
        let mut v = page.videos;
        for r in &rss_videos {
            match v.iter_mut().find(|x| x.id == r.id) {
                Some(x) => {
                    x.description = r.description.clone();
                    x.published = r.published.clone();
                    if x.title.is_empty() {
                        x.title = r.title.clone();
                    }
                }
                None => v.push(r.clone()),
            }
        }
        (v, complete)
    };
    videos.retain(|v| !v.title.is_empty() && v.title != "[Private video]" && v.title != "[Deleted video]");
    let Some(title) = rss_title.or(page.title) else { bail!("playlist_not_found") };
    if videos.is_empty() {
        bail!("empty_playlist");
    }
    let cover = page.cover.or_else(|| Some(format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", videos[0].id)));
    Ok(Feed { title, author, description: page.description, cover, videos, complete })
}

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

pub async fn fetch(http: &reqwest::Client, list: &str) -> Result<Feed> {
    let rss = async {
        let resp = http.get(format!("https://www.youtube.com/feeds/videos.xml?playlist_id={list}")).send().await?;
        anyhow::Ok(resp.error_for_status()?.text().await?)
    };
    let page = async {
        let resp = http
            .get(format!("https://www.youtube.com/playlist?list={list}"))
            .header("User-Agent", BROWSER_UA)
            .header("Accept-Language", "en-US,en;q=0.9")
            // Sin esto, en Europa responde con la página de consentimiento de cookies.
            .header("Cookie", "SOCS=CAI")
            .send()
            .await?;
        anyhow::Ok(resp.error_for_status()?.text().await?)
    };
    let (rss, page) = futures::join!(rss, page);
    merge(rss.ok().map(|x| parse_rss(&x)), page.ok().map(|x| parse_page(&x)))
}

// ---------------------------------------------------------------------------
// Base de datos
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub video_id: String,
    pub position: i64,
    pub title: String,
    pub description: Option<String>,
    pub published: Option<String>,
    pub duration: Option<i64>,
    pub progress: i64,
    pub watched_at: Option<String>,
    pub is_new: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Podcast {
    pub id: i64,
    pub list_id: String,
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub cover: Option<String>,
    pub item_id: Option<i64>,
    /// El canal del que viene (si se abrió desde un canal).
    pub channel_id: Option<i64>,
    pub refreshed_at: Option<String>,
    pub episodes: Vec<Episode>,
}

pub fn list(conn: &Connection) -> Result<Vec<Podcast>> {
    let mut stmt = conn.prepare(
        "SELECT id, list_id, title, author, description, cover, item_id, refreshed_at, channel_id FROM podcasts ORDER BY title COLLATE NOCASE",
    )?;
    let mut out: Vec<Podcast> = stmt
        .query_map([], |r| {
            Ok(Podcast {
                id: r.get(0)?,
                list_id: r.get(1)?,
                title: r.get(2)?,
                author: r.get(3)?,
                description: r.get(4)?,
                cover: r.get(5)?,
                item_id: r.get(6)?,
                refreshed_at: r.get(7)?,
                channel_id: r.get(8)?,
                episodes: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut eps = conn.prepare(
        "SELECT video_id, position, title, description, published, duration, progress, watched_at, is_new
         FROM podcast_episodes WHERE podcast_id = ?1 ORDER BY position",
    )?;
    for p in &mut out {
        p.episodes = eps
            .query_map([p.id], |r| {
                Ok(Episode {
                    video_id: r.get(0)?,
                    position: r.get(1)?,
                    title: r.get(2)?,
                    description: r.get(3)?,
                    published: r.get(4)?,
                    duration: r.get(5)?,
                    progress: r.get(6)?,
                    watched_at: r.get(7)?,
                    is_new: r.get(8)?,
                })
            })?
            .collect::<Result<_, _>>()?;
    }
    Ok(out)
}

/// Guarda (o actualiza) un podcast con lo leído de YouTube. Devuelve su id y cuántos episodios son nuevos
/// (en la primera lectura no se marca ninguno como nuevo).
pub fn save(conn: &Connection, list_id: &str, feed: &Feed, channel: Option<i64>) -> Result<(i64, usize)> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO podcasts (list_id, title, author, description, cover, refreshed_at, channel_id)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'), ?6)
         ON CONFLICT(list_id) DO UPDATE SET title = excluded.title, author = COALESCE(excluded.author, author),
           channel_id = COALESCE(channel_id, excluded.channel_id),
           description = COALESCE(excluded.description, description), cover = COALESCE(excluded.cover, cover),
           refreshed_at = excluded.refreshed_at",
        params![list_id, feed.title, feed.author, feed.description, feed.cover, channel],
    )?;
    let id: i64 = tx.query_row("SELECT id FROM podcasts WHERE list_id = ?1", [list_id], |r| r.get(0))?;
    let existing: HashSet<String> = {
        let mut stmt = tx.prepare("SELECT video_id FROM podcast_episodes WHERE podcast_id = ?1")?;
        stmt.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    let first = existing.is_empty();
    let mut new = 0;
    for (i, v) in feed.videos.iter().enumerate() {
        if existing.contains(&v.id) {
            tx.execute(
                "UPDATE podcast_episodes SET position = ?3, title = ?4, description = COALESCE(?5, description),
                   published = COALESCE(?6, published), duration = COALESCE(?7, duration)
                 WHERE podcast_id = ?1 AND video_id = ?2",
                params![id, v.id, i as i64, v.title, v.description, v.published, v.duration],
            )?;
        } else {
            tx.execute(
                "INSERT INTO podcast_episodes (podcast_id, video_id, position, title, description, published, duration, is_new)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, v.id, i as i64, v.title, v.description, v.published, v.duration, !first],
            )?;
            if !first {
                new += 1;
            }
        }
    }
    if feed.complete {
        let keep: HashSet<&str> = feed.videos.iter().map(|v| v.id.as_str()).collect();
        for gone in existing.iter().filter(|v| !keep.contains(v.as_str())) {
            // Los vistos o empezados se quedan (al final): si YouTube ha contestado a medias, no se pierde por dónde ibas.
            tx.execute(
                "DELETE FROM podcast_episodes WHERE podcast_id = ?1 AND video_id = ?2 AND progress = 0 AND watched_at IS NULL",
                params![id, gone],
            )?;
            tx.execute(
                "UPDATE podcast_episodes SET position = ?3 WHERE podcast_id = ?1 AND video_id = ?2",
                params![id, gone, feed.videos.len() as i64],
            )?;
        }
    }
    tx.commit()?;
    Ok((id, new))
}

fn normalize(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    format!(" {} ", s.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// La serie o película a la que acompaña el podcast, por su título ("Alien: Earth – The Official Podcast"
/// → Alien: Earth). Si hay varias, la de título más largo; las series antes que las películas.
pub fn guess_item(conn: &Connection, podcast_title: &str) -> Result<Option<i64>> {
    let haystack = normalize(podcast_title);
    let mut stmt = conn.prepare("SELECT id, kind, title, original_title FROM items")?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?))
    })?;
    let mut best: Option<(usize, bool, i64)> = None;
    for row in rows {
        let (id, kind, title, original) = row?;
        for t in std::iter::once(title).chain(original) {
            let n = normalize(&t);
            if n.trim().len() >= 4 && haystack.contains(&n) {
                let key = (n.len(), kind == "series", id);
                if best.is_none_or(|b| (key.0, key.1) > (b.0, b.1)) {
                    best = Some(key);
                }
            }
        }
    }
    Ok(best.map(|b| b.2))
}

/// Podcasts a actualizar: todos con `force`, si no los que llevan más de 6 horas sin leerse.
pub fn stale(conn: &Connection, force: bool) -> Result<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, list_id FROM podcasts
         WHERE ?1 OR refreshed_at IS NULL OR refreshed_at < datetime('now', '-6 hours')",
    )?;
    let rows = stmt.query_map([force], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Apunta por dónde va un episodio; pasado el 95 %, queda visto (y la próxima vez empieza de cero).
pub fn set_progress(conn: &Connection, id: i64, video: &str, seconds: i64, duration: Option<i64>) -> Result<()> {
    let total: Option<i64> = conn
        .query_row(
            "SELECT COALESCE(?3, duration) FROM podcast_episodes WHERE podcast_id = ?1 AND video_id = ?2",
            params![id, video, duration],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let finished = total.is_some_and(|t| t > 0 && seconds as f64 >= t as f64 * 0.95);
    conn.execute(
        "UPDATE podcast_episodes SET progress = ?3, is_new = 0, duration = COALESCE(?4, duration),
           watched_at = CASE WHEN ?5 THEN COALESCE(watched_at, datetime('now')) ELSE watched_at END
         WHERE podcast_id = ?1 AND video_id = ?2",
        params![id, video, if finished { 0 } else { seconds.max(0) }, duration, finished],
    )?;
    Ok(())
}

pub fn set_watched(conn: &Connection, id: i64, video: Option<&str>, value: bool) -> Result<()> {
    conn.execute(
        "UPDATE podcast_episodes SET progress = 0, is_new = 0,
           watched_at = CASE WHEN ?3 THEN COALESCE(watched_at, datetime('now')) ELSE NULL END
         WHERE podcast_id = ?1 AND (?2 IS NULL OR video_id = ?2)",
        params![id, video, value],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Canales: todas las listas de un canal, para elegir cuál ver
// ---------------------------------------------------------------------------

static CHANNEL_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:youtube\.com/)?(@[\w.\-]+|channel/UC[\w-]{10,}|c/[\w.\-]+|user/[\w.\-]+)").unwrap()
});
static VIDEO_COUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""text":"([\d,.]+) (?:videos?|episodes?|lessons?)""#).unwrap());
static LIST_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""contentId":"([A-Za-z0-9_-]{10,})""#).unwrap());
static THUMB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https://i\.ytimg\.com/vi/([A-Za-z0-9_-]{11})/").unwrap());
static CONTINUATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)"continuationItemRenderer":\{.*?"token":"([^"]+)""#).unwrap()
});

/// `@usuario`, `channel/UC…`… de un enlace de canal (con o sin `/playlists` al final).
pub fn channel_path(url: &str) -> Option<String> {
    let url = url.trim();
    if url.contains("list=") {
        return None;
    }
    CHANNEL_PATH.captures(url).map(|c| c[1].to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChannelList {
    pub list_id: String,
    pub title: String,
    pub thumb: Option<String>,
    pub videos: Option<i64>,
}

#[derive(Debug, Default)]
pub struct ChannelFeed {
    pub title: String,
    pub avatar: Option<String>,
    pub description: Option<String>,
    pub lists: Vec<ChannelList>,
}

fn parse_channel_lists(text: &str, out: &mut Vec<ChannelList>) {
    let starts: Vec<usize> = text.match_indices("\"lockupViewModel\"").map(|(i, m)| i + m.len()).collect();
    for (i, &start) in starts.iter().enumerate() {
        let chunk = chunk(text, start, starts.get(i + 1).copied());
        if !chunk.contains("LOCKUP_CONTENT_TYPE_PLAYLIST") {
            continue;
        }
        let Some(id) = LIST_ID.captures(chunk).map(|c| c[1].to_string()) else {
            continue;
        };
        if out.iter().any(|l| l.list_id == id) {
            continue;
        }
        let title = PAGE_TITLE.captures(chunk).and_then(|c| c.get(1).or(c.get(2))).map(|m| json_str(m.as_str()));
        let Some(title) = title.filter(|t| !t.is_empty()) else { continue };
        let videos = VIDEO_COUNT.captures(chunk).and_then(|c| c[1].replace([',', '.'], "").parse().ok());
        if videos == Some(0) {
            continue;
        }
        let thumb = THUMB.captures(chunk).map(|c| format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", &c[1]));
        out.push(ChannelList { list_id: id, title, thumb, videos });
    }
}

fn parse_channel(html: &str) -> ChannelFeed {
    let page = parse_page_meta(html);
    let mut lists = Vec::new();
    parse_channel_lists(html, &mut lists);
    ChannelFeed { title: page.0.unwrap_or_default(), avatar: page.2, description: page.1, lists }
}

/// Metadatos `og:` (título, descripción, imagen más grande).
fn parse_page_meta(html: &str) -> (Option<String>, Option<String>, Option<String>) {
    let p = parse_page(html);
    (p.title, p.description, p.cover)
}

pub async fn fetch_channel(http: &reqwest::Client, path: &str) -> Result<ChannelFeed> {
    let resp = http
        .get(format!("https://www.youtube.com/{path}/playlists"))
        .header("User-Agent", BROWSER_UA)
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Cookie", "SOCS=CAI")
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        bail!("channel_not_found");
    }
    let html = resp.error_for_status()?.text().await?;
    let mut feed = parse_channel(&html);
    if feed.title.is_empty() {
        bail!("channel_not_found");
    }
    // Canales con muchas listas: el resto llega por páginas.
    let mut token = CONTINUATION.captures(&html).map(|c| c[1].to_string());
    for _ in 0..10 {
        let Some(t) = token.take() else { break };
        let body = serde_json::json!({
            "context": { "client": { "clientName": "WEB", "clientVersion": "2.20241201.00.00", "hl": "en" } },
            "continuation": t,
        });
        let Ok(resp) = http.post("https://www.youtube.com/youtubei/v1/browse?prettyPrint=false").json(&body).send().await else {
            break;
        };
        let Ok(text) = resp.text().await else { break };
        let before = feed.lists.len();
        parse_channel_lists(&text, &mut feed.lists);
        if feed.lists.len() == before {
            break;
        }
        token = CONTINUATION.captures(&text).map(|c| c[1].to_string());
    }
    if feed.lists.is_empty() {
        bail!("channel_no_playlists");
    }
    Ok(feed)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelListInfo {
    pub list_id: String,
    pub title: String,
    pub thumb: Option<String>,
    pub videos: Option<i64>,
    /// El podcast, si ya se ha abierto.
    pub podcast_id: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub avatar: Option<String>,
    pub description: Option<String>,
    pub lists: Vec<ChannelListInfo>,
}

pub fn save_channel(conn: &Connection, path: &str, feed: &ChannelFeed) -> Result<i64> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO podcast_channels (path, title, avatar, description, refreshed_at) VALUES (?1, ?2, ?3, ?4, datetime('now'))
         ON CONFLICT(path) DO UPDATE SET title = excluded.title, avatar = COALESCE(excluded.avatar, avatar),
           description = COALESCE(excluded.description, description), refreshed_at = excluded.refreshed_at",
        params![path, feed.title, feed.avatar, feed.description],
    )?;
    let id: i64 = tx.query_row("SELECT id FROM podcast_channels WHERE path = ?1", [path], |r| r.get(0))?;
    tx.execute("DELETE FROM podcast_channel_lists WHERE channel_id = ?1", [id])?;
    for (i, l) in feed.lists.iter().enumerate() {
        tx.execute(
            "INSERT OR IGNORE INTO podcast_channel_lists (channel_id, list_id, position, title, thumb, videos) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, l.list_id, i as i64, l.title, l.thumb, l.videos],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

pub fn channels(conn: &Connection) -> Result<Vec<Channel>> {
    let mut stmt = conn.prepare("SELECT id, path, title, avatar, description FROM podcast_channels ORDER BY title COLLATE NOCASE")?;
    let mut out: Vec<Channel> = stmt
        .query_map([], |r| {
            Ok(Channel { id: r.get(0)?, path: r.get(1)?, title: r.get(2)?, avatar: r.get(3)?, description: r.get(4)?, lists: Vec::new() })
        })?
        .collect::<Result<_, _>>()?;
    let mut lists = conn.prepare(
        "SELECT l.list_id, l.title, l.thumb, l.videos, p.id FROM podcast_channel_lists l
         LEFT JOIN podcasts p ON p.list_id = l.list_id WHERE l.channel_id = ?1 ORDER BY l.position",
    )?;
    for c in &mut out {
        c.lists = lists
            .query_map([c.id], |r| {
                Ok(ChannelListInfo { list_id: r.get(0)?, title: r.get(1)?, thumb: r.get(2)?, videos: r.get(3)?, podcast_id: r.get(4)? })
            })?
            .collect::<Result<_, _>>()?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<feed><title>Alien: Earth – The Official Podcast</title><author><name>FX Networks</name></author>
        <entry><yt:videoId>FFLJU4QJyVU</yt:videoId><title>Episode 1 - Neverland | Alien: Earth</title>
        <published>2025-08-13T00:16:13+00:00</published><media:group><media:description>Host Adam &amp; co</media:description></media:group></entry>
        <entry><yt:videoId>vJwgJOIAp-s</yt:videoId><title>Episode 2 - Mr. October</title><published>2025-08-20T00:00:00+00:00</published></entry></feed>"#;

    const PAGE: &str = r#"<meta property="og:title" content="Alien: Earth – The Official Podcast"><meta property="og:description" content="The companion podcast">
        <meta property="og:image" content="https://i.ytimg.com/small.jpg?a=1&amp;b=2"><meta property="og:image" content="https://i.ytimg.com/big.jpg">
        {"lockupViewModel":{"contentImage":{"text":"36:52"},"contentId":"FFLJU4QJyVU","metadata":{"title":{"content":"Episode 1 - Neverland \u0026 more"}}}},
        {"lockupViewModel":{"contentId":"vJwgJOIAp-s","x":{"text":"1:02:09"},"metadata":{"title":{"content":"Episode 2 - Mr. October"}}}},
        {"playlistVideoRenderer":{"videoId":"8_30ts1N6GQ","title":{"runs":[{"text":"Episode 3"}]},"lengthSeconds":"2055"}}"#;

    #[test]
    fn merges_feed_and_page() {
        let feed = merge(Some(parse_rss(RSS)), Some(parse_page(PAGE))).unwrap();
        assert_eq!(feed.title, "Alien: Earth – The Official Podcast");
        assert_eq!(feed.author.as_deref(), Some("FX Networks"));
        assert_eq!(feed.description.as_deref(), Some("The companion podcast"));
        assert_eq!(feed.cover.as_deref(), Some("https://i.ytimg.com/big.jpg"));
        assert!(feed.complete);
        let got: Vec<(&str, &str, Option<i64>)> =
            feed.videos.iter().map(|v| (v.id.as_str(), v.title.as_str(), v.duration)).collect();
        assert_eq!(
            got,
            vec![
                ("FFLJU4QJyVU", "Episode 1 - Neverland & more", Some(2212)),
                ("vJwgJOIAp-s", "Episode 2 - Mr. October", Some(3729)),
                ("8_30ts1N6GQ", "Episode 3", Some(2055)),
            ]
        );
        assert_eq!(feed.videos[0].description.as_deref(), Some("Host Adam & co"));
        assert_eq!(feed.videos[1].published.as_deref(), Some("2025-08-20T00:00:00+00:00"));
    }

    #[test]
    fn rss_only_when_page_fails() {
        let feed = merge(Some(parse_rss(RSS)), None).unwrap();
        assert_eq!(feed.videos.len(), 2);
        assert_eq!(feed.cover.as_deref(), Some("https://i.ytimg.com/vi/FFLJU4QJyVU/hqdefault.jpg"));
        assert!(merge(None, None).is_err());
    }

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        crate::db::migrate_for_tests(&conn);
        conn
    }

    #[test]
    fn save_marks_new_and_tracks_progress() {
        let conn = conn();
        let mut feed = merge(Some(parse_rss(RSS)), None).unwrap();
        let (id, new) = save(&conn, "PL1", &feed, None).unwrap();
        assert_eq!(new, 0);
        feed.videos.push(Video { id: "AVB-NDYjYgs".into(), title: "Episode 4".into(), duration: Some(1000), ..Default::default() });
        let (same, new) = save(&conn, "PL1", &feed, None).unwrap();
        assert_eq!((same, new), (id, 1));
        let p = &list(&conn).unwrap()[0];
        assert_eq!(p.episodes.len(), 3);
        assert!(p.episodes[2].is_new && !p.episodes[0].is_new);

        set_progress(&conn, id, "AVB-NDYjYgs", 300, None).unwrap();
        let e = &list(&conn).unwrap()[0].episodes[2];
        assert_eq!((e.progress, e.is_new, e.watched_at.is_some()), (300, false, false));
        set_progress(&conn, id, "AVB-NDYjYgs", 980, None).unwrap();
        let e = &list(&conn).unwrap()[0].episodes[2];
        assert_eq!((e.progress, e.watched_at.is_some()), (0, true));

        // Si la lista está completa, lo que ya no está se borra.
        feed.videos.remove(0);
        feed.complete = true;
        save(&conn, "PL1", &feed, None).unwrap();
        assert_eq!(list(&conn).unwrap()[0].episodes.len(), 2);
        // Menos lo que ya se ha visto.
        feed.videos.retain(|v| v.id != "AVB-NDYjYgs");
        save(&conn, "PL1", &feed, None).unwrap();
        let p = &list(&conn).unwrap()[0];
        assert_eq!(p.episodes.len(), 2);
        assert_eq!((p.episodes[1].video_id.as_str(), p.episodes[1].watched_at.is_some()), ("AVB-NDYjYgs", true));
    }

    /// El texto de cada vídeo se corta a los 20 000 bytes, que pueden caer en mitad de una letra.
    #[test]
    fn long_texts_with_accents() {
        for pad in 0..4 {
            let text = format!("{}\"d\":\"{}\"", "x".repeat(pad), "日本語".repeat(4000));
            let html = format!("{{\"lockupViewModel\":{{\"contentId\":\"FFLJU4QJyVU\",{text}}}}}");
            assert_eq!(parse_page(&html).videos.len(), 1);
            assert!(parse_channel(&html).lists.is_empty());
        }
    }

    #[test]
    fn guesses_the_series() {
        let conn = conn();
        conn.execute("INSERT INTO items (id, kind, title) VALUES (1, 'movie', 'Alien')", []).unwrap();
        conn.execute("INSERT INTO items (id, kind, title) VALUES (2, 'series', 'Alien: Earth')", []).unwrap();
        conn.execute("INSERT INTO items (id, kind, title) VALUES (3, 'series', 'Earth')", []).unwrap();
        assert_eq!(guess_item(&conn, "Alien: Earth – The Official Podcast").unwrap(), Some(2));
        assert_eq!(guess_item(&conn, "After the Shadows").unwrap(), None);
    }

    #[test]
    fn channel_paths_and_lists() {
        assert_eq!(channel_path("https://www.youtube.com/@collegenatmed/playlists").as_deref(), Some("@collegenatmed"));
        assert_eq!(channel_path("@collegenatmed").as_deref(), Some("@collegenatmed"));
        assert_eq!(
            channel_path("https://youtube.com/channel/UCQC4Zs_M7X3JFecjv5MEm-g").as_deref(),
            Some("channel/UCQC4Zs_M7X3JFecjv5MEm-g")
        );
        assert_eq!(channel_path("https://youtube.com/playlist?list=PLx"), None);
        let html = r#"<meta property="og:title" content="CNM"><meta property="og:image" content="https://yt3/a.jpg">
            {"lockupViewModel":{"contentImage":{"x":{"url":"https://i.ytimg.com/vi/8HUnW8IChv0/hqdefault.jpg?sqp=1","text":"4 videos"}},"contentId":"PLrcGaPRdYCisNNEuCjNhBF9Ly3em0gzYP","contentType":"LOCKUP_CONTENT_TYPE_PLAYLIST","metadata":{"title":{"content":"Chef \u0026 Vegan"}}}},
            {"lockupViewModel":{"contentId":"PLempty0000000","contentType":"LOCKUP_CONTENT_TYPE_PLAYLIST","text":"0 videos","metadata":{"title":{"content":"Empty"}}}},
            {"lockupViewModel":{"contentId":"abcdefghijk","contentType":"LOCKUP_CONTENT_TYPE_VIDEO","metadata":{"title":{"content":"A video"}}}}"#;
        let feed = parse_channel(html);
        assert_eq!(feed.title, "CNM");
        assert_eq!(feed.avatar.as_deref(), Some("https://yt3/a.jpg"));
        assert_eq!(
            feed.lists,
            vec![ChannelList {
                list_id: "PLrcGaPRdYCisNNEuCjNhBF9Ly3em0gzYP".into(),
                title: "Chef & Vegan".into(),
                thumb: Some("https://i.ytimg.com/vi/8HUnW8IChv0/hqdefault.jpg".into()),
                videos: Some(4),
            }]
        );
        let conn = conn();
        let id = save_channel(&conn, "@cnm", &feed).unwrap();
        let mut f = merge(Some(parse_rss(RSS)), None).unwrap();
        f.title = "Chef".into();
        let (pid, _) = save(&conn, "PLrcGaPRdYCisNNEuCjNhBF9Ly3em0gzYP", &f, Some(id)).unwrap();
        let c = &channels(&conn).unwrap()[0];
        assert_eq!(c.lists[0].podcast_id, Some(pid));
        conn.execute("DELETE FROM podcast_channels WHERE id = ?1", [id]).unwrap();
        assert!(list(&conn).unwrap().is_empty());
    }

    /// Contra YouTube de verdad: `cargo test podcasts -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_playlists() {
        let http = reqwest::Client::new();
        for list in ["PLIDyzBpnfjqnYn3WZ7PK5oeh9XxvYtPqs", "PLIDyzBpnfjqnXUeSwqqjR_jatz43RfC7i"] {
            let feed = fetch(&http, list).await.unwrap();
            println!("{} | {:?} | complete={} | {:?}", feed.title, feed.author, feed.complete, feed.cover);
            for v in &feed.videos {
                println!("  {} {:?} {:?} {}", v.id, v.duration, v.published, v.title);
            }
            assert!(!feed.videos.is_empty());
        }
        let ch = fetch_channel(&http, "@collegenatmed").await.unwrap();
        println!("{} | {} listas | {:?}", ch.title, ch.lists.len(), ch.avatar);
        for l in &ch.lists {
            println!("  {} {:?} {}", l.list_id, l.videos, l.title);
        }
        assert!(ch.lists.len() > 20);
    }
}
