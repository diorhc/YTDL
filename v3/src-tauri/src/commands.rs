use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::Database;
use crate::download::{self, DownloadManager, DownloadProgress};
use crate::rss;

const RSS_SYNC_BATCH_SIZE: usize = 200;

/// Validates a URL for security (SSRF protection).
/// Resolves the hostname and checks against RFC 1918, loopback, and link-local ranges
/// to prevent bypasses via decimal IPs, IPv6-mapped addresses, or DNS rebinding.
pub(crate) fn validate_url(url: &str) -> Result<(), String> {
    if url.trim().is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    if url.len() < 10 {
        return Err("URL is too short".to_string());
    }

    let trimmed = url.trim().to_lowercase();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("URL must start with http:// or https://".to_string());
    }

    // Parse the URL properly
    let parsed = url::Url::parse(url.trim()).map_err(|e| format!("Invalid URL: {}", e))?;
    let host_str = parsed.host_str().ok_or("URL has no host")?;

    // Direct pattern checks for common bypass strings
    let blocked_patterns = ["localhost", "file://"];
    for pattern in blocked_patterns {
        if trimmed.contains(pattern) {
            return Err(format!("URL contains blocked pattern: {}", pattern));
        }
    }

    // Resolve hostname to IP addresses and validate each one
    let port = parsed.port_or_known_default().unwrap_or(80);
    let resolve_target = format!("{}:{}", host_str, port);
    if let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&resolve_target.as_str()) {
        for addr in addrs {
            let ip = addr.ip();
            if is_private_or_reserved_ip(&ip) {
                return Err(format!(
                    "URL resolves to private/reserved IP address ({}). This is blocked for security.",
                    ip
                ));
            }
        }
    }
    // If DNS resolution fails, do a textual check as fallback
    else {
        check_host_textual(host_str)?;
    }

    Ok(())
}

/// Check if an IP address is private, loopback, link-local, or otherwise reserved
fn is_private_or_reserved_ip(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()           // 127.0.0.0/8
            || v4.is_private()         // 10/8, 172.16/12, 192.168/16
            || v4.is_link_local()      // 169.254/16
            || v4.is_broadcast()       // 255.255.255.255
            || v4.is_unspecified()     // 0.0.0.0
            || v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64  // 100.64/10 (CGNAT)
            || v4.octets()[0] == 198 && (v4.octets()[1] & 0xFE) == 18  // 198.18/15 (benchmarking)
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()           // ::1
            || v6.is_unspecified()     // ::
            // IPv6 unique local (fc00::/7)
            || (v6.segments()[0] & 0xFE00) == 0xFC00
            // IPv6 link-local (fe80::/10)
            || (v6.segments()[0] & 0xFFC0) == 0xFE80
            // IPv4-mapped IPv6 (::ffff:x.x.x.x) — check the embedded IPv4
            || {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    is_private_or_reserved_ip(&std::net::IpAddr::V4(v4))
                } else {
                    false
                }
            }
        }
    }
}

/// Textual fallback for host validation when DNS resolution fails
fn check_host_textual(host: &str) -> Result<(), String> {
    let h = host.to_lowercase();
    let blocked = [
        "localhost", "127.0.0.1", "0.0.0.0", "::1", "[::1]",
    ];
    for b in blocked {
        if h == b || h.starts_with(&format!("{}.", b)) {
            return Err(format!("URL host '{}' is blocked", host));
        }
    }
    // Block known private ranges textually
    if h.starts_with("10.") || h.starts_with("192.168.") || h.starts_with("169.254.") {
        return Err(format!("URL host '{}' is in a private IP range", host));
    }
    if h.starts_with("172.") {
        if let Some(second) = h.split('.').nth(1) {
            if let Ok(octet) = second.parse::<u8>() {
                if (16..=31).contains(&octet) {
                    return Err(format!("URL host '{}' is in a private IP range", host));
                }
            }
        }
    }
    Ok(())
}

/// Allowed yt-dlp flags that take a separate value (`-f best`, `--retries 5`).
const ALLOWED_VALUE_FLAGS: &[&str] = &[
    "-f", "--format", "-S", "--format-sort", "--merge-output-format",
    "--audio-format", "--audio-quality",
    "-o", "--output",
    "--sub-lang", "--sub-langs", "--sub-format",
    "-R", "--retries", "--fragment-retries", "--buffer-size",
    "--http-chunk-size", "-N", "--concurrent-fragments",
    "-r", "--limit-rate", "--throttled-rate",
    "--sleep-interval", "--min-sleep-interval", "--max-sleep-interval",
    "--recode-video", "--remux-video",
    "--playlist-start", "--playlist-end", "-I", "--playlist-items",
    "--socket-timeout", "--source-address",
    "--sponsorblock-mark", "--sponsorblock-remove",
    "--age-limit", "--match-filter", "--match-filters",
];

/// Allowed yt-dlp flags without a value.
const ALLOWED_SWITCH_FLAGS: &[&str] = &[
    "--video-multistreams", "--audio-multistreams", "--prefer-free-formats",
    "--restrict-filenames", "--no-overwrites", "--continue", "--no-continue",
    "--embed-thumbnail", "--embed-metadata", "--embed-subs",
    "--embed-chapters", "--embed-info-json",
    "--write-thumbnail", "--write-subs", "--write-auto-subs",
    "-x", "--extract-audio", "-k", "--keep-video",
    "--no-playlist", "--yes-playlist",
    "--no-warnings", "--newline", "--progress",
    "--no-mtime", "--geo-bypass", "--no-sponsorblock", "--no-match-filter",
];

/// Sanitize user-supplied yt-dlp flags with an ALLOWLIST, parsing flag→value
/// pairs. Blocks command execution / exfiltration flags such as `--exec`,
/// `--proxy`, `--print-to-file`, `--load-info-json`, `--batch-file`, and —
/// unlike a per-token filter — also drops the VALUE of a blocked flag, so
/// `--exec "rm -rf"` cannot leave `rm -rf` behind as a stray argument
/// (yt-dlp would treat it as a URL to download).
pub(crate) fn sanitize_ytdlp_flags(flags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        let token = &flags[i];
        let lower = token.to_lowercase();

        if !token.starts_with('-') {
            // A bare value that isn't attached to an allowed flag: drop it.
            i += 1;
            continue;
        }

        // `--flag=value` form
        if let Some((name, _)) = lower.split_once('=') {
            if ALLOWED_VALUE_FLAGS.contains(&name) {
                out.push(token.clone());
            }
            i += 1;
            continue;
        }

        if ALLOWED_VALUE_FLAGS.contains(&lower.as_str()) {
            if let Some(value) = flags.get(i + 1) {
                out.push(token.clone());
                out.push(value.clone());
            }
            i += 2;
        } else if ALLOWED_SWITCH_FLAGS.contains(&lower.as_str()) {
            out.push(token.clone());
            i += 1;
        } else {
            // Blocked or unknown flag: also swallow what looks like its value.
            let next_is_value = flags.get(i + 1).is_some_and(|n| !n.starts_with('-'));
            i += if next_is_value { 2 } else { 1 };
        }
    }
    out
}

/// Shell-escape a URL for safe inclusion in a shell command string.
/// Wraps in single quotes and escapes any embedded single quotes.
#[cfg(target_os = "android")]
fn shell_escape_url(url: &str) -> String {
    format!("'{}'", url.replace('\'', "'\\''"))
}

pub fn default_download_dir(app: &AppHandle) -> String {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        // On Android, always use shared storage so Termux can write there
        download::android_shared_download_dir()
    }

    #[cfg(target_os = "ios")]
    {
        // On iOS, use app_data_dir which is always writable
        match app.path().app_data_dir() {
            Ok(dir) => {
                let download_dir = dir.join("downloads").join("YTDL");
                if std::fs::create_dir_all(&download_dir).is_ok() {
                    return download_dir.to_string_lossy().to_string();
                }
                log::warn!("Could not create downloads subdirectory, using app_data_dir directly");
                dir.to_string_lossy().to_string()
            }
            Err(e) => {
                log::error!("Failed to get app_data_dir: {}", e);
                std::path::PathBuf::from("YTDL")
                    .to_string_lossy()
                    .to_string()
            }
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        // On desktop, prefer XDG download directory, fallback to app_data_dir
        let download_dir = dirs::download_dir()
            .map(|dir| dir.join("YTDL"))
            .or_else(|| app.path().app_data_dir().ok().map(|dir| dir.join("downloads").join("YTDL")))
            .unwrap_or_else(|| {
                // Fallback to cache_dir or temp
                app.path().cache_dir()
                    .or_else(|_| app.path().temp_dir())
                    .unwrap_or_else(|_| std::path::PathBuf::from("YTDL"))
            });
        
        // Try to create the directory
        if let Err(e) = std::fs::create_dir_all(&download_dir) {
            log::warn!("Failed to create download directory '{}': {}", download_dir.display(), e);
        }
        
        download_dir.to_string_lossy().to_string()
    }
}

async fn emit_rss_sync_progress(
    app: &AppHandle,
    feed_id: &str,
    phase: &str,
    processed: usize,
    total: usize,
    message: Option<String>,
) {
    let progress = if total == 0 {
        if phase == "completed" { 100.0 } else { 0.0 }
    } else {
        ((processed as f64 / total as f64) * 100.0).min(100.0)
    };

    let _ = app.emit(
        "rss-sync-progress",
        serde_json::json!({
            "feedId": feed_id,
            "phase": phase,
            "processed": processed,
            "total": total,
            "progress": progress,
            "message": message,
        }),
    );
}

// ────────────────────────────────────────────────── Video Info ──────────────────────────────────────────────────

