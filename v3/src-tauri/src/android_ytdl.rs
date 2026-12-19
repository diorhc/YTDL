//! Embedded yt-dlp on Android via the Kotlin `YtdlPlugin` (youtubedl-android).
//!
//! Replaces the Termux bridge when available: same yt-dlp arguments, same
//! progress tracker and error classifier as desktop, but the process runs
//! inside the app. Termux stays as a fallback if the plugin fails to init.

use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};

use crate::download::{self, DownloadProgress, ProgressTracker};
use crate::error::{AppError, AppResult};

pub struct Ytdl(PluginHandle<Wry>);

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("ytdl")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.ytdl.desktop", "YtdlPlugin")?;
            app.manage(Ytdl(handle));
            Ok(())
        })
        .build()
}

#[derive(Debug, Clone, Deserialize)]
pub struct Status {
    pub ready: bool,
    pub error: Option<String>,
    pub version: Option<String>,
}

static STATUS: tokio::sync::OnceCell<Status> = tokio::sync::OnceCell::const_new();

fn plugin(app: &AppHandle) -> Option<&PluginHandle<Wry>> {
    app.try_state::<Ytdl>().map(|s| &s.inner().0)
}

/// Embedded yt-dlp status (waits for the one-time unpack on first call).
pub async fn status(app: &AppHandle) -> Status {
    STATUS
        .get_or_init(|| async {
            match plugin(app) {
                Some(p) => p
                    .run_mobile_plugin_async::<Status>("status", ())
                    .await
                    .unwrap_or_else(|e| Status { ready: false, error: Some(e.to_string()), version: None }),
                None => Status { ready: false, error: Some("plugin not registered".into()), version: None },
            }
        })
        .await
        .clone()
}

pub async fn is_ready(app: &AppHandle) -> bool {
    status(app).await.ready
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RunArgs {
    id: String,
    args: Vec<String>,
    on_line: Channel<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunOutput {
    out: String,
    #[allow(dead_code)]
    err: Option<String>,
}

#[derive(Deserialize)]
struct LineMsg {
    line: String,
}

/// Run yt-dlp inside the app. `on_line` receives every stdout line.
async fn run(
    app: &AppHandle,
    id: &str,
    args: Vec<String>,
    on_line: impl Fn(String) + Send + Sync + 'static,
) -> AppResult<String> {
    let p = plugin(app).ok_or_else(|| AppError::YtDlp("Embedded yt-dlp plugin missing".into()))?;
    let channel = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            if let Ok(msg) = serde_json::from_str::<LineMsg>(&json) {
                on_line(msg.line);
            }
        }
        Ok(())
    });
    let result = p
        .run_mobile_plugin_async::<RunOutput>(
            "run",
            RunArgs { id: id.to_string(), args, on_line: channel },
        )
        .await;
    match result {
        Ok(out) => Ok(out.out),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("CANCELLED") || msg.contains("Download cancelled") {
                Err(AppError::Cancelled)
            } else {
                // Keep the meaningful "ERROR:" part for the classifier / UI.
                let reason = msg
                    .lines()
                    .filter(|l| l.contains("ERROR"))
                    .last()
                    .map(str::to_string)
                    .unwrap_or(msg);
                Err(AppError::Download(reason))
            }
        }
    }
}

pub async fn cancel(app: &AppHandle, id: &str) {
    if let Some(p) = plugin(app) {
        let _ = p
            .run_mobile_plugin_async::<serde_json::Value>("cancel", serde_json::json!({ "id": id }))
            .await;
    }
}

pub async fn update(app: &AppHandle) -> Result<String, String> {
    let p = plugin(app).ok_or("Embedded yt-dlp plugin missing")?;
    let v: serde_json::Value = p
        .run_mobile_plugin_async("update", ())
        .await
        .map_err(|e| e.to_string())?;
    Ok(v["version"].as_str().unwrap_or("").to_string())
}

/// Opens the system installer for a verified APK (see `app_update`).
pub async fn install_apk(app: &AppHandle, path: &str) -> Result<String, String> {
    let p = plugin(app).ok_or("Embedded plugin missing")?;
    let v: serde_json::Value = p
        .run_mobile_plugin_async("installApk", serde_json::json!({ "path": path }))
        .await
        .map_err(|e| e.to_string())?;
    Ok(v["status"].as_str().unwrap_or_default().to_string())
}

pub async fn take_shared_text(app: &AppHandle) -> Option<String> {
    let p = plugin(app)?;
    let v: serde_json::Value = p.run_mobile_plugin_async("takeSharedText", ()).await.ok()?;
    v["text"].as_str().map(str::to_string)
}

/// Prepends the stored sign-in (a cookies.txt; browsers don't exist here).
fn with_cookies(app: &AppHandle, mut args: Vec<String>) -> Vec<String> {
    args.splice(0..0, crate::cookies::cookie_args_for(app));
    args
}

/// Runs yt-dlp with the stored sign-in and returns its stdout.
pub async fn run_quiet(app: &AppHandle, tag: &str, args: Vec<String>) -> AppResult<String> {
    let id = format!("{}-{}", tag, uuid::Uuid::new_v4());
    run(app, &id, with_cookies(app, args), |_| {}).await
}

