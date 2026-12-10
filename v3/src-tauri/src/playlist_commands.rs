use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};

use crate::commands::validate_url;
use crate::db::Database;
use crate::download::{self, DownloadManager};

#[tauri::command]
pub async fn get_playlist_info(app: AppHandle, url: String) -> Result<serde_json::Value, String> {
    validate_url(&url)?;
    log::info!("Fetching playlist info for: {}", url);
    let info = download::playlist_info_for(&app, &url)
        .await
        .map_err(|e| {
            log::error!("Playlist fetch error: {}", e);
            e.to_string()
        })?;
    log::info!("Playlist fetched: {} entries", info.entry_count);
    serde_json::to_value(&info).map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri command: each arg is an IPC field
pub async fn start_playlist_download(
    app: AppHandle,
    db: State<'_, Arc<Mutex<Database>>>,
    dl: State<'_, Arc<tokio::sync::Mutex<DownloadManager>>>,
    url: String,
    start_index: Option<usize>,
    end_index: Option<usize>,
    format: Option<String>,
    // Entries the UI already loaded with get_playlist_info; avoids fetching
    // the whole playlist a second time (slow for large playlists).
    entries: Option<Vec<download::PlaylistEntry>>,
    playlist_title: Option<String>,
) -> Result<Vec<String>, String> {
    validate_url(&url)?;
    let playlist_info = match entries.filter(|e| !e.is_empty()) {
        Some(entries) => download::PlaylistInfo {
            id: String::new(),
            title: String::new(),
            entry_count: entries.iter().map(|e| e.index).max().unwrap_or(entries.len()),
            entries,
        },
        None => download::playlist_info_for(&app, &url)
            .await
            .map_err(|e| e.to_string())?,
    };

    let start = start_index.unwrap_or(1).max(1);
    let end = end_index
        .unwrap_or(playlist_info.entry_count)
        .min(playlist_info.entry_count);

    if start > end || start < 1 {
        return Err("Invalid playlist range".to_string());
    }

    // Playlist items go to their own folder (setting, default on) and keep
    // their order through a "NN - " prefix.
    let use_folder = {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        db_lock.get_setting("playlist_folders").ok().flatten().map(|v| v != "false").unwrap_or(true)
    };
    let folder = playlist_title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| Some(playlist_info.title.clone()).filter(|t| !t.trim().is_empty()))
        .map(|t| download::sanitize_folder_name(&t));

    let format_key = format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();

    let mut download_ids = Vec::new();
    let mut entries_to_start: Vec<(String, String)> = Vec::new();

    {
        let db_lock = db.lock().map_err(|e| e.to_string())?;
        let skip_downloaded = db_lock.skip_downloaded();

        for entry in playlist_info.entries.iter() {
            if entry.index < start || entry.index > end {
                continue;
            }
            // Entries may come from the UI: apply the same URL checks as any input.
            if validate_url(&entry.url).is_err() {
                log::warn!("[start_playlist_download] skipping invalid entry URL: {}", entry.url);
                continue;
            }

            // Skip entries that are already downloaded/queued in the same quality
            if db_lock
                .download_exists_by_url(&entry.url, &format_key)
                .unwrap_or(None)
                .is_some()
            {
                continue;
            }
            // Downloaded before (archive survives clearing the history).
            if skip_downloaded && db_lock.archive_contains(&entry.url) {
                continue;
            }

            let id = uuid::Uuid::new_v4().to_string();
            let thumb = entry.thumbnail.clone().unwrap_or_default();
            db_lock
                .insert_download_with_source(&id, &entry.url, &entry.title, &thumb, "playlist")
                .map_err(|e| e.to_string())?;
            db_lock
                .update_download_format(&id, &format_key, &format_key)
                .map_err(|e| e.to_string())?;
            if use_folder {
                let opts = download::DownloadOptions {
                    subfolder: folder.clone(),
                    index: Some(entry.index),
                    ..Default::default()
                };
                db_lock
                    .update_download_options(&id, &opts.to_json())
                    .map_err(|e| e.to_string())?;
            }

            download_ids.push(id.clone());
            entries_to_start.push((id, entry.url.clone()));
        }
    }

    // The global download queue enforces `max_concurrent_downloads`, so every
    // entry can be enqueued right away without spawning hundreds of yt-dlp processes.
    let fmt = if format_key.is_empty() { None } else { Some(format_key) };
    for (id, url) in entries_to_start {
        if let Err(e) = crate::commands::enqueue_download(
            app.clone(),
            db.inner().clone(),
            dl.inner().clone(),
            id.clone(),
            url,
            fmt.clone(),
        )
        .await
        {
            log::warn!("[start_playlist_download] failed to enqueue {}: {}", id, e);
        }
    }

    Ok(download_ids)
}