#[tauri::command]
pub async fn get_video_info(_app: AppHandle, url: String) -> Result<serde_json::Value, String> {
    // Validate URL for security
    validate_url(&url)?;

    // On Android, fetching video info requires running yt-dlp which can only work via Termux.
    // For quality selection, we use Termux background check to get JSON output.
    #[cfg(target_os = "android")]
    {
        // Embedded yt-dlp (no Termux) when available.
        if crate::android_ytdl::is_ready(&_app).await {
            let info = download::video_info_for(&_app, &url)
                .await
                .map_err(|e| e.to_string())?;
            return serde_json::to_value(&info).map_err(|e| e.to_string());
        }
        let (installed, has_perm) = crate::android_bridge::termux_info();
        if !installed || !has_perm {
            return Err(
                "Video info requires Termux. Please complete Android setup first.".to_string(),
            );
        }

        let check_dir = crate::tool_install_commands::get_shared_check_dir();
        let output_file = format!("{}/video_info_{}.json", check_dir, uuid::Uuid::new_v4());
        let _ = std::fs::remove_file(&output_file);

        // Run yt-dlp -j URL in Termux background
        let command = format!("yt-dlp --no-warnings -J {}", shell_escape_url(&url));
        log::info!("[get_video_info] Sending to Termux: {} → {}", command, output_file);
        match crate::android_bridge::run_termux_check(&command, &output_file) {
            Ok(true) => {
                // Poll for result (Termux runs async)
                for i in 0..60 {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if let Ok(content) = std::fs::read_to_string(&output_file) {
                        let trimmed = content.trim();
                        if !trimmed.is_empty() {
                            let _ = std::fs::remove_file(&output_file);
                            // Try to parse as JSON
                            if trimmed.starts_with('{') {
                                match serde_json::from_str::<serde_json::Value>(trimmed) {
                                    Ok(json) => {
                                        // Convert to our VideoInfo format
                                        let info = download::parse_video_info_json(&json)
                                            .map_err(|e| format!("Failed to parse video info: {}", e))?;
                                        return serde_json::to_value(&info)
                                            .map_err(|e| e.to_string());
                                    }
                                    Err(e) => {
                                        log::warn!("[get_video_info] Invalid JSON from Termux: {}", e);
                                        return Err(format!(
                                            "yt-dlp returned invalid JSON: {}",
                                            &trimmed[..trimmed.len().min(200)]
                                        ));
                                    }
                                }
                            } else {
                                // Error message from yt-dlp
                                return Err(format!("yt-dlp error: {}", trimmed));
                            }
                        }
                    }
                    // Log progress every 5 seconds
                    if i > 0 && i % 10 == 0 {
                        log::info!("[get_video_info] Still waiting for Termux response... {}s", i / 2);
                    }
                }
                let _ = std::fs::remove_file(&output_file);
                return Err("Timed out waiting for video info from Termux (30s)".to_string());
            }
            Ok(false) => {
                return Err("Failed to send command to Termux. Is it running?".to_string());
            }
            Err(e) => {
                return Err(format!("Termux bridge error: {}", e));
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        let ytdlp = download::get_ytdlp_path(&_app);
        let info = download::fetch_video_info(&ytdlp, &url, &crate::cookies::cookie_args_for(&_app))
            .await
            .map_err(|e| e.to_string())?;
        serde_json::to_value(&info).map_err(|e| e.to_string())
    }
}

// â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ Downloads â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tauri::command]
#[allow(unreachable_code)]
#[allow(unused_variables)]
#[allow(clippy::too_many_arguments)] // Tauri command: each arg is an IPC field
pub async fn start_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    url: String,
    format_id: Option<String>,
    format_label: Option<String>,
    // Already known from the quality dialog: skips a second yt-dlp metadata run.
    title: Option<String>,
    thumbnail: Option<String>,
    // Optional "start-end" range to download only part of the video.
    section: Option<String>,
    // Live stream / premiere: "from_start", "now" or "wait" (premiere).
    live: Option<String>,
    live_chat: Option<bool>,
    split_minutes: Option<u32>,
) -> Result<String, String> {
    // Validate URL for security
    validate_url(&url)?;

    // ── Android: delegate to Termux ──────────────────────────────────────────
    // On Android, bundled Linux ARM64 binaries can't run due to ELF interpreter
    // mismatch (Android uses /system/bin/linker64, not /lib/ld-linux-aarch64.so.1).
    // Direct cross-app binary access is also blocked by SELinux.
    // The only working approach is Termux RUN_COMMAND Intent.
    #[cfg(target_os = "android")]
    if !crate::android_ytdl::is_ready(&app).await {
        // Fallback: delegate to Termux (embedded yt-dlp failed to initialize).
        let (installed, has_perm) = crate::android_bridge::termux_info();
        if !installed {
            return Err(
                "On Android, downloads require Termux (F-Droid version). \
                 Please install Termux and complete the setup."
                    .to_string(),
            );
        }
        if !has_perm {
            return Err(
                "Termux RUN_COMMAND permission not granted. \
                 In Termux, run: echo 'allow-external-apps=true' >> ~/.termux/termux.properties \
                 Then restart Termux completely."
                    .to_string(),
            );
        }

        // Use shared storage dir (Termux can access shared storage)
        let output_dir = {
            let db_lock = db.lock().map_err(|e| e.to_string())?;
            db_lock
                .get_setting("download_path")
                .map_err(|e| e.to_string())?
                .unwrap_or_else(|| download::android_shared_download_dir())
        };

        let termux_output = if output_dir.starts_with("/data/data/")
            || output_dir.starts_with("/data/user/")
        {
            download::android_shared_download_dir()
        } else {
            output_dir
        };

        let format = format_id
            .clone()
            .unwrap_or_else(|| "bestvideo+bestaudio/best".to_string());

        let extra_args = {
            let db_lock = db.lock().map_err(|e| e.to_string())?;
            let flags_str = db_lock
                .get_setting("ytdlp_flags")
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            if flags_str.is_empty() {
                vec![]
            } else {
                let raw: Vec<String> =
                    flags_str.split_whitespace().map(String::from).collect();
                sanitize_ytdlp_flags(&raw)
            }
        };

        // Generate ID before launching so we can pass it to Termux for sentinel file
        let id = uuid::Uuid::new_v4().to_string();

        match crate::android_bridge::run_termux_download(
            &url,
            &termux_output,
            &format,
            &extra_args,
            &id,
        ) {
            Ok(true) => {
                log::info!("[start_download] Android: launched via Termux for {}", url);
                {
                    let db_lock = db.lock().map_err(|e| e.to_string())?;
                    let title = format!("Termux: {}", url.chars().take(60).collect::<String>());
                    let _ = db_lock.insert_download(&id, &url, &title, "");
                    let _ = db_lock.update_download_status(&id, "downloading");
                }

                // Spawn background poller to detect Termux download completion
                let app_clone = app.clone();
                let db_ref = db.inner().clone();
                let poll_id = id.clone();
                let poll_output_dir = termux_output.clone();
                tokio::spawn(async move {
                    poll_termux_download_status(
                        &app_clone,
                        &db_ref,
                        &poll_id,
                        &poll_output_dir,
                    ).await;
                });

                return Ok(id);
            }
            Ok(false) => {
                return Err(
                    "Failed to send download command to Termux. \
                     Make sure Termux is running and has external apps enabled."
                        .to_string(),
                );
            }
            Err(e) => {
                return Err(format!("Termux bridge error: {}", e));
            }
        }
    }

    // ── Desktop / non-Android path ───────────────────────────────────────────
    // The row is created immediately (title = URL) so the UI reacts instantly;
    // metadata is fetched in the background and pushed via `download-updated`.
    let id = uuid::Uuid::new_v4().to_string();
    let format_key = format_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();

    let section = match section.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => Some(download::parse_section(s)?),
        None => None,
    };
    let known_title = title.filter(|t| !t.trim().is_empty());
    let known_thumbnail = thumbnail.filter(|t| !t.trim().is_empty());

    let auto_start = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        if section.is_none() {
            if let Some(status) = db_lock
                .download_exists_by_url(&url, &format_key)
                .map_err(|e| e.to_string())?
            {
                return Err(format!("This video with the same quality is already {}", status));
            }
        }
        db_lock
            .insert_download(
                &id,
                &url,
                known_title.as_deref().unwrap_or(&url),
                known_thumbnail.as_deref().unwrap_or(""),
            )
            .map_err(|e| e.to_string())?;
        let label = format_label
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| quality_label(&format_key));
        db_lock
            .update_download_format(&id, &format_key, &label)
            .map_err(|e| e.to_string())?;
        let live = live.as_deref().unwrap_or("");
        let opts = download::DownloadOptions {
            section: section.clone(),
            // A premiere is recorded from its start once it begins.
            live_from_start: matches!(live, "from_start" | "wait"),
            wait_for_video: live == "wait",
            live_chat: !live.is_empty() && live_chat.unwrap_or(false),
            split_minutes: split_minutes.filter(|m| !live.is_empty() && (10..=24 * 60).contains(m)),
            ..Default::default()
        };
        if opts != download::DownloadOptions::default() {
            db_lock
                .update_download_options(&id, &opts.to_json())
                .map_err(|e| e.to_string())?;
        }
        db_lock
            .get_setting("auto_start_download")
            .ok()
            .flatten()
            .map(|v| v != "false")
            .unwrap_or(true)
    };

    // Background metadata fetch (title + thumbnail) — only when not provided.
    if known_title.is_none() {
        let app_meta = app.clone();
        let db_meta = db.inner().clone();
        let id_meta = id.clone();
        let url_meta = url.clone();
        tokio::spawn(async move {
            match download::video_info_for(&app_meta, &url_meta).await {
                Ok(info) => {
                    if let Ok(db_lock) = db_meta.lock() {
                        let _ = db_lock.update_download_metadata(&id_meta, &info.title, &info.thumbnail);
                    }
                    let _ = app_meta.emit(
                        "download-updated",
                        serde_json::json!({
                            "id": id_meta,
                            "title": info.title,
                            "thumbnail": info.thumbnail,
                        }),
                    );
                }
                Err(e) => log::warn!("[start_download] metadata fetch failed for {}: {}", url_meta, e),
            }
        });
    }

    if auto_start {
        let fmt = if format_key.is_empty() { None } else { Some(format_key) };
        enqueue_download(app, db.inner().clone(), dl.inner().clone(), id.clone(), url, fmt).await?;
    } else {
        set_status_and_emit(&app, db.inner(), &id, "paused");
    }

    Ok(id)
}

/// Queue a feed item for download (used by RSS auto-download).
/// Returns `Ok(false)` when it was skipped as a duplicate.
/// Turns "record live streams" on or off for an RSS channel.
#[tauri::command]
pub fn set_feed_watch_live(
    db: State<'_, Arc<Mutex<Database>>>,
    id: String,
    on: bool,
) -> Result<(), String> {
    db.lock()
        .map_err(|e| e.to_string())?
        .set_feed_watch_live(&id, on)
        .map_err(|e| e.to_string())
}

pub async fn queue_feed_item(app: &AppHandle, item: &rss::RssItem) -> Result<bool, String> {
    validate_url(&item.url)?;
    let db = app.state::<Arc<Mutex<Database>>>().inner().clone();
    let dl = app
        .state::<Arc<tokio::sync::Mutex<DownloadManager>>>()
        .inner()
        .clone();
    let id = uuid::Uuid::new_v4().to_string();
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        if db_lock
            .download_exists_by_url(&item.url, "")
            .map_err(|e| e.to_string())?
            .is_some()
            || (db_lock.skip_downloaded() && db_lock.archive_contains(&item.url))
        {
            let _ = db_lock.update_feed_item_downloaded(&item.id, true);
            return Ok(false);
        }
        db_lock
            .insert_download_with_source(&id, &item.url, &item.title, &item.thumbnail, "rss")
            .map_err(|e| e.to_string())?;
        let _ = db_lock.update_feed_item_downloaded(&item.id, true);
    }
    enqueue_download(app.clone(), db, dl, id, item.url.clone(), None).await?;
    Ok(true)
}

/// Human-friendly label for a stored format id.
fn quality_label(format_key: &str) -> String {
    match format_key.to_lowercase().as_str() {
        "" => String::new(),
        "best" => "Best".to_string(),
        "4k" | "2160p" | "2160" => "4K".to_string(),
        "audio" | "bestaudio" => "Audio".to_string(),
        k if k.ends_with('p') && k[..k.len() - 1].parse::<u32>().is_ok() => k.to_string(),
        _ => String::new(),
    }
}

/// Update a download's status in the DB and broadcast it to every open view.
fn set_status_and_emit(app: &AppHandle, db: &Arc<Mutex<Database>>, id: &str, status: &str) {
    if let Ok(db_lock) = db.lock() {
        let _ = db_lock.update_download_status(id, status);
    }
    let _ = app.emit("download-status", serde_json::json!({ "id": id, "status": status }));
}

/// Settings that shape every yt-dlp run, read when the job actually starts.
struct DownloadSettings {
    download_dir: String,
    extra_args: Vec<String>,
    default_quality: String,
    notifications: bool,
    /// "flat" | "channel"
    file_layout: String,
    /// Subtitle args (only applied to video downloads)
    subtitle_args: Vec<String>,
    /// Container, codec and audio choices
    format_prefs: download::FormatPrefs,
    /// Add `--embed-chapters` (not for a trimmed clip: the times would be wrong)
    embed_chapters: bool,
}

fn read_max_concurrent(db: &Arc<Mutex<Database>>) -> usize {
    db.lock()
        .ok()
        .and_then(|d| d.get_setting("max_concurrent_downloads").ok().flatten())
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(3)
}

fn read_download_settings(app: &AppHandle, db: &Arc<Mutex<Database>>) -> Result<DownloadSettings, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    let get = |key: &str| db_lock.get_setting(key).ok().flatten().unwrap_or_default();
    Ok(download_settings_from(&get, || default_download_dir(app)))
}

/// [`DownloadSettings`] from stored settings (`get` returns "" for a missing key).
/// No app or database needed, so tests can run the real thing.
fn download_settings_from(
    get: &dyn Fn(&str) -> String,
    default_dir: impl FnOnce() -> String,
) -> DownloadSettings {
    let download_dir = {
        let v = get("download_path");
        if v.trim().is_empty() { default_dir() } else { v }
    };

    // Speed. Comes first, so the user's own flags (added last) can override it.
    let mut extra_args: Vec<String> = Vec::new();
    let fragments = get("concurrent_fragments")
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=32).contains(n))
        .unwrap_or(DEFAULT_CONCURRENT_FRAGMENTS);
    // DASH/HLS fragments downloaded side by side
    extra_args.push("--concurrent-fragments".to_string());
    extra_args.push(fragments.to_string());

    if get("embed_thumbnail") != "false" {
        extra_args.push("--embed-thumbnail".to_string());
    }
    if get("embed_metadata") != "false" {
        extra_args.push("--embed-metadata".to_string());
    }
    extra_args.extend(crate::cookies::cookie_args(
        &get(crate::cookies::BROWSER_KEY),
        &get(crate::cookies::FILE_KEY),
    ));
    extra_args.extend(crate::cookies::network_args(
        &get(crate::cookies::PROXY_KEY),
        get(crate::cookies::IMPERSONATE_KEY) == "true",
    ));
    // speed_limit is stored in MB/s, 0 = unlimited
    if let Ok(limit) = get("speed_limit").trim().parse::<u32>() {
        if limit > 0 {
            extra_args.push("--limit-rate".to_string());
            extra_args.push(format!("{}M", limit));
        }
    }

    let default_quality = {
        let q = get("default_quality");
        if q.trim().is_empty() { "best".to_string() } else { q }
    };

    // SponsorBlock: "mark" adds chapters, "remove" cuts sponsor segments.
    let categories = sponsorblock_categories(&get("sponsorblock_categories"));
    match get("sponsorblock").as_str() {
        "mark" => {
            extra_args.push("--sponsorblock-mark".to_string());
            extra_args.push(categories.unwrap_or_else(|| "all".to_string()));
        }
        "remove" => {
            extra_args.push("--sponsorblock-remove".to_string());
            extra_args.push(categories.unwrap_or_else(|| SPONSORBLOCK_REMOVE_DEFAULT.to_string()));
        }
        _ => {}
    }

    let subtitle_args = subtitle_args(&get("subtitles"), &get("subtitle_langs"), get("subtitle_auto") != "false");

    // The user's own flags last: on the yt-dlp command line the last one wins.
    let flags = get("ytdlp_flags");
    if !flags.trim().is_empty() {
        let raw: Vec<String> = flags.split_whitespace().map(String::from).collect();
        extra_args.extend(sanitize_ytdlp_flags(&raw));
    }

    let file_layout = match get("file_layout").as_str() {
        "channel" => "channel".to_string(),
        _ => "flat".to_string(),
    };

    DownloadSettings {
        download_dir,
        extra_args,
        default_quality,
        notifications: get("notifications") != "false",
        file_layout,
        subtitle_args,
        format_prefs: download::FormatPrefs::from_settings(get),
        embed_chapters: get("embed_chapters") != "false",
    }
}

