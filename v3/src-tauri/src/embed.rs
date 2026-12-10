//! Adds a transcript (or its translation) to a video with ffmpeg; the
//! original file is never changed.
//! - Soft track (default): streams are copied, so it takes seconds and keeps
//!   the quality; players can turn the subtitles on and off.
//! - Burned in: the text is drawn into the picture (re-encoded with x264), for
//!   TVs and players that ignore subtitle tracks. Slower; progress is sent as
//!   "embed-progress" events.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::Database;
use crate::download;

/// ISO 639-2 code for the subtitle track (players show it as the language).
pub fn iso639_2(code: &str) -> &'static str {
    let base = code.split(['-', '_']).next().unwrap_or("").to_lowercase();
    match base.as_str() {
        "en" => "eng",
        "ar" => "ara",
        "cs" => "ces",
        "de" => "deu",
        "es" => "spa",
        "fa" => "fas",
        "fr" => "fra",
        "hi" => "hin",
        "id" => "ind",
        "it" => "ita",
        "ja" => "jpn",
        "ko" => "kor",
        "nl" => "nld",
        "pl" => "pol",
        "pt" => "por",
        "ru" => "rus",
        "th" => "tha",
        "tr" => "tur",
        "uk" => "ukr",
        "vi" => "vie",
        "zh" => "zho",
        "be" => "bel",
        "bg" => "bul",
        "da" => "dan",
        "el" => "ell",
        "fi" => "fin",
        "he" => "heb",
        "hu" => "hun",
        "kk" => "kaz",
        "no" | "nb" => "nor",
        "ro" => "ron",
        "sk" => "slk",
        "sv" => "swe",
        _ => "und",
    }
}

/// Container decisions: (output extension, subtitle codec).
/// MP4/MOV only carry `mov_text`; anything else becomes MKV with SRT.
pub fn container_for(video: &Path) -> (String, &'static str) {
    let ext = video
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" | "mov" => (ext, "mov_text"),
        _ => ("mkv".to_string(), "srt"),
    }
}

/// `clip.ru.mp4` next to the video; `clip.ru (2).mp4` if that exists.
pub fn output_path(video: &Path, code: &str, ext: &str) -> Option<PathBuf> {
    let dir = video.parent()?;
    let stem = video.file_stem()?.to_string_lossy().to_string();
    let tag = if code.is_empty() { "subs".to_string() } else { code.to_lowercase() };
    let first = dir.join(format!("{stem}.{tag}.{ext}"));
    if !first.exists() {
        return Some(first);
    }
    (2..100)
        .map(|n| dir.join(format!("{stem}.{tag} ({n}).{ext}")))
        .find(|p| !p.exists())
}

/// How many subtitle streams the video already has (so the new one gets the
/// right `-metadata:s:s:N`).
async fn subtitle_stream_count(ffprobe: &str, video: &Path) -> usize {
    let out = download::create_hidden_command(ffprobe)
        .args(["-v", "error", "-select_streams", "s", "-show_entries", "stream=index", "-of", "csv=p=0"])
        .arg(video)
        .output()
        .await;
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count(),
        _ => 0,
    }
}

/// Container for burned-in output: MP4 (H.264); audio is copied when the
/// source is already MP4/MOV, otherwise re-encoded to AAC.
pub fn burn_audio_copy(video: &Path) -> bool {
    matches!(container_for(video).1, "mov_text")
}

/// ffmpeg `-progress` line `out_time_us=12345678` -> seconds.
pub fn progress_seconds(line: &str) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        "out_time_us" | "out_time_ms" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        _ => None,
    }
}

async fn duration_seconds(ffprobe: &str, video: &Path) -> Option<f64> {
    let out = download::create_hidden_command(ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(video)
        .output()
        .await
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Adds transcript `id` to `video` (a track, or burned in); returns the new file.
#[tauri::command]
pub async fn embed_transcript(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    id: String,
    video: String,
    burn: Option<bool>,
) -> Result<String, String> {
    let video = PathBuf::from(video.trim());
    if !video.is_file() {
        return Err("video_not_found".into());
    }
    let (text, segments, language) = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let (_, _, text, segments) = db_lock
            .get_transcript_content(&id)
            .map_err(|e| e.to_string())?
            .ok_or("not_found")?;
        let language = db_lock.get_transcript_language(&id).unwrap_or_default();
        (text, segments, language)
    };
    let srt = crate::transcription_commands::render_transcript(&text, &segments, "srt")?;

    let temp_dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let srt_name = format!("embed-{}.srt", uuid::Uuid::new_v4().simple());
    let srt_path = temp_dir.join(&srt_name);
    std::fs::write(&srt_path, srt).map_err(|e| e.to_string())?;

    if burn.unwrap_or(false) {
        let result = burn_in(&app, &id, &video, &temp_dir, &srt_name, &language).await;
        let _ = std::fs::remove_file(&srt_path);
        return result.map(|p| p.to_string_lossy().to_string());
    }

    let (ext, codec) = container_for(&video);
    let out = output_path(&video, &language, &ext).ok_or("no_free_name")?;
    let existing = subtitle_stream_count(&download::get_ffprobe_path(&app), &video).await;
    let lang = iso639_2(&language);

    let result = download::create_hidden_command(&download::get_ffmpeg_path(&app))
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&video)
        .arg("-i")
        .arg(&srt_path)
        .args(["-map", "0", "-map", "1:0", "-c", "copy", "-c:s", codec])
        .arg(format!("-metadata:s:s:{existing}"))
        .arg(format!("language={lang}"))
        .arg(&out)
        .output()
        .await;
    let _ = std::fs::remove_file(&srt_path);

    match result {
        Ok(o) if o.status.success() => Ok(out.to_string_lossy().to_string()),
        Ok(o) => {
            let _ = std::fs::remove_file(&out);
            let err = String::from_utf8_lossy(&o.stderr);
            let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed");
            Err(last.chars().take(300).collect())
        }
        Err(e) => Err(format!("ffmpeg: {e}")),
    }
}

