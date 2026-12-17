//! "Diagnostics": one button that checks everything a download depends on
//! (yt-dlp, ffmpeg, Deno, cookies, network, disk) and builds a plain-text
//! report for a bug report. The report never contains API keys or cookie
//! contents, and the home folder is shortened to `~`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::Database;
use crate::download;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// `app`, `ytdlp`, `ffmpeg`, `deno`, `cookies`, `network`, `disk`
    pub id: &'static str,
    /// `ok`, `warn` or `fail`
    pub status: &'static str,
    /// Short machine-made detail (versions, sizes, error text).
    pub detail: String,
    /// What to do about a warning or failure (a translation key suffix).
    pub hint: Option<&'static str>,
}

impl Check {
    fn new(id: &'static str, status: &'static str, detail: impl Into<String>) -> Self {
        Self { id, status, detail: detail.into(), hint: None }
    }
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub checks: Vec<Check>,
    pub report: String,
}

/// First line of a tool's `--version` output, or the error.
async fn tool_version(program: &str, arg: &str) -> Result<String, String> {
    let run = download::create_hidden_command(program).arg(arg).output();
    match tokio::time::timeout(Duration::from_secs(20), run).await {
        Err(_) => Err("timed out".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(out)) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string()),
        Ok(Ok(out)) => Err(format!("exit {}", out.status)),
    }
}

/// `ffmpeg version 7.1-full_build-www.gyan.dev Copyright …` → `7.1-full_build-www.gyan.dev`
pub fn ffmpeg_version(first_line: &str) -> String {
    first_line
        .strip_prefix("ffmpeg version ")
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or(first_line)
        .to_string()
}

async fn check_ytdlp(app: &AppHandle) -> Check {
    #[cfg(target_os = "android")]
    {
        let status = crate::android_ytdl::status(app).await;
        if status.ready {
            return Check::new("ytdlp", "ok", status.version.unwrap_or_default());
        }
    }
    match tool_version(&download::get_ytdlp_path(app), "--version").await {
        Ok(v) => Check::new("ytdlp", "ok", v),
        Err(e) => Check::new("ytdlp", "fail", e).hint("ytdlp"),
    }
}

async fn check_ffmpeg(app: &AppHandle) -> Check {
    match tool_version(&download::get_ffmpeg_path(app), "-version").await {
        Ok(v) => Check::new("ffmpeg", "ok", ffmpeg_version(&v)),
        Err(e) => Check::new("ffmpeg", "fail", e).hint("ffmpeg"),
    }
}

async fn check_deno() -> Check {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Check::new("deno", "ok", "-");
    }
    match crate::tool_install_commands::check_deno().await {
        Ok(Some(v)) => Check::new("deno", "ok", v),
        _ => Check::new("deno", "warn", "not installed").hint("deno"),
    }
}

/// Cookie choice from the settings: none, a browser, or a cookies.txt file.
pub fn check_cookies(browser: &str, file: &str, now: std::time::SystemTime) -> Check {
    let file = file.trim();
    if !file.is_empty() {
        let Ok(meta) = std::fs::metadata(file) else {
            return Check::new("cookies", "fail", "file not found").hint("cookiesFile");
        };
        let count = std::fs::read_to_string(file)
            .map_err(|_| "unreadable".to_string())
            .and_then(|t| crate::cookies::count_netscape_cookies(&t));
        let age_days = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .map(|d| d.as_secs() / 86_400)
            .unwrap_or(0);
        return match count {
            Err(e) => Check::new("cookies", "fail", e).hint("cookiesFile"),
            Ok(n) if age_days > 30 => {
                Check::new("cookies", "warn", format!("file, {n} cookies, {age_days} days old"))
                    .hint("cookiesOld")
            }
            Ok(n) => Check::new("cookies", "ok", format!("file, {n} cookies, {age_days} days old")),
        };
    }
    let browser = browser.trim();
    if browser.is_empty() || browser == "none" {
        Check::new("cookies", "ok", "not used")
    } else {
        Check::new("cookies", "ok", format!("browser: {browser}"))
    }
}

async fn check_network() -> Check {
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(10)).build() {
        Ok(c) => c,
        Err(e) => return Check::new("network", "fail", e.to_string()).hint("network"),
    };
    let started = Instant::now();
    match client.get("https://www.youtube.com/generate_204").send().await {
        Ok(resp) if resp.status().is_success() => {
            let ms = started.elapsed().as_millis();
            let status = if ms > 3000 { "warn" } else { "ok" };
            let check = Check::new("network", status, format!("youtube.com {ms} ms"));
            if ms > 3000 { check.hint("networkSlow") } else { check }
        }
        Ok(resp) => Check::new("network", "warn", format!("youtube.com HTTP {}", resp.status())).hint("network"),
        Err(e) => Check::new("network", "fail", short_error(&e.to_string())).hint("network"),
    }
}