/// yt-dlp format and extra arguments for one download: the settings plus the
/// choices stored with the row. Returns `(format_args, extra_args, audio_only)`.
fn job_args(
    settings: &DownloadSettings,
    format_id: Option<&str>,
    opts: &download::DownloadOptions,
) -> (Vec<String>, Vec<String>, bool) {
    let (format_args, audio_only) =
        download::resolve_format_args_with(format_id, &settings.default_quality, &settings.format_prefs);
    let mut extra_args = settings.extra_args.clone();
    if !download::can_embed_thumbnail(format_id, &settings.default_quality)
        || !settings.format_prefs.can_hold_cover(audio_only)
    {
        extra_args.retain(|a| a != "--embed-thumbnail");
    }
    // yt-dlp does not cut subtitles for a clip: they would run out of sync
    if !audio_only && opts.section.is_none() {
        extra_args.extend(settings.subtitle_args.iter().cloned());
    }
    extra_args.extend(opts.live_args());
    if let Some(section) = opts.section.as_deref() {
        extra_args.push("--download-sections".to_string());
        extra_args.push(format!("*{}", section));
        // Cut exactly at the requested times instead of the nearest keyframe.
        extra_args.push("--force-keyframes-at-cuts".to_string());
    }
    // Chapter times are for the whole video, so a clip gets none. Explicit,
    // because --embed-metadata adds chapters too when nothing is said.
    extra_args.push(if settings.embed_chapters && opts.section.is_none() {
        "--embed-chapters".to_string()
    } else {
        "--no-embed-chapters".to_string()
    });
    (format_args, extra_args, audio_only)
}

/// Parallel DASH/HLS fragments when the user has not chosen (yt-dlp's own default is 1).
const DEFAULT_CONCURRENT_FRAGMENTS: u32 = 8;

/// What "cut out" removes when no categories are picked.
const SPONSORBLOCK_REMOVE_DEFAULT: &str = "sponsor,selfpromo,interaction";

/// SponsorBlock categories yt-dlp knows.
const SPONSORBLOCK_CATEGORIES: &[&str] = &[
    "sponsor", "intro", "outro", "selfpromo", "preview", "filler", "interaction", "music_offtopic", "hook",
];

/// The stored comma list, keeping only known categories. `None` when empty.
fn sponsorblock_categories(raw: &str) -> Option<String> {
    let picked: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|c| SPONSORBLOCK_CATEGORIES.contains(c))
        .collect();
    (!picked.is_empty()).then(|| picked.join(","))
}

/// Subtitle arguments: `embed` puts them inside the video, `files` saves
/// `.srt` files next to it. `auto` also takes the site's automatic captions.
fn subtitle_args(mode: &str, langs: &str, auto: bool) -> Vec<String> {
    if !matches!(mode, "embed" | "files") {
        return Vec::new();
    }
    // allow only language-code characters
    let langs: String = langs
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '.' | '*'))
        .collect();
    let langs = if langs.is_empty() { "en.*,ru.*".to_string() } else { langs };
    // A subtitle that fails to download (rate limit, dropped connection) is
    // only a warning then, not a failed download; a failed video still exits 1
    let mut args = vec!["--ignore-errors".to_string(), "--write-subs".to_string()];
    if auto {
        args.push("--write-auto-subs".to_string());
    }
    args.push("--sub-langs".to_string());
    args.push(langs);
    if mode == "embed" {
        args.push("--embed-subs".to_string());
        // Without this yt-dlp keeps the .vtt files next to the video
        // (because of --write-subs, needed for the subtitles people wrote)
        args.push("--compat-options".to_string());
        args.push("no-keep-subs".to_string());
    } else {
        args.push("--convert-subs".to_string());
        args.push("srt".to_string());
    }
    args
}

/// Register a download and run it in the background once a slot is free
/// (respects the `max_concurrent_downloads` setting).
pub async fn enqueue_download(
    app: AppHandle,
    db: Arc<Mutex<Database>>,
    dl: Arc<tokio::sync::Mutex<DownloadManager>>,
    id: String,
    url: String,
    format_id: Option<String>,
) -> Result<(), String> {
    validate_url(&url)?;

    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    {
        let mut dm = dl.lock().await;
        if dm.active.contains_key(&id) {
            // Already queued or running — nothing to do.
            return Ok(());
        }
        dm.active.insert(
            id.clone(),
            download::ActiveDownload {
                id: id.clone(),
                url: url.clone(),
                status: "queued".to_string(),
                cancel_token: cancel_tx,
                progress: 0.0,
            },
        );
    }
    set_status_and_emit(&app, &db, &id, "queued");

    tokio::spawn(run_download_job(app, db, dl, id, url, format_id, cancel_rx));
    Ok(())
}

/// Kept for callers that still use the old name (playlist downloads, resume).
pub async fn start_download_existing(
    app: AppHandle,
    db: Arc<Mutex<Database>>,
    dl: Arc<tokio::sync::Mutex<DownloadManager>>,
    id: String,
    url: String,
    format_id: Option<String>,
) -> Result<(), String> {
    enqueue_download(app, db, dl, id, url, format_id).await
}

async fn run_download_job(
    app: AppHandle,
    db: Arc<Mutex<Database>>,
    dl: Arc<tokio::sync::Mutex<DownloadManager>>,
    id: String,
    url: String,
    format_id: Option<String>,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
) {
    // 1) Wait for a free slot (or for the user to pause/cancel while queued).
    loop {
        if *cancel_rx.borrow() {
            dl.lock().await.active.remove(&id);
            emit_current_status(&app, &db, &id);
            return;
        }
        let max = read_max_concurrent(&db);
        let wait = {
            let mut dm = dl.lock().await;
            dm.try_acquire_slot(max).err()
        };
        match wait {
            None => break,
            Some(notify) => {
                tokio::select! {
                    _ = notify.notified() => {}
                    // Safety net against a missed wake-up and for setting changes.
                    _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
                    _ = download::wait_until_cancelled(cancel_rx.clone()) => {}
                }
            }
        }
    }

    // Paused/cancelled in the instant between acquiring the slot and starting.
    if *cancel_rx.borrow() {
        let mut dm = dl.lock().await;
        dm.active.remove(&id);
        dm.release_slot();
        drop(dm);
        emit_current_status(&app, &db, &id);
        return;
    }

    let finish = |dl: Arc<tokio::sync::Mutex<DownloadManager>>, id: String| async move {
        let mut dm = dl.lock().await;
        dm.active.remove(&id);
        dm.release_slot();
    };

    let settings = match read_download_settings(&app, &db) {
        Ok(s) => s,
        Err(e) => {
            finish(dl, id.clone()).await;
            report_download_error(&app, &db, &id, &e);
            return;
        }
    };

    if let Err(e) = std::fs::create_dir_all(&settings.download_dir) {
        finish(dl, id.clone()).await;
        report_download_error(
            &app,
            &db,
            &id,
            &format!("Cannot create download folder '{}': {}", settings.download_dir, e),
        );
        return;
    }

    dl.lock().await.set_status(&id, "downloading");
    set_status_and_emit(&app, &db, &id, "downloading");

    // Forward progress to the UI (throttled) and persist it (even more throttled).
    let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel::<DownloadProgress>(64);
    {
        let app_p = app.clone();
        let db_p = db.clone();
        tokio::spawn(async move {
            let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
            let mut last_db = last_emit;
            let mut last_status = String::from("downloading");
            while let Some(progress) = progress_rx.recv().await {
                let status_changed = progress.status != last_status;
                let now = std::time::Instant::now();
                if status_changed || now.duration_since(last_emit).as_millis() >= 200 {
                    let _ = app_p.emit("download-progress", &progress);
                    last_emit = now;
                    {
                        let dl_state = app_p.state::<Arc<tokio::sync::Mutex<DownloadManager>>>();
                        let mut dm = dl_state.lock().await;
                        dm.set_progress(&progress.id, progress.progress);
                        if status_changed {
                            dm.set_status(&progress.id, &progress.status);
                        }
                    }
                    crate::desktop_shell::refresh_progress(&app_p).await;
                }
                if status_changed || now.duration_since(last_db).as_millis() >= 1000 {
                    if let Ok(db_lock) = db_p.lock() {
                        let _ = db_lock.update_download_progress(
                            &progress.id,
                            progress.progress,
                            &progress.speed,
                            &progress.eta,
                        );
                        if status_changed {
                            let _ = db_lock.update_download_status(&progress.id, &progress.status);
                        }
                    }
                    last_db = now;
                }
                last_status = progress.status;
            }
        });
    }

    let ytdlp = download::get_ytdlp_path(&app);
    let ffmpeg = download::get_ffmpeg_path(&app);
    // Per-download options saved with the row (trim range, playlist folder).
    let opts = db
        .lock()
        .ok()
        .and_then(|d| d.get_download_core(&id).ok().flatten())
        .map(|core| download::DownloadOptions::from_json(&core.options))
        .unwrap_or_default();
    let (format_args, extra_args, _audio_only) = job_args(&settings, format_id.as_deref(), &opts);
    if opts.wait_for_video {
        let _ = progress_tx
            .send(DownloadProgress {
                id: id.clone(),
                progress: 0.0,
                speed: String::new(),
                eta: String::new(),
                status: "waiting".to_string(),
            })
            .await;
    }

    let file_suffix =
        download::quality_file_suffix(format_id.as_deref(), &settings.default_quality);
    let output_template = download::build_output_template(
        &settings.download_dir,
        &settings.file_layout,
        &opts,
        &file_suffix,
    );
    let job = DownloadJob {
        app: &app,
        id: &id,
        url: &url,
        ytdlp: &ytdlp,
        ffmpeg: &ffmpeg,
        output_template: &output_template,
        format_args: &format_args,
        extra_args: &extra_args,
        #[cfg(target_os = "android")]
        file_layout: &settings.file_layout,
        #[cfg(target_os = "android")]
        download_dir: &settings.download_dir,
        #[cfg(target_os = "android")]
        opts: &opts,
        #[cfg(target_os = "android")]
        file_suffix: &file_suffix,
    };

    // The chat is recorded by its own yt-dlp while the video records.
    #[cfg(not(target_os = "android"))]
    let chat = opts
        .live_chat
        .then(|| crate::live_watch::spawn_live_chat(&app, &ytdlp, &output_template, &url))
        .flatten();

    // A dropped connection (Wi-Fi gone, laptop asleep) fails yt-dlp with a
    // network error. Wait until the network is back and continue: --continue
    // keeps the partial file, so nothing is downloaded twice.
    let result = download::run_with_network_retries(
        || job.run_once(progress_tx.clone(), cancel_rx.clone()),
        |n| download::wait_for_network(n, cancel_rx.clone()),
        |event| {
            let (dl, id, tx) = (dl.clone(), id.clone(), progress_tx.clone());
            async move {
                let status = match event {
                    download::RetryEvent::Waiting(n) => {
                        log::info!("[download] {}: network error, waiting to retry ({})", id, n);
                        "retrying"
                    }
                    download::RetryEvent::Resumed => "downloading",
                };
                let progress = dl.lock().await.active.get(&id).map(|a| a.progress).unwrap_or(0.0);
                let _ = tx
                    .send(DownloadProgress {
                        id,
                        progress,
                        speed: String::new(),
                        eta: String::new(),
                        status: status.to_string(),
                    })
                    .await;
            }
        },
    )
    .await;
    #[cfg(not(target_os = "android"))]
    crate::live_watch::finish_live_chat(chat).await;

    // A long recording can be cut into parts once it is complete.
    let result = match (result, opts.split_minutes) {
        (Ok(path), Some(minutes)) if std::path::Path::new(&path).is_file() => {
            let _ = progress_tx
                .send(DownloadProgress {
                    id: id.clone(),
                    progress: 100.0,
                    speed: String::new(),
                    eta: String::new(),
                    status: "merging".to_string(),
                })
                .await;
            match crate::live_watch::split_recording(&app, std::path::Path::new(&path), minutes).await {
                Ok(first) => Ok(first.to_string_lossy().to_string()),
                Err(e) => {
                    log::warn!("[live] {}: could not split the recording: {}", id, e);
                    Ok(path)
                }
            }
        }
        (other, _) => other,
    };
    drop(progress_tx);

    finish(dl, id.clone()).await;
    crate::desktop_shell::refresh_progress(&app).await;

    match result {
        Ok(file_path) => {
            // run_download falls back to the id when yt-dlp printed no path.
            let file_path = if file_path == id { String::new() } else { file_path };
            let file_size = if file_path.is_empty() {
                0
            } else {
                std::fs::metadata(&file_path).map(|m| m.len() as i64).unwrap_or(0)
            };
            let title = if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_download_complete(&id, &file_path, file_size);
                db_lock.get_download_core(&id).ok().flatten().map(|r| r.title)
            } else {
                None
            };
            let _ = app.emit(
                "download-complete",
                serde_json::json!({ "id": id, "outputPath": file_path, "fileSize": file_size }),
            );
            if settings.notifications {
                notify_desktop(&app, &crate::shell_strings::get("shell.downloadComplete"), title.as_deref().unwrap_or(""));
            }
        }
        Err(crate::error::AppError::Cancelled) => {
            // Paused / cancelled / deleted on purpose: the command that stopped it
            // already wrote the status — just broadcast it, never report an error.
            emit_current_status(&app, &db, &id);
        }
        Err(e) => {
            report_download_error(&app, &db, &id, &e.to_string());
            if settings.notifications {
                notify_desktop(&app, &crate::shell_strings::get("shell.downloadFailed"), &e.to_string());
            }
        }
    }
}

