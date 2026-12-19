//! Listas de YouTube vinculadas a una temporada: se leen con el feed RSS público de la lista (sin
//! clave, hasta 15 vídeos) y cada vídeo se empareja con su episodio. Solo se guarda el id del vídeo:
//! se ve en el reproductor de YouTube de la app (como los tráilers), no se descarga nada.

use anyhow::{Result, bail};
use regex::Regex;
use std::sync::LazyLock;

static LIST_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]list=([A-Za-z0-9_-]{10,})").unwrap());
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<entry>.*?<yt:videoId>([A-Za-z0-9_-]{11})</yt:videoId>.*?<title>(.*?)</title>").unwrap()
});
// "Ep. 3", "Ep.5", "Episode 4", "Episodio 2", "#7", "Part 2".
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:\bep(?:isode|isodio)?\.?|#|\bpart)\s*(\d{1,3})\b").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
}

/// El id de la lista de un enlace de YouTube (o el id tal cual).
pub fn list_id(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(c) = LIST_ID.captures(url) {
        return Some(c[1].to_string());
    }
    (url.len() >= 10 && url.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')).then(|| url.to_string())
}

pub fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">")
}

/// Vídeos de una lista (en el orden del feed).
pub async fn playlist(http: &reqwest::Client, list: &str) -> Result<Vec<Video>> {
    let resp = http.get(format!("https://www.youtube.com/feeds/videos.xml?playlist_id={list}")).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        bail!("playlist_not_found");
    }
    let xml = resp.error_for_status()?.text().await?;
    Ok(parse_feed(&xml))
}

fn parse_feed(xml: &str) -> Vec<Video> {
    ENTRY.captures_iter(xml).map(|c| Video { id: c[1].to_string(), title: unescape(&c[2]) }).collect()
}

/// Empareja vídeos con episodios (`episodes`: números de la temporada, en orden). Primero por el número
/// del título ("Ep. 3" → 3); los que no lo dicen, en orden, a los episodios que queden libres.
pub fn match_videos(videos: &[Video], episodes: &[i64]) -> Vec<(i64, Video)> {
    let mut out: Vec<(i64, Video)> = Vec::new();
    let mut rest: Vec<&Video> = Vec::new();
    // El feed va del más reciente al más antiguo o al revés según la lista: para el orden, por número.
    for v in videos {
        match NUMBER.captures(&v.title).and_then(|c| c[1].parse::<i64>().ok()) {
            Some(n) if episodes.contains(&n) && !out.iter().any(|(e, _)| *e == n) => out.push((n, v.clone())),
            _ => rest.push(v),
        }
    }
    let taken: Vec<i64> = out.iter().map(|(e, _)| *e).collect();
    let mut free = episodes.iter().filter(|e| !taken.contains(e));
    for v in rest {
        match free.next() {
            Some(e) => out.push((*e, v.clone())),
            None => break,
        }
    }
    out.sort_by_key(|(e, _)| *e);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, title: &str) -> Video {
        Video { id: id.into(), title: title.into() }
    }

    #[test]
    fn list_ids() {
        assert_eq!(
            list_id("https://youtube.com/playlist?list=PLIDyzBpnfjqnXUeSwqqjR_jatz43RfC7i&si=SZbth_tgVD4eJVde").as_deref(),
            Some("PLIDyzBpnfjqnXUeSwqqjR_jatz43RfC7i")
        );
        assert_eq!(list_id("PLIDyzBpnfjqnXUeSwqqjR_jatz43RfC7i").as_deref(), Some("PLIDyzBpnfjqnXUeSwqqjR_jatz43RfC7i"));
        assert_eq!(list_id("hola que tal"), None);
    }

    #[test]
    fn feed_and_matching() {
        let xml = r#"<feed><entry><id>x</id><yt:videoId>LBDSP21mGQM</yt:videoId><title>After The Shadows | Season Finale With Paul Simms</title></entry>
            <entry><yt:videoId>j1zqC2UA5Ko</yt:videoId><title>After the Shadows Ep. 1 - Kristen Schaal | FX</title></entry>
            <entry><yt:videoId>0d7pjdd6f-Y</yt:videoId><title>After the Shadows Ep.5 - Doug Jones &amp; co</title></entry></feed>"#;
        let videos = parse_feed(xml);
        assert_eq!(videos.len(), 3);
        assert_eq!(videos[2].title, "After the Shadows Ep.5 - Doug Jones & co");
        let m = match_videos(&videos, &[1, 2, 3, 4, 5]);
        let got: Vec<(i64, &str)> = m.iter().map(|(e, v)| (*e, v.id.as_str())).collect();
        // El final sin número va al primer episodio libre (2).
        assert_eq!(got, vec![(1, "j1zqC2UA5Ko"), (2, "LBDSP21mGQM"), (5, "0d7pjdd6f-Y")]);
    }

    #[test]
    fn finale_goes_last_when_numbers_fill_the_rest() {
        let videos: Vec<Video> = (1..=8)
            .map(|n| v(&format!("id{n}"), &format!("After the Shadows Ep. {n} - x")))
            .chain([v("fin", "Season Finale With Paul Simms")])
            .collect();
        let m = match_videos(&videos, &(1..=10).collect::<Vec<_>>());
        assert_eq!(m.last().map(|(e, v)| (*e, v.id.as_str())), Some((9, "fin")));
    }
}
