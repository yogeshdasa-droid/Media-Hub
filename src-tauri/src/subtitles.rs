//! Subtítulos de OpenSubtitles (API REST v1). La clave es del usuario (ajuste `opensubtitlesKey`).
//! Se busca por hash del archivo (coincidencia exacta con tu versión) y por TMDb (serie + temporada +
//! episodio, o película), y el elegido se guarda junto al vídeo como `nombre.idioma.srt`, que mpv carga
//! solo.

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const API: &str = "https://api.opensubtitles.com/api/v1";
const UA: &str = concat!("SeriesHub v", env!("CARGO_PKG_VERSION"));

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubResult {
    pub file_id: i64,
    pub name: String,
    pub language: String,
    pub downloads: i64,
    pub hash_match: bool,
    pub hearing_impaired: bool,
}

/// Qué buscar: película o episodio, por TMDb.
pub enum Target {
    Movie { tmdb: i64 },
    Episode { show_tmdb: i64, season: i64, episode: i64 },
}

/// Hash de OpenSubtitles: tamaño + suma (u64, little endian) de los primeros y últimos 64 KiB.
pub fn movie_hash(path: &Path) -> Result<String> {
    const CHUNK: u64 = 65536;
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    if size < CHUNK {
        bail!("file_too_small");
    }
    let mut hash = size;
    let mut buf = vec![0u8; CHUNK as usize];
    for offset in [0, size - CHUNK] {
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(&mut buf)?;
        for w in buf.chunks_exact(8) {
            hash = hash.wrapping_add(u64::from_le_bytes(w.try_into().unwrap()));
        }
    }
    Ok(format!("{hash:016x}"))
}

fn check(resp: &reqwest::Response) -> Result<()> {
    match resp.status().as_u16() {
        401 | 403 => bail!("subs_unauthorized"),
        406 | 429 => bail!("subs_quota"),
        _ => Ok(()),
    }
}

pub async fn search(http: &reqwest::Client, key: &str, target: &Target, hash: Option<&str>, languages: &str) -> Result<Vec<SubResult>> {
    let mut q: Vec<(&str, String)> = vec![("languages", languages.to_lowercase())];
    match target {
        Target::Movie { tmdb } => q.push(("tmdb_id", tmdb.to_string())),
        Target::Episode { show_tmdb, season, episode } => {
            q.push(("parent_tmdb_id", show_tmdb.to_string()));
            q.push(("season_number", season.to_string()));
            q.push(("episode_number", episode.to_string()));
        }
    }
    if let Some(h) = hash {
        q.push(("moviehash", h.to_string()));
    }
    // La API pide los parámetros en orden alfabético (si no, redirige).
    q.sort_by(|a, b| a.0.cmp(b.0));
    let resp = http.get(format!("{API}/subtitles")).header("Api-Key", key).header("User-Agent", UA).query(&q).send().await?;
    check(&resp)?;
    let v: Value = resp.error_for_status()?.json().await?;
    Ok(parse_results(&v))
}

fn parse_results(v: &Value) -> Vec<SubResult> {
    let mut out: Vec<SubResult> = v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|d| {
                    let at = &d["attributes"];
                    let file = at["files"].as_array()?.first()?;
                    Some(SubResult {
                        file_id: file["file_id"].as_i64()?,
                        name: at["release"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .or(file["file_name"].as_str())
                            .unwrap_or("?")
                            .to_string(),
                        language: at["language"].as_str().unwrap_or("").to_string(),
                        downloads: at["download_count"].as_i64().unwrap_or(0),
                        hash_match: at["moviehash_match"].as_bool().unwrap_or(false),
                        hearing_impaired: at["hearing_impaired"].as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.hash_match.cmp(&a.hash_match).then(b.downloads.cmp(&a.downloads)));
    out
}

/// Descarga el subtítulo y lo guarda junto al vídeo. Devuelve la ruta.
pub async fn download(http: &reqwest::Client, key: &str, sub_file_id: i64, video: &Path, language: &str) -> Result<PathBuf> {
    let resp = http
        .post(format!("{API}/download"))
        .header("Api-Key", key)
        .header("User-Agent", UA)
        .json(&serde_json::json!({ "file_id": sub_file_id }))
        .send()
        .await?;
    check(&resp)?;
    let v: Value = resp.error_for_status()?.json().await?;
    let link = v["link"].as_str().context("subs_no_link")?;
    let bytes = http.get(link).header("User-Agent", UA).send().await?.error_for_status()?.bytes().await?;
    let path = target_path(video, language);
    std::fs::write(&path, &bytes).with_context(|| format!("no se pudo guardar {}", path.display()))?;
    Ok(path)
}

/// `Serie S01E01.mkv` → `Serie S01E01.es.srt` (sin pisar uno que ya exista: `.es.2.srt`…).
fn target_path(video: &Path, language: &str) -> PathBuf {
    let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = video.parent().unwrap_or(Path::new("."));
    let lang: String = language.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let mut path = dir.join(format!("{stem}.{lang}.srt"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}.{lang}.{n}.srt"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_paths() {
        let dir = std::env::temp_dir().join("serieshub-subs-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Show S01E01.mkv");
        std::fs::write(&video, vec![1u8; 200_000]).unwrap();
        // tamaño + 2 × 8192 palabras de 0x0101010101010101
        let expected = 200_000u64.wrapping_add(0x0101010101010101u64.wrapping_mul(16384));
        assert_eq!(movie_hash(&video).unwrap(), format!("{expected:016x}"));
        assert_eq!(target_path(&video, "es"), dir.join("Show S01E01.es.srt"));
        std::fs::write(dir.join("Show S01E01.es.srt"), "x").unwrap();
        assert_eq!(target_path(&video, "es"), dir.join("Show S01E01.es.2.srt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn results_sorted_hash_first() {
        let v: Value = serde_json::from_str(
            r#"{"data":[
              {"attributes":{"language":"es","download_count":900,"release":"A","moviehash_match":false,"files":[{"file_id":1,"file_name":"a.srt"}]}},
              {"attributes":{"language":"es","download_count":5,"release":"","moviehash_match":true,"files":[{"file_id":2,"file_name":"b.srt"}]}},
              {"attributes":{"language":"es","download_count":5,"files":[]}}
            ]}"#,
        )
        .unwrap();
        let r = parse_results(&v);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].file_id, r[0].name.as_str(), r[0].hash_match), (2, "b.srt", true));
        assert_eq!(r[1].file_id, 1);
    }
}