/// Everything one yt-dlp run needs; `run_once` may be called again after a
/// network error.
struct DownloadJob<'a> {
    app: &'a AppHandle,
    id: &'a str,
    url: &'a str,
    ytdlp: &'a str,
    ffmpeg: &'a str,
    output_template: &'a str,
    format_args: &'a [String],
    extra_args: &'a [String],
    #[cfg(target_os = "android")]
    file_layout: &'a str,
    #[cfg(target_os = "android")]
    download_dir: &'a str,
    #[cfg(target_os = "android")]
    opts: &'a download::DownloadOptions,
    #[cfg(target_os = "android")]
    file_suffix: &'a str,
}

impl DownloadJob<'_> {
    async fn run_once(
        &self,
        progress_tx: tokio::sync::mpsc::Sender<DownloadProgress>,
        cancel_rx: tokio::sync::watch::Receiver<bool>,
    ) -> crate::error::AppResult<String> {
        #[cfg(target_os = "android")]
        if crate::android_ytdl::is_ready(self.app).await {
            // Default folder: download privately, then publish through MediaStore
            // (no "all files" permission). A custom folder is written directly.
            let staging = (self.download_dir == download::android_shared_download_dir())
                .then(|| crate::android_ytdl::staging_dir(self.app))
                .flatten();
            let template = match &staging {
                Some(dir) => download::build_output_template(dir, self.file_layout, self.opts, self.file_suffix),
                None => self.output_template.to_string(),
            };
            let res = crate::android_ytdl::run_download(
                self.app,
                self.url,
                &template,
                self.format_args,
                self.extra_args,
                progress_tx,
                cancel_rx,
                self.id.to_string(),
            )
            .await;
            return match (res, staging) {
                (Ok(path), Some(root)) if path != self.id => {
                    Ok(crate::android_ytdl::publish(self.app, &path, &root).await)
                }
                (other, _) => other,
            };
        }
        let _ = self.app;
        download::run_download(
            self.ytdlp,
            self.ffmpeg,
            self.url,
            self.output_template,
            self.format_args,
            self.extra_args,
            progress_tx,
            cancel_rx,
            self.id.to_string(),
        )
        .await
    }
}

fn emit_current_status(app: &AppHandle, db: &Arc<Mutex<Database>>, id: &str) {
    let status = db
        .lock()
        .ok()
        .and_then(|d| d.get_download_status(id))
        .unwrap_or_else(|| "cancelled".to_string());
    let _ = app.emit("download-status", serde_json::json!({ "id": id, "status": status }));
}

fn report_download_error(app: &AppHandle, db: &Arc<Mutex<Database>>, id: &str, error: &str) {
    if let Ok(db_lock) = db.lock() {
        let _ = db_lock.update_download_error(id, error);
    }
    let code = download::classify_download_error(error);
    let _ = app.emit(
        "download-error",
        serde_json::json!({ "id": id, "error": error, "code": code }),
    );
}

#[allow(unused_variables)]
fn notify_desktop(app: &AppHandle, title: &str, body: &str) {
    #[cfg(desktop)]
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

/// Stop a running/queued job. The DB status is written FIRST so the job,
/// when it observes the cancellation, broadcasts the right final state.
async fn stop_download(
    app: &AppHandle,
    db: &Arc<Mutex<Database>>,
    dl: &Arc<tokio::sync::Mutex<DownloadManager>>,
    id: &str,
    new_status: &str,
) -> Result<(), String> {
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock
            .update_download_status(id, new_status)
            .map_err(|e| e.to_string())?;
    }
    let was_active = {
        let dm = dl.lock().await;
        match dm.active.get(id) {
            Some(active) => {
                let _ = active.cancel_token.send(true);
                true
            }
            None => false,
        }
    };
    if !was_active {
        let _ = app.emit("download-status", serde_json::json!({ "id": id, "status": new_status }));
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    id: String,
) -> Result<(), String> {
    // yt-dlp is started with --continue, so the partial file is resumable.
    stop_download(&app, db.inner(), dl.inner(), &id, "paused").await
}

#[tauri::command]
pub async fn resume_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    id: String,
) -> Result<(), String> {
    let (url, format_id) = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let core = db_lock
            .get_download_core(&id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Download not found".to_string())?;
        let fmt = if core.format_id.is_empty() { None } else { Some(core.format_id) };
        (core.url, fmt)
    };
    // Reuse the same download ID instead of creating a duplicate
    enqueue_download(app, db.inner().clone(), dl.inner().clone(), id, url, format_id).await
}

#[tauri::command]
pub async fn cancel_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    id: String,
) -> Result<(), String> {
    stop_download(&app, db.inner(), dl.inner(), &id, "cancelled").await
}

#[tauri::command]
pub async fn retry_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    id: String,
    format_id: Option<String>,
) -> Result<(), String> {
    // Optionally switch quality (e.g. "best" after "Requested format is not available").
    if let Some(fmt) = format_id.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock
            .update_download_format(&id, fmt, &quality_label(fmt))
            .map_err(|e| e.to_string())?;
    }
    resume_download(app, db, dl, id).await
}

fn extract_path_from_ytdlp_log_line(value: &str) -> String {
    let trimmed = value.trim();

    if let Some(idx) = trimmed.find(" Merging formats into ") {
        let maybe = trimmed[idx + " Merging formats into ".len()..].trim();
        if let Some(stripped) = maybe.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return stripped.to_string();
        }
        return maybe.to_string();
    }

    if let Some(idx) = trimmed.find(" Destination: ") {
        return trimmed[idx + " Destination: ".len()..].trim().to_string();
    }

    if let Some(idx) = trimmed.find(" has already been downloaded") {
        let maybe = trimmed[..idx].trim();
        let maybe = maybe.strip_prefix("[download]").unwrap_or(maybe).trim();
        if !maybe.is_empty() {
            return maybe.to_string();
        }
    }

    if let Some(stripped) = trimmed.strip_prefix("Merging formats into ") {
        let stripped = stripped.trim();
        if let Some(inner) = stripped
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
        {
            return inner.to_string();
        }
        return stripped.to_string();
    }

    if let Some(stripped) = trimmed.strip_prefix("Destination: ") {
        return stripped.trim().to_string();
    }

    trimmed.to_string()
}

fn normalize_user_path(raw_path: &str) -> String {
    let mut normalized = extract_path_from_ytdlp_log_line(raw_path)
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string();

    if let Some(rest) = normalized.strip_prefix("file:///") {
        #[cfg(target_os = "windows")]
        {
            normalized = rest.replace('/', "\\");
        }
        #[cfg(not(target_os = "windows"))]
        {
            normalized = format!("/{}", rest);
        }
    } else if let Some(rest) = normalized.strip_prefix("file://") {
        normalized = rest.to_string();
    }

    normalized
}

/// Sanitize filename the same way yt-dlp does on Windows
/// Replaces problematic characters that Windows doesn't allow in filenames
fn sanitize_filename_for_windows(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            // Fullwidth problematic chars (common in Asian filenames)
            '｜' | '？' | '：' | '＊' | '＜' | '＞' | '＂' | '／' | '＼' => '_',
            // Standard problematic chars
            '|' | '?' | ':' | '*' | '<' | '>' | '"' | '/' | '\\' => '_',
            // Other special cases
            '\u{202E}' | '\u{202D}' => '_', // Right-to-left override
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Resolve the file recorded for a download WITHOUT fuzzy matching.
/// Only the exact path, or the same name with yt-dlp's Windows-safe character
/// substitutions in the same folder, is accepted — deleting user files must
/// never be based on "similar looking" names.
fn resolve_recorded_file(recorded: &str) -> Option<std::path::PathBuf> {
    let normalized = normalize_user_path(recorded);
    if normalized.trim().is_empty() {
        return None;
    }
    let path = std::path::PathBuf::from(&normalized);
    if path.is_file() {
        return Some(path);
    }
    let parent = path.parent()?;
    let name = path.file_name()?.to_str()?;
    let sanitized = sanitize_filename_for_windows(name);
    if sanitized != name {
        let candidate = parent.join(&sanitized);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Removes a download from the history. Returns `true` when a file was deleted
/// from disk. A missing file is not an error: the history entry is still removed.
#[tauri::command]
pub async fn delete_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    id: String,
    delete_file: bool,
) -> Result<bool, String> {
    // Stop the process first so the file is not locked / recreated.
    let was_active = {
        let dm = dl.lock().await;
        if let Some(active) = dm.active.get(&id) {
            let _ = active.cancel_token.send(true);
            true
        } else {
            false
        }
    };
    if was_active {
        // Give yt-dlp a moment to exit and release file handles (Windows).
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }

    let recorded_path = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock
            .get_download_core(&id)
            .map_err(|e| e.to_string())?
            .map(|r| r.file_path)
            .unwrap_or_default()
    };

    let mut deleted = false;
    if delete_file && !recorded_path.trim().is_empty() {
        if let Some(file) = resolve_recorded_file(&recorded_path) {
            std::fs::remove_file(&file)
                .map_err(|e| format!("Failed to delete file '{}': {}", file.display(), e))?;
            log::info!("[delete_download] File deleted: {}", file.display());
            deleted = true;
        } else {
            log::warn!("[delete_download] File not found on disk, removing entry only: {}", recorded_path);
        }
    }

    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock.delete_download(&id).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("download-removed", serde_json::json!({ "id": id }));
    Ok(deleted)
}

#[tauri::command]
pub async fn get_downloads(
    db: State<'_, Arc<Mutex<Database>>>,
) -> Result<Vec<serde_json::Value>, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.get_downloads().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_downloads(
    db: State<'_, Arc<Mutex<Database>>>,
    format: String,
) -> Result<String, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    let downloads = db_lock.get_downloads().map_err(|e| e.to_string())?;

    match format.as_str() {
        "json" => {
            serde_json::to_string_pretty(&downloads).map_err(|e| e.to_string())
        }
        "csv" => {
            let mut csv = String::from("id,title,url,status,format,created_at,updated_at\n");
            for d in downloads {
                let id = d["id"].as_str().unwrap_or("");
                let title = d["title"].as_str().unwrap_or("");
                let url = d["url"].as_str().unwrap_or("");
                let status = d["status"].as_str().unwrap_or("");
                let format_label = d["formatLabel"].as_str().unwrap_or("");
                let created_at = d["createdAt"].as_str().unwrap_or("");
                let updated_at = d["updatedAt"].as_str().unwrap_or("");
                // CSV quoting with injection protection: prefix dangerous
                // leading chars (=, +, -, @, \t, \r) that spreadsheet apps
                // interpret as formulas.
                let quote_field = |s: &str| -> String {
                    let escaped = s.replace('"', "\"\"");
                    let safe = if escaped.starts_with('=') || escaped.starts_with('+')
                        || escaped.starts_with('-') || escaped.starts_with('@')
                        || escaped.starts_with('\t') || escaped.starts_with('\r')
                    {
                        format!("'{}", escaped)
                    } else {
                        escaped
                    };
                    format!("\"{}\"" , safe)
                };
                csv.push_str(&format!(
                    "{},{},{},{},{},{},{}\n",
                    quote_field(id), quote_field(title), quote_field(url),
                    quote_field(status), quote_field(format_label),
                    quote_field(created_at), quote_field(updated_at)
                ));
            }
            Ok(csv)
        }
        _ => Err("Unsupported format. Use 'json' or 'csv'.".to_string()),
    }
}

