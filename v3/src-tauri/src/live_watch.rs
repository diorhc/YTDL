//! Live streams beyond a single recording:
//! - chat: recorded by a second yt-dlp next to the video (`.live_chat.json`),
//!   because yt-dlp downloads subtitles before the video and an ongoing chat
//!   would hold the recording back until the stream ends;
//! - splitting a long recording into parts afterwards (ffmpeg, no re-encode);
//! - watching RSS channels and starting a recording when one goes live.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};

use crate::db::Database;
use crate::download;

/// yt-dlp arguments that save only the live chat, next to the video.
pub fn live_chat_args(output_template: &str, url: &str) -> Vec<String> {
    [
        "--skip-download",
        "--no-warnings",
        "--no-playlist",
        "--write-subs",
        "--sub-langs",
        "live_chat",
        "-o",
        output_template,
        "--",
        url,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Starts recording the chat; the child is killed when dropped.
pub fn spawn_live_chat(
    app: &AppHandle,
    ytdlp: &str,
    output_template: &str,
    url: &str,
) -> Option<tokio::process::Child> {
    let mut cmd = download::create_hidden_command(ytdlp);
    cmd.args(crate::cookies::cookie_args_for(app))
        .args(live_chat_args(output_template, url))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    match cmd.spawn() {
        Ok(child) => Some(child),
        Err(e) => {
            log::warn!("[live] chat recorder did not start: {e}");
            None
        }
    }
}

/// Lets the chat recorder finish on its own (it stops when the stream ends),
/// then stops it.
pub async fn finish_live_chat(child: Option<tokio::process::Child>) {
    if let Some(mut child) = child {
        let waited = tokio::time::timeout(std::time::Duration::from_secs(60), child.wait()).await;
        if waited.is_err() {
            let _ = child.kill().await;
        }
    }
}

/// `D:/v/Stream.mp4` -> `D:/v/Stream part %02d.mp4` (ffmpeg segment pattern).
pub fn split_pattern(file: &Path) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_string_lossy();
    let ext = file.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_else(|| "mp4".into());
    Some(file.with_file_name(format!("{stem} part %02d.{ext}")))
}

/// Cuts `file` into parts of `minutes` (stream copy, on keyframes). The
/// original is removed once every part is written. Returns the first part.
pub async fn split_recording(app: &AppHandle, file: &Path, minutes: u32) -> Result<PathBuf, String> {
    let pattern = split_pattern(file).ok_or("bad_path")?;
    let out = download::create_hidden_command(&download::get_ffmpeg_path(app))
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(file)
        .args(["-map", "0", "-c", "copy", "-f", "segment", "-reset_timestamps", "1"])
        .args(["-segment_time", &(u64::from(minutes.max(1)) * 60).to_string()])
        .arg(&pattern)
        .output()
        .await
        .map_err(|e| format!("ffmpeg: {e}"))?;
    let first = PathBuf::from(pattern.to_string_lossy().replace("%02d", "00"));
    if !out.status.success() || !first.exists() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().last().unwrap_or("ffmpeg failed").chars().take(300).collect());
    }
    let _ = tokio::fs::remove_file(file).await;
    Ok(first)
}

/// `https://www.youtube.com/feeds/videos.xml?channel_id=UC…` ->
/// `https://www.youtube.com/channel/UC…/live`.
pub fn live_url(feed_url: &str) -> Option<String> {
    let id = feed_url
        .split("channel_id=")
        .nth(1)?
        .split(['&', '#'])
        .next()?
        .trim();
    (id.starts_with("UC") && id.len() >= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .then(|| format!("https://www.youtube.com/channel/{id}/live"))
}

/// Reads `live_status|webpage_url|title` printed by yt-dlp; returns the
/// stream when it is live right now.
pub fn parse_probe(out: &str) -> Option<(String, String)> {
    let line = out.lines().find(|l| l.contains('|'))?;
    let mut parts = line.splitn(3, '|');
    let status = parts.next()?.trim();
    let url = parts.next()?.trim();
    let title = parts.next().unwrap_or("").trim();
    (status == "is_live" && url.starts_with("https://")).then(|| (url.to_string(), title.to_string()))
}

async fn probe(app: &AppHandle, live_url: &str) -> Option<(String, String)> {
    let ytdlp = download::get_ytdlp_path(app);
    let mut cmd = download::create_hidden_command(&ytdlp);
    cmd.args(crate::cookies::cookie_args_for(app))
        .args(["--skip-download", "--no-warnings", "--no-playlist", "--print"])
        .arg("%(live_status)s|%(webpage_url)s|%(title)s")
        .arg("--")
        .arg(live_url)
        .kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(90), cmd.output())
        .await
        .ok()?
        .ok()?;
    parse_probe(&String::from_utf8_lossy(&out.stdout))
}

