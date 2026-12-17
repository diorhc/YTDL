//! Signing in to sites through cookies.
//!
//! yt-dlp can read the cookies of a browser the user is already signed in to
//! (`--cookies-from-browser`) or a Netscape `cookies.txt` export (`--cookies`).
//! Every yt-dlp call that talks to a site (metadata, playlists, downloads,
//! stream URLs) takes its cookie arguments from here, so signing in once works
//! everywhere instead of only for the final download.

use std::path::Path;
use std::sync::{Arc, Mutex};

use tauri::Manager;

use crate::db::Database;

/// Settings keys.
pub const BROWSER_KEY: &str = "browser_cookies";
pub const FILE_KEY: &str = "cookies_file";

/// yt-dlp arguments for the stored choice. A cookies file wins over a browser
/// because the user picked it explicitly; a file that disappeared is ignored
/// rather than failing every download.
pub fn cookie_args(browser: &str, file: &str) -> Vec<String> {
    let file = file.trim();
    if !file.is_empty() && Path::new(file).is_file() {
        return vec!["--cookies".into(), file.into()];
    }
    let browser = browser.trim();
    if !browser.is_empty() && browser != "none" && !cfg!(target_os = "android") {
        return vec!["--cookies-from-browser".into(), browser.into()];
    }
    Vec::new()
}

/// Settings keys for how yt-dlp reaches sites.
pub const PROXY_KEY: &str = "proxy";
pub const IMPERSONATE_KEY: &str = "impersonate";

/// A proxy URL yt-dlp accepts: http(s)/socks with a host, nothing that could
/// be read as another flag. Returns the cleaned value.
pub fn valid_proxy(raw: &str) -> Option<String> {
    let v = raw.trim();
    if v.is_empty() || v.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let parsed = url::Url::parse(v).ok()?;
    let scheme_ok = matches!(parsed.scheme(), "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h");
    (scheme_ok && parsed.host_str().is_some_and(|h| !h.is_empty())).then(|| v.to_string())
}

/// Proxy and browser impersonation (curl_cffi, for sites behind Cloudflare).
pub fn network_args(proxy: &str, impersonate: bool) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(p) = valid_proxy(proxy) {
        args.push("--proxy".to_string());
        args.push(p);
    }
    // The Android yt-dlp build has no curl_cffi
    if impersonate && !cfg!(target_os = "android") {
        args.push("--impersonate".to_string());
        args.push("chrome".to_string());
    }
    args
}

/// Cookie, proxy and impersonation arguments from the settings database:
/// everything a yt-dlp call needs to reach a site the way the user set up.
pub fn cookie_args_from_db(db: &Database) -> Vec<String> {
    let get = |k: &str| db.get_setting(k).ok().flatten().unwrap_or_default();
    let mut args = cookie_args(&get(BROWSER_KEY), &get(FILE_KEY));
    args.extend(network_args(&get(PROXY_KEY), get(IMPERSONATE_KEY) == "true"));
    args
}

/// Cookie arguments for code that only has the app handle.
pub fn cookie_args_for(app: &tauri::AppHandle) -> Vec<String> {
    let Some(db) = app.try_state::<Arc<Mutex<Database>>>() else {
        return Vec::new();
    };
    let Ok(db) = db.lock() else {
        return Vec::new();
    };
    cookie_args_from_db(&db)
}

/// Browsers yt-dlp can read cookies from, in the order we suggest them.
/// Firefox comes first: on Windows, Chrome-family browsers encrypt cookies in a
/// way yt-dlp often can't read while the browser is open.
const BROWSERS: &[&str] = &[
    "firefox", "chrome", "edge", "brave", "vivaldi", "opera", "chromium", "safari",
];

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn profile_dirs(browser: &str) -> Vec<std::path::PathBuf> {
    let local = dirs::data_local_dir();
    let roaming = dirs::config_dir();
    let home = dirs::home_dir();
    let join = |base: &Option<std::path::PathBuf>, rel: &str| base.as_ref().map(|b| b.join(rel));
    let candidates: Vec<Option<std::path::PathBuf>> = if cfg!(windows) {
        match browser {
            "firefox" => vec![join(&roaming, "Mozilla/Firefox/Profiles")],
            "chrome" => vec![join(&local, "Google/Chrome/User Data")],
            "edge" => vec![join(&local, "Microsoft/Edge/User Data")],
            "brave" => vec![join(&local, "BraveSoftware/Brave-Browser/User Data")],
            "vivaldi" => vec![join(&local, "Vivaldi/User Data")],
            "opera" => vec![join(&roaming, "Opera Software/Opera Stable")],
            "chromium" => vec![join(&local, "Chromium/User Data")],
            _ => vec![],
        }
    } else if cfg!(target_os = "macos") {
        let support = join(&home, "Library/Application Support");
        match browser {
            "firefox" => vec![join(&support, "Firefox/Profiles")],
            "chrome" => vec![join(&support, "Google/Chrome")],
            "edge" => vec![join(&support, "Microsoft Edge")],
            "brave" => vec![join(&support, "BraveSoftware/Brave-Browser")],
            "vivaldi" => vec![join(&support, "Vivaldi")],
            "opera" => vec![join(&support, "com.operasoftware.Opera")],
            "chromium" => vec![join(&support, "Chromium")],
            "safari" => vec![join(&home, "Library/Containers/com.apple.Safari"), join(&home, "Library/Cookies")],
            _ => vec![],
        }
    } else {
        match browser {
            "firefox" => vec![
                join(&home, ".mozilla/firefox"),
                join(&home, "snap/firefox/common/.mozilla/firefox"),
                join(&home, ".var/app/org.mozilla.firefox/.mozilla/firefox"),
            ],
            "chrome" => vec![join(&roaming, "google-chrome")],
            "edge" => vec![join(&roaming, "microsoft-edge")],
            "brave" => vec![join(&roaming, "BraveSoftware/Brave-Browser")],
            "vivaldi" => vec![join(&roaming, "vivaldi")],
            "opera" => vec![join(&roaming, "opera")],
            "chromium" => vec![join(&roaming, "chromium"), join(&home, "snap/chromium/common/chromium")],
            _ => vec![],
        }
    };
    candidates.into_iter().flatten().collect()
}

