//! Actualizaciones desde las Releases de GitHub. Media Hub es un solo .exe portable, así que no se usa
//! el actualizador de Tauri (pide instalador): se descarga el .exe nuevo junto al actual, se comprueba
//! su SHA-256 (la huella que da GitHub del archivo subido), se cambia por el que está en marcha
//! (Windows deja renombrar un .exe abierto) y se reinicia.

use crate::{library, net};
use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const REPO: &str = "yogeshdasa-droid/Media-Hub";
const ASSET: &str = "MediaHub.exe";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: u64,
    /// `sha256:…`, si GitHub la da.
    pub digest: Option<String>,
}

/// "v5.2.0", "5.2.0-series" → [5, 2, 0].
fn parse_version(s: &str) -> Vec<u64> {
    s.trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

fn newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(candidate), parse_version(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// La última Release, si es más nueva que esta versión y trae el .exe.
pub async fn check(http: &reqwest::Client, current: &str) -> Result<Option<Update>> {
    let resp = http
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let v: Value = resp.error_for_status()?.json().await?;
    let tag = v["tag_name"].as_str().unwrap_or_default();
    if !newer(tag, current) {
        return Ok(None);
    }
    let Some(asset) = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == ASSET)) else {
        return Ok(None);
    };
    Ok(Some(Update {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: v["body"].as_str().unwrap_or_default().to_string(),
        url: asset["browser_download_url"].as_str().ok_or_else(|| anyhow!("sin url"))?.to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
        digest: asset["digest"].as_str().map(str::to_string),
    }))
}

/// Descarga e instala la actualización y reinicia Media Hub. El progreso sale como `updating`.
pub async fn install(app: &AppHandle, http: &reqwest::Client, update: &Update) -> Result<()> {
    use sha2::{Digest, Sha256};

    let exe = std::env::current_exe()?;
    let new = exe.with_extension("exe.new");
    let total = update.size as usize;
    let mut last = 0;
    let bytes = net::download(http.get(&update.url), |done| {
        // Como mucho cada 512 KB, para no saturar la interfaz.
        if done - last > 512 * 1024 {
            last = done;
            library::emit(app, "updating", done, total, Some(update.version.clone()));
        }
    })
    .await?;
    if !valid(&bytes, update, &format!("{:x}", Sha256::digest(&bytes))) {
        bail!("update_corrupt");
    }
    tokio::fs::write(&new, &bytes).await?;
    replace(&exe, &new)?;
    library::emit(app, "done", 0, 0, None);
    Ok(())
}

/// ¿Es el programa que se subió a GitHub? Sin huella con la que compararlo, no se instala.
fn valid(bytes: &[u8], update: &Update, sha256: &str) -> bool {
    let expected = update.digest.as_deref().and_then(|d| d.strip_prefix("sha256:"));
    // Un .exe de Windows empieza por "MZ".
    bytes.len() as u64 == update.size && bytes.starts_with(b"MZ") && expected.is_some_and(|e| e.eq_ignore_ascii_case(sha256))
}

/// El .exe en marcha pasa a `.old` y el nuevo ocupa su sitio. Si algo falla, se deja como estaba.
fn replace(exe: &Path, new: &Path) -> Result<()> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e.into());
    }
    Ok(())
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

/// Al arrancar: borra lo que quedó de la actualización anterior.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("v5.2.0", "5.1.0"));
        assert!(newer("v5.1.1", "5.1.0"));
        assert!(newer("v6", "5.9.9"));
        assert!(!newer("v5.1.0-series", "5.1.0"));
        assert!(!newer("v5.0.9", "5.1.0"));
        assert!(!newer("", "5.1.0"));
    }

    #[test]
    fn only_the_published_file_is_installed() {
        let update = |digest: Option<&str>| Update {
            version: "9.0.0".into(),
            notes: String::new(),
            url: String::new(),
            size: 4,
            digest: digest.map(str::to_string),
        };
        assert!(valid(b"MZ12", &update(Some("sha256:ABC")), "abc"));
        assert!(!valid(b"MZ12", &update(Some("sha256:abd")), "abc"));
        assert!(!valid(b"MZ12", &update(None), "abc"));
        assert!(!valid(b"MZ1", &update(Some("sha256:abc")), "abc"));
        assert!(!valid(b"<htm", &update(Some("sha256:abc")), "abc"));
    }

    /// Contra la Release real de GitHub: `cargo test real_github -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_github_check() {
        let http = reqwest::Client::builder().user_agent("MediaHub-test").build().unwrap();
        tauri::async_runtime::block_on(async {
            let old = check(&http, "5.1.0").await.unwrap();
            println!("desde 5.1.0: {old:?}");
            assert!(old.is_some_and(|u| u.digest.is_some() && u.size > 1_000_000));
            assert!(check(&http, "99.0.0").await.unwrap().is_none());
        });
    }

    #[test]
    fn replace_swaps_and_keeps_old() {
        let dir = std::env::temp_dir().join(format!("serieshub-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("MediaHub.exe");
        let new = exe.with_extension("exe.new");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(dir);
    }
}
