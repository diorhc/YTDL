//! Download archive: remembers what was downloaded so playlists and RSS feeds
//! skip videos the user already has, even after the history is cleared.
//!
//! Videos are keyed by a normalized identity rather than the raw URL, so
//! `youtu.be/ID`, `youtube.com/watch?v=ID&t=30` and `/shorts/ID` count as one.

use url::Url;

/// Stable identity of a video for the archive.
pub fn video_key(raw: &str) -> String {
    let raw = raw.trim();
    let Ok(url) = Url::parse(raw) else {
        return format!("url:{}", raw.to_lowercase());
    };
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_start_matches("www.")
        .trim_start_matches("m.")
        .to_lowercase();

    if let Some(id) = youtube_id(&host, &url) {
        return format!("youtube:{id}");
    }

    // Drop tracking parameters and the fragment; keep the rest of the query.
    let query: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_tracking_param(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut key = format!("url:{}{}", host, url.path().trim_end_matches('/'));
    if !query.is_empty() {
        let q: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        key.push('?');
        key.push_str(&q.join("&"));
    }
    key
}

fn youtube_id(host: &str, url: &Url) -> Option<String> {
    let valid = |id: &str| {
        id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let id = match host {
        "youtu.be" => url.path_segments()?.next().map(str::to_string),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            let mut segs = url.path_segments()?;
            match segs.next() {
                Some("watch") => url
                    .query_pairs()
                    .find(|(k, _)| k == "v")
                    .map(|(_, v)| v.into_owned()),
                Some("shorts" | "live" | "embed" | "v") => segs.next().map(str::to_string),
                _ => None,
            }
        }
        _ => None,
    }?;
    valid(&id).then_some(id)
}

fn is_tracking_param(key: &str) -> bool {
    key.starts_with("utm_")
        || matches!(key, "si" | "feature" | "fbclid" | "gclid" | "igshid" | "ref" | "t" | "start")
}

#[cfg(test)]
mod tests {
    use super::video_key;

    #[test]
    fn youtube_forms_share_one_key() {
        let k = "youtube:dQw4w9WgXcQ";
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?v=dQw4w9WgXcQ&t=42s&list=PL123",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&feature=share",
        ] {
            assert_eq!(video_key(u), k, "{u}");
        }
    }

    #[test]
    fn other_sites_drop_tracking_and_fragment() {
        assert_eq!(
            video_key("https://vimeo.com/76979871/?utm_source=x#t=10"),
            "url:vimeo.com/76979871"
        );
        assert_eq!(
            video_key("https://Example.com/v/1?id=5&fbclid=z"),
            "url:example.com/v/1?id=5"
        );
        assert_ne!(video_key("https://example.com/v?id=1"), video_key("https://example.com/v?id=2"));
    }

    #[test]
    fn not_a_url_is_still_a_key() {
        assert_eq!(video_key(" ABC "), "url:abc");
    }
}
