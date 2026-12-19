//! Cover images of sites other than YouTube.
//!
//! The page itself may only load images from YouTube (CSP), and links from
//! Instagram, TikTok and others expire after a while. So the app downloads
//! such a cover once and keeps a copy in its cache.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

use crate::commands::validate_url;
use crate::db::Database;

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 500;

/// Only real pictures are cached and handed to the page (no HTML, no SVG).
fn is_image(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"GIF8")
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
        || (b.get(4..8) == Some(b"ftyp") && matches!(b.get(8..12), Some(b"avif" | b"avis")))
}

fn cache_file(dir: &Path, url: &str) -> PathBuf {
    use sha2::Digest;
    dir.join(format!("{:x}", sha2::Sha256::digest(url.as_bytes())))
}

/// Deletes the oldest covers when there are more than `max`.
fn prune(dir: &Path, max: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() > max {
        files.sort();
        for (_, path) in &files[..files.len() - max] {
            let _ = std::fs::remove_file(path);
        }
    }
}

async fn download(url: &str, proxy: Option<String>) -> Result<Vec<u8>, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        // a redirect must not lead into the local network either
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 || validate_url(attempt.url().as_str()).is_err() {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(&proxy).map_err(|e| e.to_string())?);
    }
    let mut response = builder
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return Err("The cover is too large".into());
        }
    }
    is_image(&bytes).then_some(bytes).ok_or_else(|| "Not an image".into())
}

/// The cover's bytes, from the cache or downloaded once.
#[tauri::command]
pub async fn get_thumbnail(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    url: String,
) -> Result<tauri::ipc::Response, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("thumbnails");
    let file = cache_file(&dir, &url);
    if let Ok(bytes) = std::fs::read(&file) {
        if is_image(&bytes) {
            return Ok(tauri::ipc::Response::new(bytes));
        }
    }
    validate_url(&url)?;
    let proxy = db
        .lock()
        .ok()
        .and_then(|d| d.get_setting("proxy").ok().flatten())
        .and_then(|p| crate::cookies::valid_proxy(&p));
    let bytes = download(&url, proxy).await?;
    if std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&file, &bytes).is_ok() {
        prune(&dir, MAX_FILES);
    }
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_are_accepted() {
        assert!(is_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(is_image(b"RIFF\x00\x00\x00\x00WEBPVP8 "));
        assert!(is_image(b"\x00\x00\x00\x1cftypavif"));
        for bad in [&b"<html>"[..], b"<svg xmlns=", b"", b"RIFF\x00\x00\x00\x00WAVE", b"\x00\x00\x00\x1cftypisom"] {
            assert!(!is_image(bad));
        }
    }

    #[test]
    fn the_oldest_covers_go_first() {
        let dir = std::env::temp_dir().join(format!("ytdl-thumbs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["old", "mid", "new"].iter().enumerate() {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1000 + i as u64)).unwrap();
        }
        prune(&dir, 2);
        assert!(!dir.join("old").exists() && dir.join("mid").exists() && dir.join("new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