fn short_error(e: &str) -> String {
    e.chars().take(160).collect()
}

/// Free space and write access in the download folder.
pub fn check_disk(dir: &str) -> Check {
    let path = std::path::Path::new(dir);
    if std::fs::create_dir_all(path).is_err() {
        return Check::new("disk", "fail", "cannot create the download folder").hint("diskFolder");
    }
    let probe = path.join(format!(".ytdl-write-test-{}", std::process::id()));
    let writable = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    if !writable {
        return Check::new("disk", "fail", "the download folder is read-only").hint("diskFolder");
    }
    match fs2::available_space(path) {
        Ok(free) => {
            let gb = free as f64 / 1_073_741_824.0;
            let detail = format!("{gb:.1} GB free");
            if free < 200 * 1024 * 1024 {
                Check::new("disk", "fail", detail).hint("diskFull")
            } else if free < 2 * 1024 * 1024 * 1024 {
                Check::new("disk", "warn", detail).hint("diskFull")
            } else {
                Check::new("disk", "ok", detail)
            }
        }
        Err(e) => Check::new("disk", "warn", e.to_string()),
    }
}

/// Replaces the home folder with `~` so the report does not show the user name.
pub fn redact(text: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| h.len() > 3) else {
        return text.to_string();
    };
    let mut out = text.replace(home, "~");
    // Windows paths may also appear with forward slashes.
    let forward = home.replace('\\', "/");
    if forward != home {
        out = out.replace(&forward, "~");
    }
    out
}

fn home_dir() -> Option<String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        dirs::home_dir().map(|p| p.to_string_lossy().to_string())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        None
    }
}

/// Settings worth seeing in a bug report. Keys, cookies and tokens are never
/// included: only an allowlist of harmless values.
const REPORT_SETTINGS: &[&str] = &[
    "download_path",
    "default_quality",
    "max_concurrent_downloads",
    "file_layout",
    "ytdlp_flags",
    "speed_limit",
    "embed_thumbnail",
    "embed_metadata",
    "subtitles",
    "subtitle_langs",
    "sponsorblock",
    "sponsorblock_categories",
    "subtitle_auto",
    "container",
    "video_codec",
    "audio_format",
    "audio_bitrate",
    "embed_chapters",
    "concurrent_fragments",
    "impersonate",
    // "proxy" is left out: it can carry a user name and password
    "auto_start_download",
    "resume_on_start",
    "skip_downloaded",
    "transcription_engine",
];

fn build_report(app: &AppHandle, checks: &[Check], db: &Database) -> String {
    let mut out = String::new();
    let line = |out: &mut String, s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    line(&mut out, format!("YTDL {} diagnostics", app.package_info().version));
    line(
        &mut out,
        format!(
            "{} {} · {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S %z")
        ),
    );
    out.push('\n');
    line(&mut out, "== Checks".into());
    for c in checks {
        line(&mut out, format!("[{}] {}: {}", c.status.to_uppercase(), c.id, c.detail));
    }

    out.push('\n');
    line(&mut out, "== Settings".into());
    for key in REPORT_SETTINGS {
        if let Ok(Some(v)) = db.get_setting(key) {
            line(&mut out, format!("{key} = {v}"));
        }
    }
    let browser = db.get_setting(crate::cookies::BROWSER_KEY).ok().flatten().unwrap_or_default();
    let file = db.get_setting(crate::cookies::FILE_KEY).ok().flatten().unwrap_or_default();
    let cookies = if !file.trim().is_empty() {
        "file".to_string()
    } else if browser.trim().is_empty() || browser == "none" {
        "none".to_string()
    } else {
        format!("browser ({browser})")
    };
    line(&mut out, format!("cookies = {cookies}"));
    let has_key = db.get_setting("openai_api_key").ok().flatten().is_some_and(|k| !k.trim().is_empty());
    line(&mut out, format!("openai_api_key = {}", if has_key { "set" } else { "not set" }));

    out.push('\n');
    line(&mut out, "== Recent errors".into());
    let errors: Vec<serde_json::Value> = db
        .get_downloads()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d["status"] == "error")
        .take(10)
        .collect();
    if errors.is_empty() {
        line(&mut out, "(none)".into());
    }
    for d in errors {
        let host = url::Url::parse(d["url"].as_str().unwrap_or(""))
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        line(
            &mut out,
            format!(
                "{} · {} · {} · {}",
                d["updatedAt"].as_str().unwrap_or(""),
                host,
                d["errorCode"].as_str().unwrap_or(""),
                d["error"].as_str().unwrap_or("").replace('\n', " ")
            ),
        );
    }

    out.push('\n');
    line(&mut out, "== Log (most recent last)".into());
    let log = crate::applog::recent_lines();
    if log.is_empty() {
        line(&mut out, "(not captured on this platform)".into());
    }
    for l in log.iter().rev().take(250).rev() {
        line(&mut out, l.clone());
    }
    redact(&out, home_dir().as_deref())
}