// â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ Settings â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tauri::command]
pub async fn get_settings(db: State<'_, Arc<Mutex<Database>>>) -> Result<serde_json::Value, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.get_all_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_setting(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    scheduler: State<'_, Arc<tokio::sync::Mutex<crate::rss_scheduler::RssScheduler>>>,
    key: String,
    value: String,
) -> Result<(), String> {
    // Apply side effects first so a failure doesn't leave the DB out of sync.
    match key.as_str() {
        "auto_launch" => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri_plugin_autostart::ManagerExt;
                let launcher = app.autolaunch();
                let result = if value == "true" { launcher.enable() } else { launcher.disable() };
                result.map_err(|e| format!("Failed to update launch at startup: {}", e))?;
            }
        }
        "rss_check_interval" => {
            let minutes = value.trim().parse::<u64>().unwrap_or(60);
            scheduler.lock().await.set_interval(minutes).await;
        }
        _ => {}
    }
    let _ = &app;

    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock
        .save_setting(&key, &value)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn select_directory(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        return Err("Directory selection is not supported on mobile platforms".to_string());
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
    use tauri_plugin_dialog::DialogExt;
    let path = app
        .dialog()
        .file()
        .blocking_pick_folder();
    Ok(path.map(|p| p.to_string()))
    }
}

// â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€ RSS Feeds â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

#[tauri::command]
pub async fn get_feeds(
    db: State<'_, Arc<Mutex<Database>>>,
) -> Result<Vec<serde_json::Value>, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.get_feeds().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_feed(db: State<'_, Arc<Mutex<Database>>>, url: String) -> Result<String, String> {
    let feed_url = rss::normalize_feed_url(&url)
        .await
        .map_err(|e| e.to_string())?;

    // Fast path: avoid long blocking operations when adding feed.
    // We try to fetch title quickly, but fallback to URL if network is slow.
    let mut title = url.trim().to_string();
    if let Ok(Ok((fetched_title, _))) = tokio::time::timeout(
        std::time::Duration::from_secs(6),
        rss::fetch_feed_items(&feed_url),
    )
    .await
    {
        if !fetched_title.trim().is_empty() {
            title = fetched_title;
        }
    }

    let id = uuid::Uuid::new_v4().to_string();
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock
        .insert_feed(&id, &feed_url, &title, "")
        .map_err(|e| e.to_string())?;
    Ok(id)
}

#[tauri::command]
pub async fn remove_feed(db: State<'_, Arc<Mutex<Database>>>, id: String) -> Result<(), String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.delete_feed(&id).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn check_feed(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    id: String,
) -> Result<Vec<serde_json::Value>, String> {
    emit_rss_sync_progress(
        &app,
        &id,
        "fetching",
        0,
        0,
        Some("Preparing channel sync".to_string()),
    )
    .await;

    let (feed_url, existing_channel_name, existing_avatar) = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let feeds = db_lock.get_feeds().map_err(|e| e.to_string())?;
        let feed = feeds
            .iter()
            .find(|f| f["id"].as_str() == Some(&id))
            .ok_or_else(|| "Feed not found".to_string())?;

        (
            feed["url"]
                .as_str()
                .map(String::from)
                .ok_or_else(|| "Feed URL not found".to_string())?,
            feed["channelName"].as_str().unwrap_or_default().to_string(),
            feed["channelAvatar"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    };

    let normalized_url = rss::normalize_feed_url(&feed_url)
        .await
        .map_err(|e| e.to_string())?;

    if normalized_url != feed_url {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock
            .update_feed_url(&id, &normalized_url)
            .map_err(|e| e.to_string())?;
    }

    let (title, items) = rss::fetch_feed_items_extended(&app, &normalized_url)
        .await
        .map_err(|e| e.to_string())?;

    let total_items = items.len();
    emit_rss_sync_progress(
        &app,
        &id,
        "importing",
        0,
        total_items,
        Some(format!("Fetched {} items, starting batch import", total_items)),
    )
    .await;

    // Fetch channel avatar with fallback (before locking DB)
    let fetched_channel_avatar = rss::get_channel_avatar_with_fallback(&app, &normalized_url)
        .await
        .unwrap_or_default();
    let channel_avatar_to_store = if fetched_channel_avatar.trim().is_empty() {
        existing_avatar.clone()
    } else {
        fetched_channel_avatar
    };

    let channel_name_to_store = if title.trim().is_empty() {
        existing_channel_name.clone()
    } else {
        title.clone()
    };

    // Update last_checked and channel info in DB
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock
            .update_feed_last_checked(&id)
            .map_err(|e| e.to_string())?;
        
        // Update channel info while preserving existing values when network metadata is missing
        if !channel_name_to_store.is_empty() || !channel_avatar_to_store.is_empty() {
            db_lock
            .update_feed_channel_info(&id, &channel_name_to_store, &channel_avatar_to_store)
                .map_err(|e| e.to_string())?;
        }
    }

    // Save items to database in batches
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let feeds = db_lock.get_feeds().map_err(|e| e.to_string())?;
        let feed_exists = feeds.iter().any(|f| f["id"].as_str() == Some(&id));
        if !feed_exists {
            return Err(format!("Feed {} not found in database", id));
        }
    }

    let mut processed_count = 0usize;
    for chunk in items.chunks(RSS_SYNC_BATCH_SIZE) {
        {
            let db_lock = db.lock().map_err(|e| e.to_string())?;
            for item in chunk {
                let _ = db_lock.insert_feed_item(
                    &item.id,
                    &id,
                    &item.video_id,
                    &item.title,
                    &item.thumbnail,
                    &item.url,
                    &item.published_at,
                    &item.video_type,
                );
            }
        }

        processed_count += chunk.len();
        emit_rss_sync_progress(
            &app,
            &id,
            "importing",
            processed_count,
            total_items,
            Some(format!("Imported {} of {} items", processed_count, total_items)),
        )
        .await;

        tokio::task::yield_now().await;
    }

    let result: Vec<serde_json::Value> = items
        .iter()
        .map(|item| {
            serde_json::json!({
                "id": item.id,
                "title": item.title,
                "url": item.url,
                "thumbnail": item.thumbnail,
                "publishedAt": item.published_at,
                "status": if item.downloaded { "downloaded" } else { "not_queued" },
                "videoType": item.video_type,
            })
        })
        .collect();

    emit_rss_sync_progress(
        &app,
        &id,
        "completed",
        total_items,
        total_items,
        Some(format!("Channel synced: {} items", total_items)),
    )
    .await;

    Ok(result)
}


/// A link shared to YTDL from another app ("Share → YTDL"), consumed once.
#[tauri::command]
pub async fn take_shared_url(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        return Ok(crate::android_ytdl::take_shared_text(&app).await);
    }
    #[cfg(not(target_os = "android"))]
    {
        // Desktop: the newest ytdl:// link (see deeplink.rs).
        Ok(app.state::<crate::deeplink::PendingLink>().take())
    }
}

#[tauri::command]
pub fn get_platform() -> String {
    std::env::consts::OS.to_string()
}

#[tauri::command]
pub async fn open_external(url: String) -> Result<(), String> {
    // Only allow http/https URLs
    let trimmed = url.trim().to_lowercase();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Only http/https URLs are allowed".to_string());
    }

    // On Android, open::that() doesn't work — use Android Intent via JNI
    #[cfg(target_os = "android")]
    {
        return crate::android_bridge::open_url(url.trim())
            .and_then(|ok| {
                if ok { Ok(()) } else { Err("Android could not open URL".to_string()) }
            });
    }

    #[cfg(not(target_os = "android"))]
    {
        open::that(&url).map_err(|e| e.to_string())
    }
}

/// Files the OS would run rather than show (programs, scripts, shortcuts).
pub(crate) fn is_executable_like(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "exe" | "com" | "bat" | "cmd" | "msi" | "msix" | "appx" | "ps1" | "psm1" | "vbs" | "vbe"
            | "js" | "jse" | "wsf" | "wsh" | "hta" | "scr" | "pif" | "cpl" | "lnk" | "url" | "reg"
            | "jar" | "sh" | "bash" | "command" | "app" | "desktop" | "appimage" | "run" | "py"
            | "pkg" | "dmg" | "deb" | "rpm" | "apk"
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            return meta.is_file() && meta.permissions().mode() & 0o111 != 0;
        }
    }
    false
}

/// Opens a downloaded file with the default app.
/// Returns `true` when the exact file was opened, `false` when the file is gone
/// and its folder was opened instead. Never opens a "similar looking" file.
#[tauri::command]
pub async fn open_path(path: String) -> Result<bool, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty".to_string());
    }
    let normalized = normalize_user_path(trimmed);

    // On Android, open::that() doesn't work — use Android intents via JNI
    #[cfg(target_os = "android")]
    {
        return crate::android_bridge::open_file_path(&normalized).and_then(|ok| {
            if ok {
                Ok(true)
            } else {
                Err("Could not open file on Android".to_string())
            }
        });
    }

    #[cfg(not(target_os = "android"))]
    {
        let target = std::path::PathBuf::from(&normalized);
        let resolved = if target.is_dir() {
            Some(target.clone())
        } else {
            resolve_recorded_file(&normalized)
        };
        if let Some(found) = resolved {
            // Downloads are media; something runnable is only shown, never run
            if found.is_file() && is_executable_like(&found) {
                log::warn!("[open_path] refusing to run '{}', showing its folder", found.display());
                let folder = found.parent().unwrap_or(&found);
                return open::that(folder)
                    .map(|_| false)
                    .map_err(|e| format!("Failed to open '{}': {}", folder.display(), e));
            }
            return open::that(&found)
                .map(|_| true)
                .map_err(|e| format!("Failed to open '{}': {}", found.display(), e));
        }
        if let Some(parent) = target.parent().filter(|p| p.is_dir()) {
            log::warn!("[open_path] '{}' not found, opening its folder", normalized);
            return open::that(parent)
                .map(|_| false)
                .map_err(|e| format!("Failed to open '{}': {}", parent.display(), e));
        }
        Err(format!("Path not found: {}", normalized))
    }
}

/// Opens the file manager with the file selected ("Show in folder").
/// Falls back to opening the containing folder when selection isn't supported
/// or the file no longer exists.
#[tauri::command]
pub async fn reveal_path(path: String) -> Result<(), String> {
    let normalized = normalize_user_path(path.trim());
    if normalized.is_empty() {
        return Err("Path cannot be empty".to_string());
    }

    #[cfg(target_os = "android")]
    {
        let parent = std::path::Path::new(&normalized)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(normalized.clone());
        return crate::android_bridge::open_file_path(&parent)
            .and_then(|ok| if ok { Ok(()) } else { Err("Could not open folder".to_string()) });
    }

    #[cfg(not(target_os = "android"))]
    {
        let file = resolve_recorded_file(&normalized);

        #[cfg(target_os = "windows")]
        if let Some(ref f) = file {
            use std::os::windows::process::CommandExt;
            // explorer expects exactly: /select,"C:\path with spaces\file.mp4"
            // (its exit code is 1 even on success, so only spawn errors count)
            return std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", f.display()))
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to open Explorer: {}", e));
        }

        #[cfg(target_os = "macos")]
        if let Some(ref f) = file {
            return std::process::Command::new("open")
                .arg("-R")
                .arg(f)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to open Finder: {}", e));
        }

        // Linux (no portable "select" API) or missing file: open the folder.
        let target = file.unwrap_or_else(|| std::path::PathBuf::from(&normalized));
        let folder = if target.is_dir() {
            target
        } else {
            target
                .parent()
                .map(|p| p.to_path_buf())
                .ok_or_else(|| format!("Path not found: {}", normalized))?
        };
        if !folder.is_dir() {
            return Err(format!("Folder not found: {}", folder.display()));
        }
        open::that(&folder).map_err(|e| format!("Failed to open '{}': {}", folder.display(), e))
    }
}

// ────────────────────────────────── Stream Proxy (Custom Player) ──────────────────────────────────