/// Runs a yt-dlp `-j`/`-J` command and parses its JSON output.
pub async fn json(app: &AppHandle, tag: &str, args: Vec<String>) -> AppResult<serde_json::Value> {
    let out = run_quiet(app, tag, args).await?;
    serde_json::from_str(out.trim())
        .map_err(|e| AppError::YtDlp(format!("Failed to parse yt-dlp JSON: {}", e)))
}

/// `yt-dlp -J` for one video, parsed with the shared desktop parser.
pub async fn video_info(app: &AppHandle, url: &str) -> AppResult<download::VideoInfo> {
    let id = format!("info-{}", uuid::Uuid::new_v4());
    let out = run(
        app,
        &id,
        with_cookies(app, vec!["-J".into(), "--no-warnings".into(), "--no-playlist".into(), url.into()]),
        |_| {},
    )
    .await?;
    let json: serde_json::Value = serde_json::from_str(out.trim())
        .map_err(|e| AppError::YtDlp(format!("Failed to parse yt-dlp JSON: {}", e)))?;
    download::parse_video_info_json(&json)
}

pub async fn playlist_info(app: &AppHandle, url: &str) -> AppResult<download::PlaylistInfo> {
    let id = format!("playlist-{}", uuid::Uuid::new_v4());
    let out = run(
        app,
        &id,
        with_cookies(app, vec!["-J".into(), "--flat-playlist".into(), "--no-warnings".into(), url.into()]),
        |_| {},
    )
    .await?;
    let json: serde_json::Value = serde_json::from_str(out.trim())
        .map_err(|e| AppError::YtDlp(format!("Failed to parse yt-dlp JSON: {}", e)))?;
    Ok(download::parse_playlist_json(&json))
}

/// Android counterpart of `download::run_download`: same arguments (minus
/// ffmpeg location, which the library sets), same progress/merging/path logic.
#[allow(clippy::too_many_arguments)]
pub async fn run_download(
    app: &AppHandle,
    url: &str,
    output_template: &str,
    format_args: &[String],
    extra_args: &[String],
    progress_tx: tokio::sync::mpsc::Sender<DownloadProgress>,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    download_id: String,
) -> AppResult<String> {
    let mut args = download::base_download_args(output_template);
    args.extend(format_args.iter().cloned());
    args.extend(extra_args.iter().cloned());
    // No "--" here: the library appends --ffmpeg-location to the options, and
    // yt-dlp would read it as a link. YtdlPlugin.kt puts "--" before the link.
    args.push(url.to_string());

    // Shared, synchronous line handler (called from the plugin channel).
    let state = Arc::new(Mutex::new((ProgressTracker::default(), false)));
    let id_for_lines = download_id.clone();
    let on_line = move |line: String| {
        let Ok(mut guard) = state.lock() else { return };
        let (tracker, post) = &mut *guard;
        if tracker.observe_layout(&line) {
            return;
        }
        if let Some((overall, speed, eta)) = tracker.observe_progress(&line) {
            let _ = progress_tx.try_send(DownloadProgress {
                id: id_for_lines.clone(),
                progress: overall,
                speed,
                eta,
                status: "downloading".into(),
            });
        }
        if !*post && (tracker.all_streams_done() || download::is_post_processing_line(&line)) {
            *post = true;
            let _ = progress_tx.try_send(DownloadProgress {
                id: id_for_lines.clone(),
                progress: 100.0,
                speed: String::new(),
                eta: String::new(),
                status: "merging".into(),
            });
        }
    };

    // Keep the plugin call alive on cancel: dropping it makes Tauri panic when
    // the plugin later delivers its "CANCELLED" response to a closed channel.
    let fut = run(app, &download_id, args, on_line);
    tokio::pin!(fut);
    tokio::select! {
        result = &mut fut => {
            let out = result?;
            let path = out
                .lines()
                .filter_map(download::extract_output_file_path_from_line)
                .last()
                .unwrap_or_else(|| download_id.clone());
            Ok(path)
        }
        _ = download::wait_until_cancelled(cancel_rx) => {
            cancel(app, &download_id).await;
            let _ = fut.await; // receive the plugin's CANCELLED rejection
            Err(AppError::Cancelled)
        }
    }
}

/// Where embedded downloads land before `publish` moves them into
/// Download/YTDL via MediaStore (app-private, needs no storage permission).
pub fn staging_dir(app: &AppHandle) -> Option<String> {
    use tauri::Manager;
    let dir = app.path().app_local_data_dir().ok()?.join("staging");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.to_string_lossy().to_string())
}

/// Moves a finished download from `root` (the staging dir) to the shared
/// Download/YTDL folder, keeping its subfolder; returns the final path.
pub async fn publish(app: &AppHandle, path: &str, root: &str) -> String {
    let Some(p) = plugin(app) else { return path.to_string() };
    match p
        .run_mobile_plugin_async::<serde_json::Value>(
            "publish",
            serde_json::json!({ "path": path, "root": root }),
        )
        .await
    {
        Ok(v) => v["path"].as_str().unwrap_or(path).to_string(),
        Err(e) => {
            log::warn!("[android] publish failed: {}", e);
            path.to_string()
        }
    }
}