/// Runs every check (the slow ones in parallel) and builds the report.
#[tauri::command]
pub async fn run_diagnostics(app: AppHandle) -> Result<Diagnostics, String> {
    let db_state = app.state::<Arc<Mutex<Database>>>().inner().clone();
    let (browser, file, download_dir) = {
        let db = db_state.lock().map_err(|e| e.to_string())?;
        let get = |k: &str| db.get_setting(k).ok().flatten().unwrap_or_default();
        (
            get(crate::cookies::BROWSER_KEY),
            get(crate::cookies::FILE_KEY),
            get("download_path"),
        )
    };
    let download_dir = if download_dir.trim().is_empty() {
        crate::commands::default_download_dir(&app)
    } else {
        download_dir
    };

    let (ytdlp, ffmpeg, deno, network) =
        tokio::join!(check_ytdlp(&app), check_ffmpeg(&app), check_deno(), check_network());
    let app_check = Check::new(
        "app",
        "ok",
        format!("{} · {} {}", app.package_info().version, std::env::consts::OS, std::env::consts::ARCH),
    );
    let disk_dir = download_dir.clone();
    let disk = tokio::task::spawn_blocking(move || check_disk(&disk_dir))
        .await
        .unwrap_or_else(|e| Check::new("disk", "warn", e.to_string()));
    let checks = vec![
        app_check,
        ytdlp,
        ffmpeg,
        deno,
        check_cookies(&browser, &file, std::time::SystemTime::now()),
        network,
        disk,
    ];

    let report = {
        let db = db_state.lock().map_err(|e| e.to_string())?;
        build_report(&app, &checks, &db)
    };
    let checks = checks
        .into_iter()
        .map(|mut c| {
            c.detail = redact(&c.detail, home_dir().as_deref());
            c
        })
        .collect();
    Ok(Diagnostics { checks, report })
}

/// Saves the report where the user chose (a .txt or .log file only).
#[tauri::command]
pub fn save_diagnostics_report(path: String, report: String) -> Result<(), String> {
    let lower = path.to_lowercase();
    if !(lower.ends_with(".txt") || lower.ends_with(".log")) {
        return Err("bad_extension".into());
    }
    std::fs::write(&path, report).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_version_is_shortened() {
        assert_eq!(
            ffmpeg_version("ffmpeg version 7.1-full_build-www.gyan.dev Copyright (c) 2000-2024"),
            "7.1-full_build-www.gyan.dev"
        );
        assert_eq!(ffmpeg_version("something else"), "something else");
    }

    #[test]
    fn home_folder_is_hidden() {
        let text = r"saved to C:\Users\anna\Videos and C:/Users/anna/Music";
        assert_eq!(redact(text, Some(r"C:\Users\anna")), r"saved to ~\Videos and ~/Music");
        assert_eq!(redact("x", None), "x");
    }

    #[test]
    fn cookie_choices_are_reported() {
        let now = std::time::SystemTime::now();
        assert_eq!(check_cookies("none", "", now).detail, "not used");
        assert_eq!(check_cookies("firefox", "", now).detail, "browser: firefox");
        let missing = check_cookies("", "Z:/definitely/missing/cookies.txt", now);
        assert_eq!((missing.status, missing.hint), ("fail", Some("cookiesFile")));

        let path = std::env::temp_dir().join(format!("ytdl-cookies-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&path, "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tabc\n").unwrap();
        let ok = check_cookies("", path.to_str().unwrap(), now);
        assert_eq!(ok.status, "ok", "{}", ok.detail);
        let later = now + Duration::from_secs(40 * 86_400);
        assert_eq!(check_cookies("", path.to_str().unwrap(), later).hint, Some("cookiesOld"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn disk_check_reports_free_space() {
        let dir = std::env::temp_dir().join(format!("ytdl-disk-{}", uuid::Uuid::new_v4()));
        let check = check_disk(dir.to_str().unwrap());
        assert_ne!(check.status, "fail", "{}", check.detail);
        assert!(check.detail.contains("GB free"), "{}", check.detail);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_files_must_be_text() {
        assert_eq!(save_diagnostics_report("C:/x/evil.exe".into(), "r".into()), Err("bad_extension".into()));
    }
}