/// Extract direct stream URLs from a video URL using yt-dlp.
/// This allows playing videos in a custom player even in countries where YouTube is blocked,
/// because yt-dlp can use proxies/cookies and returns direct CDN URLs.
#[tauri::command]
pub async fn get_stream_url(
    _app: AppHandle,
    _db: State<'_, Arc<Mutex<Database>>>,
    url: String,
) -> Result<serde_json::Value, String> {
    validate_url(&url)?;

    // On Android: the embedded yt-dlp, Termux only if it failed to start.
    #[cfg(target_os = "android")]
    {
        if crate::android_ytdl::is_ready(&_app).await {
            let args = ["-j", "--no-download", "--no-warnings", "--no-playlist", url.as_str()]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let json = crate::android_ytdl::json(&_app, "stream", args)
                .await
                .map_err(|e| e.to_string())?;
            return parse_stream_json(&json);
        }

        let (installed, has_perm) = crate::android_bridge::termux_info();
        if !installed || !has_perm {
            return Err("Stream playback requires Termux. Please complete Android setup first.".to_string());
        }

        let check_dir = crate::tool_install_commands::get_shared_check_dir();
        let output_file = format!("{}/stream_{}.json", check_dir, uuid::Uuid::new_v4());
        let _ = std::fs::remove_file(&output_file);

        let command = format!("yt-dlp --no-warnings -j --no-playlist {}", shell_escape_url(&url));
        log::info!("[get_stream_url] Sending to Termux: {}", command);

        match crate::android_bridge::run_termux_check(&command, &output_file) {
            Ok(true) => {
                // Poll for result (up to 30 seconds)
                for i in 0..60 {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if let Ok(content) = std::fs::read_to_string(&output_file) {
                        let trimmed = content.trim();
                        if !trimmed.is_empty() {
                            let _ = std::fs::remove_file(&output_file);
                            if trimmed.starts_with('{') {
                                match serde_json::from_str::<serde_json::Value>(trimmed) {
                                    Ok(json) => {
                                        return parse_stream_json(&json);
                                    }
                                    Err(e) => {
                                        return Err(format!("yt-dlp returned invalid JSON: {}", e));
                                    }
                                }
                            } else {
                                return Err(format!("yt-dlp error: {}", &trimmed[..trimmed.len().min(300)]));
                            }
                        }
                    }
                    if i > 0 && i % 10 == 0 {
                        log::info!("[get_stream_url] Still waiting... {}s", i / 2);
                    }
                }
                let _ = std::fs::remove_file(&output_file);
                return Err("Timed out waiting for stream info from Termux (30s)".to_string());
            }
            Ok(false) => return Err("Failed to send command to Termux. Is it running?".to_string()),
            Err(e) => return Err(format!("Termux bridge error: {}", e)),
        }
    }

    #[cfg(not(target_os = "android"))]
    {

    let ytdlp = download::get_ytdlp_path(&_app);

    // Same sign-in as downloads, so private/age-gated videos also play.
    let cookie_args = {
        let db_lock = _db.lock().map_err(|e| e.to_string())?;
        crate::cookies::cookie_args_from_db(&db_lock)
    };

    let mut args = vec![
        "-j".to_string(),
        "--no-download".to_string(),
        "--no-warnings".to_string(),
        "--no-playlist".to_string(),
        url.clone(),
    ];

    args.splice(0..0, cookie_args);

    let output = download::create_hidden_command(&ytdlp)
        .args(&args)
        .output()
        .await
        .map_err(|e| format!("Failed to run yt-dlp: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("yt-dlp failed: {}", stderr.trim()));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Failed to parse yt-dlp output: {}", e))?;

    parse_stream_json(&json)

    } // #[cfg(not(target_os = "android"))]
}

/// Parse yt-dlp JSON output into stream info for the video player.
/// Shared between Android (Termux) and Desktop (direct yt-dlp) code paths.
/// How well a WebView plays a video codec: H.264 plays everywhere, VP9 on
/// most devices, AV1 needs a recent decoder (many phones and Windows without
/// the AV1 extension lack it). Higher is safer.
fn codec_rank(vcodec: &str) -> u8 {
    if vcodec.starts_with("avc1") || vcodec.starts_with("h264") {
        3
    } else if vcodec.starts_with("vp9") || vcodec.starts_with("vp09") {
        2
    } else if vcodec.starts_with("av01") {
        1
    } else {
        0
    }
}

/// A format the `<video>` element can open directly (not an HLS/DASH manifest).
fn is_direct_http(f: &serde_json::Value) -> bool {
    matches!(f["protocol"].as_str(), None | Some("https") | Some("http"))
}

fn parse_stream_json(json: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Extract best video+audio or combined format URL
    let mut video_url = String::new();
    let mut audio_url = String::new();
    let mut combined_url = String::new();
    let title = json["title"].as_str().unwrap_or("").to_string();
    let thumbnail = json["thumbnail"].as_str().unwrap_or("").to_string();
    let duration = json["duration"].as_f64().unwrap_or(0.0);
    let uploader = json["uploader"].as_str().unwrap_or("").to_string();

    // Check if there's a direct URL (for combined formats)
    if let Some(url_val) = json["url"].as_str() {
        combined_url = url_val.to_string();
    }

    // Try to get separate video and audio streams for better quality
    if let Some(formats) = json["formats"].as_array() {
        // Find best video-only stream (prefer mp4/webm)
        let mut best_video: Option<&serde_json::Value> = None;
        let mut best_video_height: i64 = 0;
        
        // Find best audio-only stream
        let mut best_audio: Option<&serde_json::Value> = None;
        let mut best_audio_tbr: f64 = 0.0;

        for f in formats {
            let vcodec = f["vcodec"].as_str().unwrap_or("none");
            let acodec = f["acodec"].as_str().unwrap_or("none");
            let height = f["height"].as_i64().unwrap_or(0);
            let tbr = f["tbr"].as_f64().unwrap_or(0.0);
            let url_str = f["url"].as_str().unwrap_or("");

            if url_str.is_empty() || !is_direct_http(f) {
                continue;
            }

            // Video-only stream: highest resolution, then the safest codec.
            if vcodec != "none" && acodec == "none" {
                let better = match best_video {
                    None => true,
                    Some(b) => {
                        height > best_video_height
                            || (height == best_video_height
                                && codec_rank(vcodec) > codec_rank(b["vcodec"].as_str().unwrap_or("")))
                    }
                };
                if better {
                    best_video = Some(f);
                    best_video_height = height;
                }
            }

            // Audio-only stream
            if acodec != "none" && vcodec == "none" && tbr > best_audio_tbr {
                best_audio = Some(f);
                best_audio_tbr = tbr;
            }

            // Combined stream (video + audio)
            if vcodec != "none"
                && acodec != "none"
                && height > 0
                && (combined_url.is_empty() || height >= 720)
            {
                combined_url = url_str.to_string();
            }
        }

        if let Some(v) = best_video {
            video_url = v["url"].as_str().unwrap_or("").to_string();
        }
        if let Some(a) = best_audio {
            audio_url = a["url"].as_str().unwrap_or("").to_string();
        }
    }

    // Build list of available qualities
    let mut qualities: Vec<serde_json::Value> = Vec::new();
    if let Some(formats) = json["formats"].as_array() {
        // One entry per height: the most playable codec, then the higher fps.
        let mut by_height: std::collections::HashMap<i64, &serde_json::Value> =
            std::collections::HashMap::new();
        for f in formats.iter() {
            let vcodec = f["vcodec"].as_str().unwrap_or("none");
            let height = f["height"].as_i64().unwrap_or(0);
            let url_str = f["url"].as_str().unwrap_or("");

            if vcodec == "none" || height == 0 || url_str.is_empty() || !is_direct_http(f) {
                continue;
            }
            let key = |x: &serde_json::Value| {
                (
                    codec_rank(x["vcodec"].as_str().unwrap_or("")),
                    (x["fps"].as_f64().unwrap_or(0.0) * 100.0) as i64,
                )
            };
            match by_height.get(&height) {
                Some(cur) if key(cur) >= key(f) => {}
                _ => {
                    by_height.insert(height, f);
                }
            }
        }
        for (height, f) in by_height {
            let url_str = f["url"].as_str().unwrap_or("");
            qualities.push(serde_json::json!({
                "height": height,
                "url": url_str,
                "formatId": f["format_id"].as_str().unwrap_or(""),
                "fps": f["fps"].as_f64().unwrap_or(0.0),
                "ext": f["ext"].as_str().unwrap_or(""),
            }));
        }
        qualities.sort_by(|a, b| {
            let ah = a["height"].as_i64().unwrap_or(0);
            let bh = b["height"].as_i64().unwrap_or(0);
            bh.cmp(&ah)
        });
    }

    Ok(serde_json::json!({
        "videoUrl": if !video_url.is_empty() { &video_url } else { &combined_url },
        "audioUrl": audio_url,
        "combinedUrl": combined_url,
        "title": title,
        "thumbnail": thumbnail,
        "duration": duration,
        "uploader": uploader,
        "qualities": qualities,
    }))
}

// ────────────────────────────────── RSS Scheduler ──────────────────────────────────

#[tauri::command]
pub async fn set_rss_check_interval(
    scheduler: State<'_, std::sync::Arc<tokio::sync::Mutex<crate::rss_scheduler::RssScheduler>>>,
    minutes: u64,
) -> Result<(), String> {
    let scheduler = scheduler.lock().await;
    scheduler.set_interval(minutes).await;
    Ok(())
}

#[tauri::command]
pub async fn get_rss_check_interval(
    scheduler: State<'_, std::sync::Arc<tokio::sync::Mutex<crate::rss_scheduler::RssScheduler>>>,
) -> Result<u64, String> {
    let scheduler = scheduler.lock().await;
    Ok(scheduler.get_interval().await)
}

#[tauri::command]
pub async fn check_all_rss_feeds(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
) -> Result<u32, String> {
    let feeds = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock.get_feeds().map_err(|e| e.to_string())?
    };

    let mut updated_count = 0u32;

    for feed in feeds {
        let feed_id = feed["id"].as_str().unwrap_or_default().to_string();
        let feed_url = feed["url"].as_str().unwrap_or_default().to_string();

        if feed_url.is_empty() {
            continue;
        }

        let normalized_url = match rss::normalize_feed_url(&feed_url).await {
            Ok(url) => url,
            Err(_) => continue,
        };

        let (title, items) = match rss::fetch_feed_items_extended(&app, &normalized_url).await {
            Ok(result) => result,
            Err(_) => continue,
        };

        {
            let db_lock = db.lock().map_err(|e| e.to_string())?;
            let _ = db_lock.update_feed_last_checked(&feed_id);
            if !title.is_empty() {
                let _ = db_lock.update_feed_channel_info(&feed_id, &title, "");
            }
            for item in &items {
                let _ = db_lock.insert_feed_item(
                    &item.id,
                    &feed_id,
                    &item.video_id,
                    &item.title,
                    &item.thumbnail,
                    &item.url,
                    &item.published_at,
                    &item.video_type,
                );
            }
        }

        updated_count += 1;
    }

    let _ = app.emit("rss-updated", serde_json::json!({ "count": updated_count }));
    Ok(updated_count)
}

#[tauri::command]
pub async fn mark_feed_item_watched(
    db: State<'_, Arc<Mutex<Database>>>,
    item_id: String,
    watched: bool,
) -> Result<(), String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock
        .update_feed_item_downloaded(&item_id, watched)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn update_feed_settings(
    db: State<'_, Arc<Mutex<Database>>>,
    feed_id: String,
    keywords: String,
    auto_download: bool,
) -> Result<(), String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock
        .update_feed_settings(&feed_id, &keywords, auto_download)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn set_download_priority(
    db: State<'_, Arc<Mutex<Database>>>,
    download_id: String,
    priority: i32,
) -> Result<(), String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock
        .update_download_priority(&download_id, priority)
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn download_ids_with_status(db: &Arc<Mutex<Database>>, statuses: &[&str]) -> Result<Vec<String>, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    let downloads = db_lock.get_downloads().map_err(|e| e.to_string())?;
    Ok(downloads
        .iter()
        .filter(|d| statuses.contains(&d["status"].as_str().unwrap_or("")))
        .filter_map(|d| d["id"].as_str().map(String::from))
        .collect())
}

fn shared_state(app: &AppHandle) -> (Arc<Mutex<Database>>, Arc<tokio::sync::Mutex<DownloadManager>>) {
    (
        app.state::<Arc<Mutex<Database>>>().inner().clone(),
        app.state::<Arc<tokio::sync::Mutex<DownloadManager>>>().inner().clone(),
    )
}

