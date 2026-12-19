pub mod commands;
pub mod archive;
pub mod cookies;
pub mod applog;
pub mod db;
pub mod diagnostics;
pub mod deeplink;
pub mod download;
pub mod embed;
pub mod error;
pub mod playlist_commands;
pub mod rss;
pub mod rss_scheduler;
pub mod settings;
pub mod transcription_commands;
pub mod tool_install_commands;
pub mod android_commands;
pub mod desktop_shell;
pub mod shell_strings;
pub mod remote;
pub mod subtitles;
pub mod translate;
pub mod offline_translate;
pub mod live_watch;
pub mod secrets;
pub mod app_update;
pub mod thumbnails;
#[cfg(target_os = "android")]
pub mod android_bridge;
#[cfg(target_os = "android")]
pub mod android_ytdl;

use std::collections::HashMap;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Initialize logging backend.
    // On Android: android_logger sends log::* output to logcat.
    // On desktop: env_logger sends log::* output to stderr.
    // stderr (desktop) / logcat (Android), plus recent lines in memory for
    // the diagnostics report.
    applog::init();

    let builder = tauri::Builder::default();

    // Only one instance may run: two processes on the same SQLite database
    // can hide each other's WAL writes (seen in testing: downloads finished in
    // one instance were invisible to the other). A second launch just focuses
    // the existing window. Must be the first plugin registered.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));

    // ytdl:// links (YouTube+ "by YTDL"). Registered right after
    // single-instance so a link that starts a second process reaches this one.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_deep_link::init());

    let builder = builder
        .manage(deeplink::PendingLink::default())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_store::Builder::default().build());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ));

    // Embedded yt-dlp (youtubedl-android) — replaces the Termux bridge.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android_ytdl::init());
    #[cfg(target_os = "ios")]
    let builder = builder;

    builder
        .setup(|app| {
            log::info!("[YTDL] setup() starting...");

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            deeplink::init(app);

            let app_data = app
                .path()
                .app_data_dir()
                .map_err(|e| {
                    log::error!("[YTDL] Failed to resolve app data dir: {}", e);
                    format!("Failed to resolve app data dir: {}", e)
                })?;
            
            log::info!("[YTDL] app_data_dir resolved: {}", app_data.display());

            // Try to create app data directory
            if let Err(e) = std::fs::create_dir_all(&app_data) {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    log::error!("[YTDL] Permission denied creating app data dir: {}", app_data.display());
                    return Err(format!(
                        "Permission denied when creating app data directory '{}'. Please check app permissions.",
                        app_data.display()
                    ).into());
                }
                log::error!("[YTDL] Failed to create app data dir: {}", e);
                return Err(format!("Failed to create app data directory: {}", e).into());
            }

            log::info!("App data directory: {}", app_data.display());

            // Initialize database
            let db_path = app_data.join("ytdl.db");
            log::info!("[YTDL] Opening database at: {}", db_path.display());
            let database = db::Database::new(&db_path).map_err(|e| {
                log::error!("[YTDL] Database open failed: {}", e);
                e
            })?;
            database.migrate().map_err(|e| {
                log::error!("[YTDL] Database migration failed: {}", e);
                e
            })?;
            // Old versions kept the OpenAI key in the database file
            if let Err(e) = database.migrate_secrets() {
                log::warn!("[YTDL] Could not move secrets to the password store: {}", e);
            }
            log::info!("[YTDL] Database ready");

            // Downloads that were running when the app quit can't report back:
            // they become paused, and (setting "resume_on_start", on by default)
            // go back into the queue once the app is up. yt-dlp --continue picks
            // up the partial files.
            let interrupted = match database.reset_interrupted_downloads() {
                Ok(ids) => {
                    if !ids.is_empty() {
                        log::info!("[YTDL] {} downloads were interrupted", ids.len());
                    }
                    ids
                }
                Err(e) => {
                    log::warn!("[YTDL] Failed to reset interrupted downloads: {}", e);
                    Vec::new()
                }
            };
            let resume_on_start = database
                .get_setting("resume_on_start")
                .ok()
                .flatten()
                .map(|v| v != "false")
                .unwrap_or(true);

            // Persisted RSS interval (minutes). Defaults to 60.
            let rss_interval: u64 = database
                .get_setting("rss_check_interval")
                .ok()
                .flatten()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(60);

            #[cfg(any(target_os = "android", target_os = "ios"))]
            {
                // On Android, Termux downloads to shared storage (/sdcard/Download/YTDL).
                // The default download_path MUST point there so Termux can write files
                // and our app can read them. Using app_data_dir would be inaccessible
                // to Termux due to Android's per-app data isolation.
                #[cfg(target_os = "android")]
                let mobile_download_dir = std::path::PathBuf::from(
                    download::android_shared_download_dir()
                );
                #[cfg(not(target_os = "android"))]
                let mobile_download_dir = app_data.join("downloads").join("YTDL");

                match std::fs::create_dir_all(&mobile_download_dir) {
                    Ok(()) => {
                        if database.get_setting("download_path")?.is_none() {
                            database.save_setting(
                                "download_path",
                                &mobile_download_dir.to_string_lossy(),
                            )?;
                        }
                        log::info!("Mobile download directory: {}", mobile_download_dir.display());
                    }
                    Err(e) => {
                        log::warn!("Failed to create mobile download directory '{}': {}. Using fallback.", mobile_download_dir.display(), e);
                        // Fallback: store the desired path anyway — Termux mkdir will
                        // create it when the first download runs.
                        if database.get_setting("download_path")?.is_none() {
                            database.save_setting(
                                "download_path",
                                &mobile_download_dir.to_string_lossy(),
                            )?;
                        }
                    }
                }
            }

            // Tools folder goes first on PATH for yt-dlp (finds bundled Deno/ffmpeg).
            download::set_tools_dir(download::get_binary_dir(app.handle()));

            app.manage(std::sync::Arc::new(std::sync::Mutex::new(database)));

            // Initialize download manager
            let download_mgr = download::DownloadManager::new();
            app.manage(std::sync::Arc::new(tokio::sync::Mutex::new(download_mgr)));

            // Initialize RSS scheduler
            let rss_scheduler = rss_scheduler::RssScheduler::new();
            app.manage(std::sync::Arc::new(tokio::sync::Mutex::new(rss_scheduler)));

            // Initialize active transcription cancellation tokens
            let transcription_jobs: std::sync::Arc<
                tokio::sync::Mutex<
                    HashMap<String, tokio::sync::watch::Sender<bool>>,
                >,
            > = std::sync::Arc::new(tokio::sync::Mutex::new(HashMap::new()));
            app.manage(transcription_jobs);
            app.manage(remote::RemoteHandle::default());

            if resume_on_start && !interrupted.is_empty() {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    // Let the window load first so the queue shows up live.
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let n = commands::resume_ids(&handle, interrupted).await;
                    log::info!("[YTDL] Resumed {} interrupted downloads", n);
                });
            }

            // Notice sleep/wake so silent downloads restart quickly after it.
            tauri::async_runtime::spawn(download::watch_for_sleep());
            // Record watched channels when they go live.
            tauri::async_runtime::spawn(live_watch::run(app.handle().clone()));

            // Start RSS scheduler in background
            let app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let scheduler = app_handle.state::<std::sync::Arc<tokio::sync::Mutex<rss_scheduler::RssScheduler>>>();
                let scheduler = scheduler.lock().await;
                scheduler.set_interval(rss_interval).await;
                scheduler.start(app_handle.clone()).await;
            });

            #[cfg(desktop)]
            if let Err(e) = desktop_shell::setup_tray(app.handle()) {
                log::warn!("[YTDL] Tray icon unavailable: {}", e);
            }

            log::info!("YTDL v{} started", env!("CARGO_PKG_VERSION"));
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            desktop_shell::handle_window_event(window, event);
            #[cfg(not(desktop))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_video_info,
            cookies::detect_browsers,
            commands::archive_count,
            commands::archive_clear,
            cookies::validate_cookies_file,
            remote::remote_start,
            remote::remote_stop,
            remote::remote_reset,
            playlist_commands::get_playlist_info,
            commands::start_download,
            playlist_commands::start_playlist_download,
            commands::pause_download,
            commands::resume_download,
            commands::cancel_download,
            commands::retry_download,
            commands::delete_download,
            commands::get_downloads,
            commands::get_settings,
            commands::save_setting,
            commands::select_directory,
            commands::get_feeds,
            commands::add_feed,
            commands::remove_feed,
            commands::check_feed,
            transcription_commands::start_transcription,
            transcription_commands::get_transcripts,
            transcription_commands::export_transcript,
            translate::translate_transcript,
            commands::set_feed_watch_live,
            translate::offline_translation_progress,
            translate::finish_offline_translation,
            offline_translate::translation_model_file,
            offline_translate::offline_translation_languages,
            offline_translate::offline_models_size,
            offline_translate::clear_offline_models,
            transcription_commands::save_subtitles_next_to_source,
            transcription_commands::delete_transcript,
            transcription_commands::check_openai_transcription_api,
            transcription_commands::install_local_transcription,
            tool_install_commands::check_ytdlp,
            tool_install_commands::check_ffmpeg,
            tool_install_commands::install_ytdlp,
            tool_install_commands::install_ffmpeg,
            tool_install_commands::get_ytdlp_version,
            tool_install_commands::get_ytdlp_latest_version,
            tool_install_commands::update_ytdlp,
            tool_install_commands::get_ffmpeg_version,
            tool_install_commands::check_ffmpeg_update,
            tool_install_commands::update_ffmpeg,
            thumbnails::get_thumbnail,
            app_update::check_android_update,
            app_update::install_android_update,
            commands::get_platform,
            commands::take_shared_url,
            diagnostics::run_diagnostics,
            remote::remote_file_link,
            embed::embed_transcript,
            diagnostics::save_diagnostics_report,
            shell_strings::set_shell_strings,
            tool_install_commands::get_app_version,
            tool_install_commands::get_binary_info,
            commands::open_external,
            commands::open_path,
            commands::reveal_path,
            // RSS Scheduler
            commands::set_rss_check_interval,
            commands::get_rss_check_interval,
            commands::check_all_rss_feeds,
            commands::mark_feed_item_watched,
            commands::update_feed_settings,
            // Stream proxy
            commands::get_stream_url,
            // Batch operations
            commands::pause_all_downloads,
            commands::resume_all_downloads,
            commands::cancel_all_downloads,
            commands::set_download_priority,
            // Export
            commands::export_downloads,
            // Android / Termux
            android_commands::get_android_info,
            android_commands::open_termux,
            android_commands::open_termux_install_page,
            android_commands::launch_termux_setup,
            android_commands::termux_download,
            android_commands::request_storage_permission,
            tool_install_commands::probe_ytdlp,
            tool_install_commands::check_deno,
            tool_install_commands::install_deno,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            log::error!("Fatal: failed to start YTDL: {}", e);
            eprintln!("Error while running YTDL: {}", e);
            // IMPORTANT: Do NOT call std::process::exit() on Android!
            // It kills the JVM process silently (SIGKILL in logcat, no Java trace).
            // A panic! at least unwinds the stack and produces a visible crash trace
            // that the Kotlin UncaughtExceptionHandler can capture.
            panic!("YTDL failed to start: {}", e);
        });
}
