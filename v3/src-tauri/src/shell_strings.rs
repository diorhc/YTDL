//! Translated labels for UI the Rust side draws outside the WebView: the tray
//! menu and OS notifications. The frontend owns all translations and pushes
//! the current language's strings here whenever the language changes.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use tauri::AppHandle;

fn store() -> &'static RwLock<HashMap<String, String>> {
    static STORE: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// English defaults, used until the frontend has sent its strings.
fn fallback(key: &str) -> &'static str {
    match key {
        "shell.show" => "Show YTDL",
        "shell.pauseAll" => "Pause all",
        "shell.resumeAll" => "Resume all",
        "shell.quit" => "Quit",
        "shell.downloadComplete" => "Download complete",
        "shell.downloadFailed" => "Download failed",
        "shell.newVideosTitle" => "New videos available",
        "shell.newVideosBody" => "New videos from your subscriptions: {{count}}",
        _ => "",
    }
}

/// The translated label for `key`.
pub fn get(key: &str) -> String {
    store()
        .read()
        .ok()
        .and_then(|m| m.get(key).filter(|v| !v.is_empty()).cloned())
        .unwrap_or_else(|| fallback(key).to_string())
}

/// `get` with `{{count}}` filled in.
pub fn get_count(key: &str, count: usize) -> String {
    get(key).replace("{{count}}", &count.to_string())
}

/// Store the strings and relabel the tray menu.
#[tauri::command]
pub fn set_shell_strings(app: AppHandle, strings: HashMap<String, String>) {
    if let Ok(mut map) = store().write() {
        // Only accept known keys with sane lengths.
        for (k, v) in strings {
            if k.starts_with("shell.") && v.chars().count() <= 200 {
                map.insert(k, v);
            }
        }
    }
    #[cfg(desktop)]
    crate::desktop_shell::relabel_tray(&app);
    #[cfg(not(desktop))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english_and_fills_count() {
        assert_eq!(get("shell.quit"), "Quit");
        assert_eq!(
            get_count("shell.newVideosBody", 3),
            "New videos from your subscriptions: 3"
        );
        assert_eq!(get("shell.unknown"), "");
    }
}