/// Pause every running/queued download (IPC command and tray menu).
pub async fn pause_all(app: &AppHandle) -> Result<u32, String> {
    let (db, dl) = shared_state(app);
    let ids = download_ids_with_status(
        &db,
        &["downloading", "queued", "merging", "recording", "waiting", "retrying"],
    )?;
    let mut count = 0u32;
    for id in ids {
        if stop_download(app, &db, &dl, &id, "paused").await.is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

#[tauri::command]
pub async fn pause_all_downloads(app: AppHandle) -> Result<u32, String> {
    pause_all(&app).await
}

#[tauri::command]
pub async fn resume_all_downloads(app: AppHandle) -> Result<u32, String> {
    resume_all(&app).await
}

/// Resume every paused download (IPC command and tray menu).
pub async fn resume_all(app: &AppHandle) -> Result<u32, String> {
    let (db_arc, _) = shared_state(app);
    let ids = download_ids_with_status(&db_arc, &["paused"])?;
    Ok(resume_ids(app, ids).await)
}

/// Queues the given downloads again (resume all, and downloads interrupted
/// by quitting the app). Returns how many were queued.
pub async fn resume_ids(app: &AppHandle, ids: Vec<String>) -> u32 {
    let (db_arc, dl_arc) = shared_state(app);
    let db = &db_arc;
    let mut count = 0u32;
    for id in ids {
        let core = match db.lock() {
            Ok(db_lock) => db_lock.get_download_core(&id).ok().flatten(),
            Err(_) => None,
        };
        let Some(crate::db::DownloadCore { url, format_id, .. }) = core else { continue };
        if url.is_empty() {
            continue;
        }
        let fmt = if format_id.is_empty() { None } else { Some(format_id) };
        // The queue respects max_concurrent_downloads, so resuming many is safe.
        if enqueue_download(app.clone(), db_arc.clone(), dl_arc.clone(), id, url, fmt)
            .await
            .is_ok()
        {
            count += 1;
        }
    }
    count
}

#[tauri::command]
pub async fn cancel_all_downloads(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
) -> Result<u32, String> {
    let ids = download_ids_with_status(
        db.inner(),
        &["downloading", "queued", "merging", "paused", "pending", "recording", "waiting", "retrying"],
    )?;
    let mut count = 0u32;
    for id in ids {
        if stop_download(&app, db.inner(), dl.inner(), &id, "cancelled").await.is_ok() {
            count += 1;
        }
    }
    Ok(count)
}

// ────────────────────────────────── Termux download metadata extraction ──────────────────────────────────

/// Scan the output directory for .info.json files written by yt-dlp --write-info-json.
/// Returns (title, thumbnail_url) extracted from the most recently modified .info.json.
#[cfg(target_os = "android")]
fn extract_info_json_metadata(output_dir: &str) -> (String, String) {
    use std::path::Path;

    let dir = Path::new(output_dir);
    if !dir.exists() {
        return (String::new(), String::new());
    }

    // Find the most recently modified .info.json file
    let mut best_path: Option<std::path::PathBuf> = None;
    let mut best_mtime = std::time::SystemTime::UNIX_EPOCH;

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.ends_with(".info.json") {
                if let Ok(meta) = std::fs::metadata(&path) {
                    if let Ok(mtime) = meta.modified() {
                        if mtime > best_mtime {
                            best_mtime = mtime;
                            best_path = Some(path);
                        }
                    }
                }
            }
        }
    }

    let Some(json_path) = best_path else {
        log::debug!("[extract_info_json_metadata] No .info.json found in {}", output_dir);
        return (String::new(), String::new());
    };

    match std::fs::read_to_string(&json_path) {
        Ok(content) => {
            match serde_json::from_str::<serde_json::Value>(&content) {
                Ok(json) => {
                    let title = json["title"].as_str().unwrap_or("").to_string();
                    let thumbnail = json["thumbnail"].as_str().unwrap_or("").to_string();
                    log::info!(
                        "[extract_info_json_metadata] Found metadata: title='{}' thumbnail='{}'",
                        title,
                        if thumbnail.is_empty() { "(empty)" } else { &thumbnail }
                    );
                    // Clean up the .info.json file after reading
                    let _ = std::fs::remove_file(&json_path);
                    (title, thumbnail)
                }
                Err(e) => {
                    log::warn!("[extract_info_json_metadata] Failed to parse JSON: {}", e);
                    (String::new(), String::new())
                }
            }
        }
        Err(e) => {
            log::warn!("[extract_info_json_metadata] Failed to read file: {}", e);
            (String::new(), String::new())
        }
    }
}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
fn extract_info_json_metadata(_output_dir: &str) -> (String, String) {
    (String::new(), String::new())
}

// ────────────────────────────────── Termux download completion poller ──────────────────────────────────

/// Poll the sentinel file written by Termux's shell command after yt-dlp finishes.
/// Updates the database and emits events so the frontend UI reflects the real status.
///
/// The sentinel file lives at `<output_dir>/.status/<download_id>` and contains:
/// - Line 1: "OK" (success) or "FAIL:<exit_code>" (error)
/// - Line 2 (optional, success only): absolute path to the most recently modified file
#[cfg(target_os = "android")]
async fn poll_termux_download_status(
    app: &tauri::AppHandle,
    db: &Arc<Mutex<Database>>,
    download_id: &str,
    output_dir: &str,
) {
    use std::path::Path;

    let status_file = format!("{}/.status/{}", output_dir, download_id);
    let poll_interval = std::time::Duration::from_secs(3);
    // Maximum wait: 4 hours (enough for even very large downloads)
    let max_polls = 4 * 60 * 60 / 3;

    log::info!(
        "[poll_termux] Starting poller for download {} — watching {}",
        download_id,
        status_file
    );

    for i in 0..max_polls {
        tokio::time::sleep(poll_interval).await;

        // Check if download was cancelled by the user in the app
        {
            if let Ok(db_lock) = db.lock() {
                if let Ok(downloads) = db_lock.get_downloads() {
                    if let Some(dl) = downloads.iter().find(|d| d["id"].as_str() == Some(download_id)) {
                        let status = dl["status"].as_str().unwrap_or("");
                        if status == "cancelled" || status == "completed" || status == "error" {
                            log::info!("[poll_termux] Download {} already in terminal state '{}', stopping poller", download_id, status);
                            // Clean up sentinel file if it exists
                            let _ = std::fs::remove_file(&status_file);
                            return;
                        }
                    }
                }
            }
        }

        if !Path::new(&status_file).exists() {
            // Log every ~30 seconds
            if i > 0 && i % 10 == 0 {
                log::debug!("[poll_termux] Still waiting for {} ({}s)", download_id, i * 3);
            }
            continue;
        }

        // Sentinel file found — read contents
        let contents = match std::fs::read_to_string(&status_file) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("[poll_termux] Failed to read sentinel file: {}", e);
                // Try again next poll
                continue;
            }
        };

        let lines: Vec<&str> = contents.lines().collect();
        let status_line = lines.first().unwrap_or(&"").trim();

        if status_line == "OK" || status_line.starts_with("OK") {
            // Success! Try to get the output file path
            let file_path = lines.get(1).map(|s| s.trim().to_string()).unwrap_or_default();

            let file_size = if !file_path.is_empty() {
                std::fs::metadata(&file_path)
                    .map(|m| m.len() as i64)
                    .unwrap_or(0)
            } else {
                0
            };

            log::info!(
                "[poll_termux] Download {} completed! file={} size={}",
                download_id,
                file_path,
                file_size
            );

            // Try to extract metadata from .info.json files in the output dir
            let (meta_title, meta_thumbnail) = extract_info_json_metadata(output_dir);

            // Update DB
            if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_download_complete(download_id, &file_path, file_size);
                // Update title/thumbnail if we found metadata
                if !meta_title.is_empty() || !meta_thumbnail.is_empty() {
                    let final_title = if !meta_title.is_empty() { &meta_title } else { &file_path };
                    let _ = db_lock.update_download_metadata(download_id, final_title, &meta_thumbnail);
                } else if !file_path.is_empty() {
                    // Fallback: use filename as title
                    let filename = Path::new(&file_path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if !filename.is_empty() {
                        let _ = db_lock.update_download_metadata(download_id, &filename, "");
                    }
                }
            }

            // Emit events for frontend
            let _ = app.emit(
                "download-complete",
                serde_json::json!({
                    "id": download_id,
                    "outputPath": file_path,
                }),
            );
        } else if status_line.starts_with("FAIL") {
            let error_msg = format!("yt-dlp exited with error ({})", status_line);
            log::warn!("[poll_termux] Download {} failed: {}", download_id, error_msg);

            if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_download_error(download_id, &error_msg);
            }

            let _ = app.emit(
                "download-error",
                serde_json::json!({
                    "id": download_id,
                    "error": error_msg,
                }),
            );
        } else {
            // Unknown status — treat as completed (sentinel exists => yt-dlp finished)
            log::warn!("[poll_termux] Unknown sentinel content for {}: {:?}", download_id, status_line);

            if let Ok(db_lock) = db.lock() {
                let _ = db_lock.update_download_status(download_id, "completed");
                let _ = db_lock.update_download_progress(download_id, 100.0, "", "");
            }

            let _ = app.emit(
                "download-complete",
                serde_json::json!({
                    "id": download_id,
                    "outputPath": "",
                }),
            );
        }

        // Clean up sentinel file
        let _ = std::fs::remove_file(&status_file);
        log::info!("[poll_termux] Poller finished for download {}", download_id);
        return;
    }

    // Timeout — mark as completed (the download probably finished but we can't confirm)
    log::warn!("[poll_termux] Poller timed out for download {} after 4 hours", download_id);
    if let Ok(db_lock) = db.lock() {
        // Don't mark as error — the download likely succeeded in Termux
        let _ = db_lock.update_download_status(download_id, "completed");
        let _ = db_lock.update_download_progress(download_id, 100.0, "", "");
    }
    let _ = app.emit(
        "download-complete",
        serde_json::json!({
            "id": download_id,
            "outputPath": "",
        }),
    );
}

/// Stub for non-Android — never called but keeps the code compiling.
#[cfg(not(target_os = "android"))]
async fn poll_termux_download_status(
    _app: &tauri::AppHandle,
    _db: &Arc<Mutex<Database>>,
    _download_id: &str,
    _output_dir: &str,
) {}

/// Public re-export for use by `android_commands.rs`.
pub async fn poll_termux_download_status_pub(
    app: &tauri::AppHandle,
    db: &Arc<Mutex<Database>>,
    download_id: &str,
    output_dir: &str,
) {
    poll_termux_download_status(app, db, download_id, output_dir).await;
}


#[cfg(test)]
mod flag_tests {
    use super::sanitize_ytdlp_flags;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn keeps_allowed_pairs_and_switches() {
        let out = sanitize_ytdlp_flags(&v(&["-f", "bestaudio", "--embed-subs", "--retries=5"]));
        assert_eq!(out, v(&["-f", "bestaudio", "--embed-subs", "--retries=5"]));
    }

    #[test]
    fn drops_blocked_flag_with_its_value() {
        let out = sanitize_ytdlp_flags(&v(&["--exec", "calc.exe", "--no-mtime"]));
        assert_eq!(out, v(&["--no-mtime"]));
        let out = sanitize_ytdlp_flags(&v(&["--proxy", "socks5://evil", "-x"]));
        assert_eq!(out, v(&["-x"]));
    }

    #[test]
    fn drops_blocked_equals_form_and_stray_values() {
        let out = sanitize_ytdlp_flags(&v(&["--exec=calc", "https://evil.example/x", "--newline"]));
        assert_eq!(out, v(&["--newline"]));
    }

    #[test]
    fn value_flag_at_end_without_value_is_dropped() {
        assert!(sanitize_ytdlp_flags(&v(&["-f"])).is_empty());
    }
}

/// How many videos the download archive remembers.
#[tauri::command]
pub fn archive_count(db: State<'_, Arc<Mutex<Database>>>) -> Result<i64, String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.archive_count().map_err(|e| e.to_string())
}

/// Forget every archived video, so playlists and feeds download them again.
#[tauri::command]
pub fn archive_clear(db: State<'_, Arc<Mutex<Database>>>) -> Result<(), String> {
    let db_lock = db.lock().map_err(|e| e.to_string())?;
    db_lock.archive_clear().map_err(|e| e.to_string())
}

#[cfg(test)]
mod stream_tests {
    use super::parse_stream_json;
    use serde_json::json;