/// Draws the subtitles into the picture. ffmpeg runs inside `temp_dir` so
/// the subtitles filter gets a bare file name (no path escaping).
async fn burn_in(
    app: &AppHandle,
    id: &str,
    video: &Path,
    temp_dir: &Path,
    srt_name: &str,
    language: &str,
) -> Result<PathBuf, String> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let tag = if language.is_empty() { "subs".to_string() } else { format!("{}-burned", language.to_lowercase()) };
    let out = output_path(video, &tag, "mp4").ok_or("no_free_name")?;
    let total = duration_seconds(&download::get_ffprobe_path(app), video).await.unwrap_or(0.0);
    let filter = format!("subtitles={srt_name}:force_style='Fontsize=20,Outline=2,Shadow=0'");

    let mut cmd = download::create_hidden_command(&download::get_ffmpeg_path(app));
    cmd.current_dir(temp_dir)
        .args(["-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y", "-i"])
        .arg(video)
        .args(["-map", "0:v:0", "-map", "0:a?", "-vf", &filter])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"]);
    if burn_audio_copy(video) {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    cmd.args(["-movflags", "+faststart"])
        .arg(&out)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| format!("ffmpeg: {e}"))?;

    let stdout = child.stdout.take().ok_or("ffmpeg: no output")?;
    let stderr = child.stderr.take().ok_or("ffmpeg: no output")?;
    let err_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut last = String::new();
        while let Ok(Some(l)) = lines.next_line().await {
            if !l.trim().is_empty() {
                last = l;
            }
        }
        last
    });
    let mut lines = BufReader::new(stdout).lines();
    let mut reported = -1.0f64;
    while let Ok(Some(line)) = lines.next_line().await {
        if let (Some(secs), true) = (progress_seconds(&line), total > 0.0) {
            let p = (secs / total * 100.0).clamp(0.0, 99.0);
            if p - reported >= 1.0 {
                reported = p;
                let _ = app.emit("embed-progress", serde_json::json!({ "id": id, "progress": p }));
            }
        }
    }
    let status = child.wait().await.map_err(|e| format!("ffmpeg: {e}"))?;
    let last = err_task.await.unwrap_or_default();
    if status.success() {
        let _ = app.emit("embed-progress", serde_json::json!({ "id": id, "progress": 100.0 }));
        Ok(out)
    } else {
        let _ = std::fs::remove_file(&out);
        Err(if last.is_empty() { "ffmpeg failed".into() } else { last.chars().take(300).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burn_in_helpers() {
        assert!(burn_audio_copy(Path::new("a.mp4")));
        assert!(!burn_audio_copy(Path::new("a.webm")));
        assert_eq!(progress_seconds("out_time_us=2500000"), Some(2.5));
        assert_eq!(progress_seconds("out_time_ms=1000000"), Some(1.0));
        assert_eq!(progress_seconds("frame=12"), None);
        assert_eq!(progress_seconds("out_time_us=N/A"), None);
    }

    #[test]
    fn languages_and_containers() {
        assert_eq!(iso639_2("ru"), "rus");
        assert_eq!(iso639_2("pt-br"), "por");
        assert_eq!(iso639_2("zh-TW"), "zho");
        assert_eq!(iso639_2(""), "und");
        assert_eq!(container_for(Path::new("a/b.MP4")), ("mp4".to_string(), "mov_text"));
        assert_eq!(container_for(Path::new("a/b.webm")), ("mkv".to_string(), "srt"));
        assert_eq!(container_for(Path::new("a/b.mkv")), ("mkv".to_string(), "srt"));
    }

    #[test]
    fn output_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("ytdl-embed-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("clip.mp4");
        std::fs::write(&video, b"x").unwrap();
        assert_eq!(output_path(&video, "RU", "mp4").unwrap(), dir.join("clip.ru.mp4"));
        std::fs::write(dir.join("clip.ru.mp4"), b"y").unwrap();
        assert_eq!(output_path(&video, "ru", "mp4").unwrap(), dir.join("clip.ru (2).mp4"));
        assert_eq!(output_path(&video, "", "mkv").unwrap(), dir.join("clip.subs.mkv"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
