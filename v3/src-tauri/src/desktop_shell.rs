//! Desktop integration: tray icon, taskbar progress and "close to tray".
//! Everything here is a no-op on Android/iOS.

use tauri::AppHandle;

#[cfg(desktop)]
use std::sync::{Arc, Mutex};
#[cfg(desktop)]
use tauri::Manager;

#[cfg(desktop)]
use crate::db::Database;
#[cfg(desktop)]
use crate::download::DownloadManager;

#[cfg(desktop)]
const TRAY_ID: &str = "ytdl-tray";

/// Show taskbar progress (Windows taskbar / macOS dock / Linux launcher)
/// and a tray tooltip summarising active downloads.
pub async fn refresh_progress(app: &AppHandle) {
    #[cfg(desktop)]
    {
        use tauri::window::{ProgressBarState, ProgressBarStatus};

        let (running, queued, avg) = {
            let dl = app.state::<Arc<tokio::sync::Mutex<DownloadManager>>>();
            let dm = dl.lock().await;
            dm.summary()
        };

        if let Some(window) = app.get_webview_window("main") {
            let state = if running > 0 {
                ProgressBarState {
                    status: Some(ProgressBarStatus::Normal),
                    progress: Some(avg.round().clamp(0.0, 100.0) as u64),
                }
            } else if queued > 0 {
                ProgressBarState {
                    status: Some(ProgressBarStatus::Indeterminate),
                    progress: None,
                }
            } else {
                ProgressBarState { status: Some(ProgressBarStatus::None), progress: None }
            };
            let _ = window.set_progress_bar(state);
        }

        if let Some(tray) = app.tray_by_id(TRAY_ID) {
            let tip = if running > 0 {
                format!("YTDL — {} downloading · {:.0}%", running, avg)
            } else if queued > 0 {
                format!("YTDL — {} queued", queued)
            } else {
                "YTDL".to_string()
            };
            let _ = tray.set_tooltip(Some(tip));
        }
    }
    #[cfg(not(desktop))]
    let _ = app;
}

#[cfg(desktop)]
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The tray menu in the current UI language (see shell_strings).
#[cfg(desktop)]
fn build_tray_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use crate::shell_strings::get;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};

    let show = MenuItem::with_id(app, "show", get("shell.show"), true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause_all", get("shell.pauseAll"), true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume_all", get("shell.resumeAll"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", get("shell.quit"), true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&show, &sep1, &pause, &resume, &sep2, &quit])
}

/// Rebuild the tray menu after the UI language changed.
#[cfg(desktop)]
pub fn relabel_tray(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Create the tray icon with a small menu. Desktop only.
#[cfg(desktop)]
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let menu = build_tray_menu(app)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("YTDL")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "pause_all" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::commands::pause_all(&app).await;
                });
            }
            "resume_all" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::commands::resume_all(&app).await;
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// With "close to tray" on, closing the window hides it; downloads keep
/// running and the tray icon brings it back. Quit from the tray menu.
#[cfg(desktop)]
pub fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        let close_to_tray = window
            .app_handle()
            .try_state::<Arc<Mutex<Database>>>()
            .and_then(|db| db.lock().ok().and_then(|d| d.get_setting("close_to_tray").ok().flatten()))
            .is_some_and(|v| v == "true");
        if close_to_tray && window.app_handle().tray_by_id(TRAY_ID).is_some() {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}