    #[test]
    fn prefers_playable_codecs_and_skips_manifests() {
        let info = json!({
            "title": "t",
            "formats": [
                { "format_id": "18", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "protocol": "https", "url": "u18" },
                { "format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 30, "protocol": "https", "url": "u137" },
                { "format_id": "248", "vcodec": "vp9", "acodec": "none", "height": 1080, "fps": 30, "protocol": "https", "url": "u248" },
                { "format_id": "399", "vcodec": "av01.0.08M.08", "acodec": "none", "height": 1080, "fps": 30, "protocol": "https", "url": "u399" },
                { "format_id": "96", "vcodec": "avc1", "acodec": "mp4a", "height": 1080, "protocol": "m3u8_native", "url": "u96" },
                { "format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 129.0, "protocol": "https", "url": "u140" }
            ]
        });
        let out = parse_stream_json(&info).unwrap();
        assert_eq!(out["videoUrl"], "u137");
        assert_eq!(out["audioUrl"], "u140");
        assert_eq!(out["combinedUrl"], "u18");
        let q = out["qualities"].as_array().unwrap();
        assert_eq!(q[0]["height"], 1080);
        assert_eq!(q[0]["formatId"], "137");
        assert!(q.iter().all(|x| x["url"] != "u96"));
    }
}

#[cfg(test)]
mod open_guard_tests {
    use super::is_executable_like;
    use std::path::Path;

    #[test]
    fn programs_are_not_opened() {
        for p in ["a/setup.EXE", "x.bat", "y.lnk", "z.ps1", "app.AppImage", "s.sh"] {
            assert!(is_executable_like(Path::new(p)), "{p}");
        }
        for p in ["video.mp4", "song.mp3", "subs.srt", "notes.txt", "no_extension_missing"] {
            assert!(!is_executable_like(Path::new(p)), "{p}");
        }
    }
}

#[cfg(test)]
mod download_settings_tests {
    use super::{download_settings_from, job_args, sponsorblock_categories, subtitle_args};
    use crate::download::DownloadOptions;

    fn settings(pairs: &[(&str, &str)]) -> super::DownloadSettings {
        let map: std::collections::HashMap<String, String> =
            pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let get = |k: &str| map.get(k).cloned().unwrap_or_default();
        download_settings_from(&get, || "dl".to_string())
    }

    #[test]
    fn a_clip_gets_no_chapters_or_subtitles() {
        let s = settings(&[("subtitles", "embed")]);
        let clip = DownloadOptions { section: Some("0:02-0:10".into()), ..Default::default() };
        let (_, args, _) = job_args(&s, Some("720p"), &clip);
        assert!(args.contains(&"--no-embed-chapters".to_string()));
        assert!(!args.contains(&"--embed-subs".to_string()));
        assert!(args.windows(2).any(|w| w == ["--download-sections", "*0:02-0:10"]));

        let (_, args, _) = job_args(&s, Some("720p"), &DownloadOptions::default());
        assert!(args.contains(&"--embed-chapters".to_string()));
        assert!(args.contains(&"--embed-subs".to_string()));
    }

    #[test]
    fn settings_become_arguments_in_order() {
        let s = settings(&[
            ("concurrent_fragments", "16"),
            ("proxy", "socks5://127.0.0.1:1080"),
            ("container", "webm"),
            ("ytdlp_flags", "--concurrent-fragments 2"),
        ]);
        let (fmt, args, _) = job_args(&s, None, &DownloadOptions::default());
        assert!(fmt.windows(2).any(|w| w == ["--merge-output-format", "webm/mkv"]));
        // WebM holds no cover
        assert!(!args.contains(&"--embed-thumbnail".to_string()));
        assert!(args.windows(2).any(|w| w == ["--proxy", "socks5://127.0.0.1:1080"]));
        // The user's own flag comes after the setting, so it wins
        let ours = args.iter().position(|a| a == "16").unwrap();
        let theirs = args.iter().position(|a| a == "2").unwrap();
        assert!(theirs > ours);
    }

    #[test]
    fn subtitles_embed_or_files() {
        assert!(subtitle_args("off", "en", true).is_empty());
        let embed = subtitle_args("embed", "", true);
        assert_eq!(
            embed,
            vec!["--ignore-errors", "--write-subs", "--write-auto-subs", "--sub-langs", "en.*,ru.*", "--embed-subs", "--compat-options", "no-keep-subs"]
        );
        let files = subtitle_args("files", "de;rm -rf", false);
        assert_eq!(files, vec!["--ignore-errors", "--write-subs", "--sub-langs", "derm-rf", "--convert-subs", "srt"]);
    }

    #[test]
    fn only_known_sponsorblock_categories() {
        assert_eq!(sponsorblock_categories(""), None);
        assert_eq!(sponsorblock_categories("bogus"), None);
        assert_eq!(sponsorblock_categories("sponsor, intro,x,outro").as_deref(), Some("sponsor,intro,outro"));
    }
}

/// Real downloads with the app's own yt-dlp and ffmpeg (needs the network).
/// `cargo test --lib stress_real_downloads -- --ignored --nocapture`
/// Writes one JSON line per case to `$YTDL_STRESS_OUT/report.jsonl`.
#[cfg(test)]
mod stress_tests {
    use super::*;
    use std::collections::HashMap;

    const YT_ZOO: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
    const YT_MULTI: &str = "https://www.youtube.com/watch?v=0e3GPea1Tyg";
    const YT_HDR: &str = "https://www.youtube.com/watch?v=tO01J-M3g0U";
    const YT_BBB60: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    const DIRECT: &str = "https://download.blender.org/peach/trailer/trailer_1080p.ogg";
    const HLS: &str = "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8";

    #[derive(Clone)]
    struct Case {
        name: &'static str,
        url: &'static str,
        settings: Vec<(&'static str, &'static str)>,
        format: Option<&'static str>,
        section: Option<&'static str>,
        cancel_after: Option<u64>,
    }

    fn case(name: &'static str, url: &'static str, settings: &[(&'static str, &'static str)]) -> Case {
        Case { name, url, settings: settings.to_vec(), format: None, section: None, cancel_after: None }
    }

    fn tools() -> (String, String) {
        let bin = std::path::PathBuf::from(std::env::var("APPDATA").expect("APPDATA"))
            .join("com.ytdl.desktop")
            .join("binaries");
        (
            bin.join("yt-dlp.exe").to_string_lossy().to_string(),
            bin.join("ffmpeg.exe").to_string_lossy().to_string(),
        )
    }

    async fn run_case(c: Case, out: std::path::PathBuf) -> serde_json::Value {
        let (ytdlp, ffmpeg) = tools();
        let dir = out.join(c.name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut map: HashMap<String, String> = c.settings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        map.insert("download_path".into(), dir.to_string_lossy().to_string());
        let get = |k: &str| map.get(k).cloned().unwrap_or_default();
        let settings = download_settings_from(&get, String::new);
        let opts = download::DownloadOptions { section: c.section.map(String::from), ..Default::default() };
        let (format_args, extra_args, audio_only) = job_args(&settings, c.format, &opts);
        let template = download::build_output_template(&settings.download_dir, "flat", &opts, "");

        let (tx, mut rx) = tokio::sync::mpsc::channel(4096);
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        if let Some(secs) = c.cancel_after {
            let ctx = cancel_tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
                let _ = ctx.send(true);
            });
        }
        let collector = tokio::spawn(async move {
            let mut ev = Vec::new();
            while let Some(p) = rx.recv().await {
                ev.push(p);
            }
            ev
        });
        let started = std::time::Instant::now();
        let result = download::run_download(
            &ytdlp, &ffmpeg, c.url, &template, &format_args, &extra_args, tx, cancel_rx, c.name.to_string(),
        )
        .await;
        drop(cancel_tx);
        let elapsed = started.elapsed().as_secs_f64();
        let events = collector.await.unwrap_or_default();
        let pcts: Vec<f64> = events.iter().map(|e| e.progress).collect();
        let monotonic = pcts.windows(2).all(|w| w[1] + 0.01 >= w[0]);
        let statuses: std::collections::BTreeSet<String> = events.iter().map(|e| e.status.clone()).collect();
        let speeds: Vec<String> = events.iter().map(|e| e.speed.clone()).filter(|s| !s.is_empty()).collect();
        let files: Vec<serde_json::Value> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| serde_json::json!({"name": e.file_name().to_string_lossy(), "size": e.metadata().map(|m| m.len()).unwrap_or(0)}))
                    .collect()
            })
            .unwrap_or_default();
        let (ok, path, error, kind) = match &result {
            Ok(p) => (true, p.clone(), String::new(), String::new()),
            Err(e) => {
                let msg = e.to_string();
                (false, String::new(), msg.clone(), download::classify_download_error(&msg).to_string())
            }
        };
        let line = serde_json::json!({
            "case": c.name, "url": c.url, "ok": ok, "path": path, "error": error, "kind": kind,
            "cancelled": matches!(result, Err(crate::error::AppError::Cancelled)),
            "elapsed": (elapsed * 10.0).round() / 10.0, "audio_only": audio_only,
            "events": events.len(), "distinct_pct": pcts.iter().map(|p| (p * 10.0) as i64).collect::<std::collections::BTreeSet<_>>().len(),
            "max_pct": pcts.iter().cloned().fold(0.0, f64::max), "monotonic": monotonic,
            "statuses": statuses, "speed_samples": speeds.len(), "last_speed": speeds.last().cloned().unwrap_or_default(),
            "files": files, "format_args": format_args, "extra_args": extra_args,
        });
        println!("[stress] {} ok={} {:.1}s events={} {}", c.name, ok, elapsed, events.len(), error.lines().last().unwrap_or(""));
        line
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 6)]
    #[ignore]
    async fn stress_real_downloads() {
        let out = std::path::PathBuf::from(std::env::var("YTDL_STRESS_OUT").expect("YTDL_STRESS_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let only = std::env::var("YTDL_STRESS_ONLY").unwrap_or_default();

        let functional = vec![
            Case { format: None, ..case("mp4_default_subs_embed", YT_ZOO, &[("subtitles", "embed"), ("subtitle_langs", "en")]) },
            case("mkv_compat_srt", YT_ZOO, &[("container", "mkv"), ("video_codec", "compatible"), ("subtitles", "files"), ("subtitle_langs", "en,de"), ("subtitle_auto", "false")]),
            case("webm", YT_ZOO, &[("container", "webm")]),
            Case { format: Some("audio"), ..case("audio_mp3_320", YT_ZOO, &[("audio_format", "mp3"), ("audio_bitrate", "320")]) },
            Case { format: Some("audio"), ..case("audio_opus_128", YT_ZOO, &[("audio_format", "opus"), ("audio_bitrate", "128")]) },
            Case { format: Some("audio"), ..case("audio_flac", YT_ZOO, &[("audio_format", "flac")]) },
            Case { format: Some("audio"), ..case("audio_wav", YT_ZOO, &[("audio_format", "wav")]) },
            Case { format: Some("audio"), ..case("audio_m4a", YT_ZOO, &[("audio_format", "m4a"), ("audio_bitrate", "256")]) },
            Case { format: Some("audio"), ..case("audio_original", YT_ZOO, &[]) },
            Case { format: Some("bestvideo[height<=144]+bestaudio"), ..case("raw_selector", YT_ZOO, &[]) },
            Case { format: Some("1080p"), section: Some("0:10-0:20"), ..case("trim_1080p60", YT_BBB60, &[]) },
            Case { format: Some("1080p"), section: Some("0:05-0:15"), ..case("hdr_kept", YT_HDR, &[("video_codec", "hdr")]) },
            Case { format: Some("1080p"), section: Some("0:05-0:15"), ..case("hdr_to_sdr", YT_HDR, &[]) },
            Case { format: Some("audio"), ..case("sponsor_remove_audio", YT_MULTI, &[("audio_format", "m4a"), ("sponsorblock", "remove"), ("sponsorblock_categories", "sponsor,selfpromo")]) },
            Case { format: Some("360p"), ..case("sponsor_mark", YT_HDR, &[("sponsorblock", "mark")]) },
            Case { format: Some("360p"), section: Some("0:02-0:10"), ..case("mkv_trim_subs", YT_ZOO, &[("container", "mkv"), ("subtitles", "embed"), ("subtitle_langs", "en")]) },
            case("impersonate_chrome", YT_ZOO, &[("impersonate", "true")]),
            case("dead_proxy", YT_ZOO, &[("proxy", "socks5://127.0.0.1:9")]),
            case("unavailable_video", "https://www.youtube.com/watch?v=aaaaaaaaaaa", &[]),
            Case { format: Some("360p"), ..case("hls_fragments8", HLS, &[("concurrent_fragments", "8")]) },
            case("thumbnail_off_metadata_off", YT_ZOO, &[("embed_thumbnail", "false"), ("embed_metadata", "false"), ("embed_chapters", "false")]),
            case("user_flags_last", YT_ZOO, &[("ytdlp_flags", "--concurrent-fragments 2 --exec calc.exe")]),
        ];
        // Same file, one at a time, to compare speeds fairly
        let speed = vec![
            case("direct_native", DIRECT, &[]),
            Case { format: Some("480p"), ..case("yt480_native", YT_BBB60, &[]) },
            Case { format: Some("360p"), ..case("hls_fragments1", HLS, &[("concurrent_fragments", "1")]) },
        ];
        let cancel = vec![Case { cancel_after: Some(8), ..case("cancel_4k", YT_BBB60, &[]) }];

        let pick = |v: Vec<Case>| -> Vec<Case> {
            v.into_iter().filter(|c| only.is_empty() || only.split(',').any(|o| c.name.contains(o))).collect()
        };
        let mut lines = Vec::new();

        // Four at a time, like the app's queue with several slots
        let functional = pick(functional);
        for chunk in functional.chunks(4) {
            let mut set = tokio::task::JoinSet::new();
            for c in chunk.iter().cloned() {
                set.spawn(run_case(c, out.clone()));
            }
            while let Some(r) = set.join_next().await {
                lines.push(r.unwrap());
            }
        }
        for c in pick(speed).into_iter().chain(pick(cancel)) {
            lines.push(run_case(c, out.clone()).await);
        }
        let report: String = lines.iter().map(|l| format!("{}\n", l)).collect();
        std::fs::write(out.join("report.jsonl"), report).unwrap();
    }
}