/// Browsers installed on this computer that have a profile to read cookies from.
#[tauri::command]
pub fn detect_browsers() -> Vec<String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        BROWSERS
            .iter()
            .filter(|b| profile_dirs(b).iter().any(|p| p.is_dir()))
            .map(|b| b.to_string())
            .collect()
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = BROWSERS;
        Vec::new()
    }
}

/// Number of cookies in a Netscape cookies.txt, or why it isn't one.
pub fn count_netscape_cookies(text: &str) -> Result<usize, String> {
    let mut count = 0;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        // "#HttpOnly_" prefixes a real cookie line; other "#" lines are comments.
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 7 {
            return Err("not_netscape".into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("empty".into());
    }
    Ok(count)
}

/// Checks that a file is a usable cookies.txt and returns how many cookies it has.
#[tauri::command]
pub fn validate_cookies_file(path: String) -> Result<usize, String> {
    let meta = std::fs::metadata(&path).map_err(|_| "not_found".to_string())?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err("too_large".into());
    }
    let text = std::fs::read_to_string(&path).map_err(|_| "unreadable".to_string())?;
    count_netscape_cookies(&text)
}

#[cfg(test)]
mod tests {

    #[test]
    fn proxy_must_be_a_proxy_url() {
        assert_eq!(valid_proxy(" socks5://127.0.0.1:1080 ").as_deref(), Some("socks5://127.0.0.1:1080"));
        assert_eq!(valid_proxy("http://user:pw@proxy.lan:3128").as_deref(), Some("http://user:pw@proxy.lan:3128"));
        assert!(valid_proxy("").is_none());
        assert!(valid_proxy("--exec calc").is_none());
        assert!(valid_proxy("file:///etc/passwd").is_none());
        assert!(valid_proxy("proxy.lan:3128").is_none());
        assert_eq!(network_args("", false), Vec::<String>::new());
        assert_eq!(network_args("http://p:1", false), vec!["--proxy", "http://p:1"]);
    }

    use super::*;

    #[test]
    fn browser_and_none() {
        assert!(cookie_args("none", "").is_empty());
        assert!(cookie_args("", "").is_empty());
        if !cfg!(target_os = "android") {
            assert_eq!(cookie_args("firefox", ""), vec!["--cookies-from-browser", "firefox"]);
        }
    }

    #[test]
    fn existing_file_wins_missing_file_is_ignored() {
        let dir = std::env::temp_dir().join(format!("ytdl-cookies-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cookies.txt");
        std::fs::write(&file, "# Netscape HTTP Cookie File\n").unwrap();
        let path = file.to_string_lossy().to_string();
        assert_eq!(cookie_args("chrome", &path), vec!["--cookies".to_string(), path.clone()]);
        std::fs::remove_file(&file).unwrap();
        let fallback = cookie_args("chrome", &path);
        assert_ne!(fallback.first().map(String::as_str), Some("--cookies"));
    }

    #[test]
    fn netscape_parsing() {
        let ok = "# Netscape HTTP Cookie File\n\
                  .youtube.com\tTRUE\t/\tTRUE\t1999999999\tSID\tabc\n\
                  #HttpOnly_.reddit.com\tTRUE\t/\tTRUE\t0\ttoken\txyz\r\n";
        assert_eq!(count_netscape_cookies(ok), Ok(2));
        assert_eq!(count_netscape_cookies("# only a comment\n"), Err("empty".into()));
        assert_eq!(count_netscape_cookies("{\"json\": true}"), Err("not_netscape".into()));
    }
}