/// How often channels are checked.
const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Background loop: records channels marked "record live streams" as soon as
/// they go live (from the start). Runs for the app's life.
pub async fn run(app: AppHandle) {
    tokio::time::sleep(std::time::Duration::from_secs(45)).await;
    loop {
        if let Err(e) = check_once(&app).await {
            log::warn!("[live] check failed: {e}");
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

async fn check_once(app: &AppHandle) -> Result<(), String> {
    let db = app.state::<Arc<Mutex<Database>>>().inner().clone();
    let feeds = db.lock().map_err(|e| e.to_string())?.live_watch_feeds().map_err(|e| e.to_string())?;
    for (feed_url, channel) in feeds {
        let Some(url) = live_url(&feed_url) else { continue };
        let Some((video_url, title)) = probe(app, &url).await else { continue };
        if record(app, &db, &video_url, &title).await? {
            log::info!("[live] {channel} is live, recording");
            let _ = app.emit(
                "live-recording-started",
                serde_json::json!({ "channel": channel, "title": title }),
            );
        }
    }
    Ok(())
}

/// Queues a from-the-start recording unless this stream is already known.
async fn record(app: &AppHandle, db: &Arc<Mutex<Database>>, url: &str, title: &str) -> Result<bool, String> {
    crate::commands::validate_url(url)?;
    let id = uuid::Uuid::new_v4().to_string();
    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        if db_lock.download_exists_by_url(url, "").map_err(|e| e.to_string())?.is_some() {
            return Ok(false);
        }
        db_lock
            .insert_download_with_source(&id, url, title, "", "live")
            .map_err(|e| e.to_string())?;
        let opts = download::DownloadOptions { live_from_start: true, live_chat: true, ..Default::default() };
        let _ = db_lock.update_download_options(&id, &opts.to_json());
    }
    let dl = app
        .state::<Arc<tokio::sync::Mutex<crate::download::DownloadManager>>>()
        .inner()
        .clone();
    crate::commands::enqueue_download(app.clone(), db.clone(), dl, id, url.to_string(), None).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_urls_from_feeds() {
        assert_eq!(
            live_url("https://www.youtube.com/feeds/videos.xml?channel_id=UCabcdefghijklmnopqrstuv").as_deref(),
            Some("https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv/live")
        );
        assert_eq!(live_url("https://example.com/feed.xml"), None);
        assert_eq!(live_url("https://www.youtube.com/feeds/videos.xml?channel_id=UC%27x"), None);
    }

    #[test]
    fn probe_output() {
        assert_eq!(
            parse_probe("is_live|https://www.youtube.com/watch?v=abc|Radio | 24/7\n"),
            Some(("https://www.youtube.com/watch?v=abc".into(), "Radio | 24/7".into()))
        );
        assert_eq!(parse_probe("is_upcoming|https://www.youtube.com/watch?v=abc|Soon"), None);
        assert_eq!(parse_probe("ERROR: The channel is not currently live"), None);
    }

    #[test]
    fn chat_and_split_paths() {
        let args = live_chat_args("D:/v/%(title)s.%(ext)s", "https://www.youtube.com/watch?v=abc");
        assert!(args.windows(2).any(|w| w == ["--sub-langs", "live_chat"]));
        assert!(args.contains(&"--skip-download".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("https://www.youtube.com/watch?v=abc"));
        assert_eq!(
            split_pattern(Path::new("D:/v/Stream.mp4")).unwrap(),
            Path::new("D:/v/Stream part %02d.mp4")
        );
    }
}
