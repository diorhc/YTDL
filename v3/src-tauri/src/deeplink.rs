//! `ytdl://` links: browser scripts (YouTube+) and pages hand a video to the
//! running app with `ytdl://download?url=<encoded link>`.
//!
//! The link is kept until the Download page takes it (`take_shared_url`), so
//! one that arrives before the window has loaded is not lost, and a
//! `shared-link` event tells an already loaded window to take it now.

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager};
use url::Url;

/// The newest link that the window has not taken yet.
#[derive(Default)]
pub struct PendingLink(Mutex<Option<String>>);

impl PendingLink {
    pub fn take(&self) -> Option<String> {
        self.0.lock().ok().and_then(|mut v| v.take())
    }

    fn set(&self, link: String) {
        if let Ok(mut v) = self.0.lock() {
            *v = Some(link);
        }
    }
}

/// The video link inside a `ytdl://` link, if it carries a web address.
///
/// Accepts `ytdl://download?url=<link>` (the documented form) and, for hand
/// written links, `ytdl://<link>` / `ytdl:<link>`.
pub fn video_link(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let rest = raw
        .get(..5)
        .filter(|s| s.eq_ignore_ascii_case("ytdl:"))
        .map(|_| &raw[5..])?;

    let parsed = Url::parse(raw).ok();
    let from_query = parsed.as_ref().and_then(|u| {
        u.query_pairs()
            .find(|(k, _)| k == "url")
            .map(|(_, v)| v.into_owned())
    });
    let candidate = from_query.unwrap_or_else(|| rest.trim_start_matches('/').to_string());

    let link = Url::parse(candidate.trim()).ok()?;
    matches!(link.scheme(), "http" | "https")
        .then(|| link.host_str().is_some())
        .filter(|ok| *ok)
        .map(|_| link.to_string())
}

/// Keeps the video link from `raw`, brings the window forward and tells it.
pub fn handle(app: &AppHandle, raw: &str) {
    let Some(link) = video_link(raw) else {
        log::warn!("[deeplink] ignored link without a video address");
        return;
    };
    log::info!("[deeplink] received a link");
    app.state::<PendingLink>().set(link);
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit("shared-link", ());
}

/// Registers the scheme handlers. Called from `setup` on desktop.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn init(app: &tauri::App) {
    use tauri_plugin_deep_link::DeepLinkExt;

    // Installers register the scheme; an AppImage has no installer, so it
    // registers itself on start.
    #[cfg(target_os = "linux")]
    if let Err(e) = app.deep_link().register_all() {
        log::warn!("[deeplink] could not register ytdl://: {}", e);
    }

    let handle_app = app.handle().clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            handle(&handle_app, url.as_str());
        }
    });

    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            for url in urls {
                handle(app.handle(), url.as_str());
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("[deeplink] could not read the start link: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::video_link;

    #[test]
    fn reads_the_url_parameter() {
        assert_eq!(
            video_link("ytdl://download?url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DdQw4w9WgXcQ%26t%3D42").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42")
        );
    }

    #[test]
    fn accepts_a_bare_link_after_the_scheme() {
        assert_eq!(
            video_link("ytdl://https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://youtu.be/dQw4w9WgXcQ")
        );
        assert_eq!(
            video_link("YTDL:https://vimeo.com/1").as_deref(),
            Some("https://vimeo.com/1")
        );
    }

    #[test]
    fn rejects_other_schemes_and_empty_links() {
        assert_eq!(video_link("ytdl://download?url=javascript%3Aalert(1)"), None);
        assert_eq!(video_link("ytdl://download?url=file%3A%2F%2F%2Fetc%2Fpasswd"), None);
        assert_eq!(video_link("ytdl://download"), None);
        assert_eq!(video_link("https://youtube.com/watch?v=x"), None);
        assert_eq!(video_link(""), None);
    }
}
