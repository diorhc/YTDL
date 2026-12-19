//! In-app updates for Android. Tauri's updater plugin covers desktop only.
//!
//! Every release carries `android.json`: the version and, per CPU, the APK's
//! link, size and SHA-256. The app downloads its APK, checks it and hands it to
//! the system installer. Android asks the user to confirm, and itself refuses an
//! APK that isn't signed with the key of the installed app.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Where releases live. Set at build time only, to test against a local server.
const RELEASES: &str = match option_env!("YTDL_RELEASES_URL") {
    Some(url) => url,
    None => "https://github.com/diorhc/YTDL/releases",
};

#[derive(Debug, Clone, Deserialize)]
struct Apk {
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    platforms: HashMap<String, Apk>,
}

#[derive(Debug, Serialize)]
pub struct AndroidUpdate {
    version: String,
    size: u64,
}

/// `3.10.1` → (3, 10, 1)
fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// The APK for `arch` when the manifest is newer than `current`.
fn pick(manifest: &Manifest, current: &str, arch: &str, releases: &str) -> Result<Option<Apk>, String> {
    let latest = parse_version(&manifest.version).ok_or("The update file has an unexpected version")?;
    let current = parse_version(current).ok_or("Unknown app version")?;
    if latest <= current {
        return Ok(None);
    }
    let apk = manifest.platforms.get(arch).ok_or_else(|| format!("No update for this device ({arch})"))?;
    if !apk.url.starts_with(&format!("{releases}/download/")) || apk.url.contains("..") {
        return Err("The update link points to another site".into());
    }
    Ok(Some(apk.clone()))
}

async fn latest() -> Result<Option<(String, Apk)>, String> {
    if !cfg!(target_os = "android") {
        return Err("Android only".into());
    }
    let manifest: Manifest = client()?
        .get(format!("{RELEASES}/latest/download/android.json"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let apk = pick(&manifest, env!("CARGO_PKG_VERSION"), std::env::consts::ARCH, RELEASES)?;
    Ok(apk.map(|apk| (manifest.version, apk)))
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // between two reads, so a slow download still finishes
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

fn update_dir(app: &AppHandle) -> Result<PathBuf, String> {
    // Inside cacheDir: FileProvider (file_paths.xml) may share files from there
    Ok(app.path().app_cache_dir().map_err(|e| e.to_string())?.join("update"))
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Newer version for this device, or `None` when the app is up to date.
#[tauri::command]
pub async fn check_android_update(app: AppHandle) -> Result<Option<AndroidUpdate>, String> {
    let update = latest().await?;
    if update.is_none() {
        // The APK this version was installed from is no longer needed
        if let Ok(dir) = update_dir(&app) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    Ok(update.map(|(version, apk)| AndroidUpdate { version, size: apk.size }))
}

/// Downloads the APK (once), verifies it and opens the system installer.
/// Returns `installing`, or `permission` when Android first needs the user to
/// allow installs from YTDL: that settings page is open then, call again after.
#[tauri::command]
pub async fn install_android_update(app: AppHandle) -> Result<String, String> {
    let (version, apk) = latest().await?.ok_or("Already up to date")?;
    let dir = update_dir(&app)?;
    let file = dir.join("YTDL.apk");

    let ready = sha256_of(&file).is_ok_and(|sum| sum.eq_ignore_ascii_case(&apk.sha256));
    if !ready {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let part = dir.join("YTDL.apk.part");
        download(&app, &apk, &part).await?;
        let sum = sha256_of(&part).map_err(|e| e.to_string())?;
        if !sum.eq_ignore_ascii_case(&apk.sha256) {
            let _ = std::fs::remove_file(&part);
            return Err("The downloaded update is damaged (SHA-256 mismatch). Please try again.".into());
        }
        std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    }
    log::info!("[app_update] {version} verified, opening the installer");
    open_installer(&app, &file).await
}

async fn download(app: &AppHandle, apk: &Apk, dest: &Path) -> Result<(), String> {
    use std::io::Write;
    let mut response = client()?
        .get(&apk.url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let (mut done, mut shown) = (0u64, 0u64);
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        done += chunk.len() as u64;
        if done > apk.size {
            return Err("The update is larger than announced".into());
        }
        out.write_all(&chunk).map_err(|e| e.to_string())?;
        let percent = done * 100 / apk.size.max(1);
        if percent != shown {
            shown = percent;
            let _ = app.emit("app-update-progress", percent);
        }
    }
    out.sync_all().map_err(|e| e.to_string())
}

#[cfg(target_os = "android")]
async fn open_installer(app: &AppHandle, apk: &Path) -> Result<String, String> {
    crate::android_ytdl::install_apk(app, &apk.to_string_lossy()).await
}

#[cfg(not(target_os = "android"))]
async fn open_installer(_app: &AppHandle, _apk: &Path) -> Result<String, String> {
    Err("Android only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "https://github.com/diorhc/YTDL/releases";

    fn manifest(version: &str, url: &str) -> Manifest {
        serde_json::from_value(serde_json::json!({
            "version": version,
            "platforms": { "aarch64": { "url": url, "sha256": "ab", "size": 5 } }
        }))
        .unwrap()
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(parse_version("3.10.0") > parse_version("3.9.9"));
        assert_eq!(parse_version("v3.3.1"), Some((3, 3, 1)));
        assert_eq!(parse_version("3.3"), None);
        assert_eq!(parse_version("3.3.1-beta"), None);
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let url = format!("{HOME}/download/v3.4.0/YTDL_3.4.0_arm64-v8a.apk");
        let m = manifest("3.4.0", &url);
        assert_eq!(pick(&m, "3.3.1", "aarch64", HOME).unwrap().unwrap().url, url);
        assert!(pick(&m, "3.4.0", "aarch64", HOME).unwrap().is_none());
        assert!(pick(&m, "3.5.0", "aarch64", HOME).unwrap().is_none());
        assert!(pick(&m, "3.3.1", "riscv64", HOME).is_err());
    }

    #[test]
    fn a_link_to_another_place_is_refused() {
        for url in [
            "https://example.com/YTDL.apk",
            "https://github.com/other/YTDL/releases/download/v9/a.apk",
            "https://github.com/diorhc/YTDL/releases/download/../../../other/a.apk",
        ] {
            assert!(pick(&manifest("3.4.0", url), "3.3.1", "aarch64", HOME).is_err(), "{url}");
        }
    }
}
