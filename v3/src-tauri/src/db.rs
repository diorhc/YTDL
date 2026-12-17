use rusqlite::{params, Connection};
use std::path::Path;

use crate::error::AppResult;

/// Minimal view of a download row used by resume / retry / delete.
#[derive(Debug, Clone)]
pub struct DownloadCore {
    pub url: String,
    pub format_id: String,
    pub status: String,
    pub file_path: String,
    pub title: String,
    /// JSON-encoded `download::DownloadOptions` ('' = defaults)
    pub options: String,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn new(path: &Path) -> AppResult<Self> {
        println!("[DB] Opening database at: {:?}", path);
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;\
             PRAGMA foreign_keys=ON;\
             PRAGMA synchronous=NORMAL;\
             PRAGMA cache_size=-4000;\
             PRAGMA busy_timeout=5000;",
        )?;
        Ok(Self { conn })
    }

    pub fn migrate(&self) -> AppResult<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS downloads (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                thumbnail TEXT DEFAULT '',
                status TEXT NOT NULL DEFAULT 'pending',
                progress REAL NOT NULL DEFAULT 0.0,
                speed TEXT DEFAULT '',
                eta TEXT DEFAULT '',
                file_path TEXT DEFAULT '',
                file_size INTEGER DEFAULT 0,
                format_id TEXT DEFAULT '',
                format_label TEXT DEFAULT '',
                error TEXT DEFAULT '',
                priority INTEGER DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS feeds (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL DEFAULT '',
                channel_name TEXT DEFAULT '',
                thumbnail TEXT DEFAULT '',
                auto_download INTEGER NOT NULL DEFAULT 0,
                keywords TEXT DEFAULT '[]',
                last_checked TEXT DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS feed_items (
                id TEXT PRIMARY KEY,
                feed_id TEXT NOT NULL REFERENCES feeds(id) ON DELETE CASCADE,
                video_id TEXT NOT NULL,
                title TEXT NOT NULL,
                thumbnail TEXT DEFAULT '',
                url TEXT DEFAULT '',
                published_at TEXT DEFAULT '',
                downloaded INTEGER NOT NULL DEFAULT 0,
                video_type TEXT DEFAULT 'video'
            );

            CREATE TABLE IF NOT EXISTS transcripts (
                id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                language TEXT DEFAULT '',
                text TEXT DEFAULT '',
                status TEXT NOT NULL DEFAULT 'pending',
                progress REAL NOT NULL DEFAULT 0.0,
                duration_secs INTEGER DEFAULT 0,
                error TEXT DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS playlists (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL DEFAULT '',
                thumbnail TEXT DEFAULT '',
                total_videos INTEGER DEFAULT 0,
                downloaded_videos INTEGER DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending',
                naming_template TEXT DEFAULT '%(title)s.%(ext)s',
                auto_sync INTEGER DEFAULT 0,
                last_sync TEXT DEFAULT '',
                created_at TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            -- Schema version tracking (Issue #14)
            CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER NOT NULL
            );

            -- Default settings
            INSERT OR IGNORE INTO settings (key, value) VALUES ('theme', 'system');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('language', 'system');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('notifications', 'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('close_to_tray', 'false');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('auto_launch', 'false');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('auto_start_download', 'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('embed_thumbnail', 'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('embed_metadata', 'true');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('browser_cookies', 'none');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('ytdlp_flags', '');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('transcribe_provider', 'api');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('openai_api_key', '');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('openai_model', 'whisper-1');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('whisper_cpp_path', '');
            INSERT OR IGNORE INTO settings (key, value) VALUES ('whisper_model_path', '');
            ",
        )?;

        // Versioned migrations — each only runs once (Issue #14)
        let current_version = self.get_schema_version();
        
        if current_version < 1 {
            // Migration 1: Add video_type column to feed_items
            let _ = self.conn.execute(
                "ALTER TABLE feed_items ADD COLUMN video_type TEXT DEFAULT 'video'", []);
            let _ = self.conn.execute(
                "ALTER TABLE feed_items ADD COLUMN thumbnail TEXT DEFAULT ''", []);
            let _ = self.conn.execute(
                "ALTER TABLE feed_items ADD COLUMN url TEXT DEFAULT ''", []);
            self.set_schema_version(1);
        }
        
        if current_version < 2 {
            // Migration 2: Add source column to downloads
            let _ = self.conn.execute(
                "ALTER TABLE downloads ADD COLUMN source TEXT DEFAULT 'single'", []);
            self.set_schema_version(2);
        }

        if current_version < 3 {
            // Migration 3: per-download options (trim range, playlist folder…)
            // as JSON, so resume/retry reproduce the original request.
            let _ = self.conn.execute(
                "ALTER TABLE downloads ADD COLUMN options TEXT DEFAULT ''", []);
            self.set_schema_version(3);
        }

        if current_version < 4 {
            // Migration 4: the UI now follows the OS language. Older builds
            // seeded 'en' as a fixed default, so move those to 'system';
            // anyone who picked Russian keeps it.
            let _ = self.conn.execute(
                "UPDATE settings SET value = 'system' WHERE key = 'language' AND value = 'en'", []);
            self.set_schema_version(4);
        }

        if current_version < 5 {
            // Migration 5: timed segments (JSON) so transcripts export as
            // SRT/VTT subtitles. Empty for old rows and text-only engines.
            let _ = self.conn.execute(
                "ALTER TABLE transcripts ADD COLUMN segments TEXT DEFAULT ''", []);
            self.set_schema_version(5);
        }

        if current_version < 6 {
            // Migration 6: download archive (what was downloaded, by video
            // identity), so playlists and RSS skip it even after history is cleared.
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS download_archive (
                    video_key TEXT PRIMARY KEY,
                    url TEXT NOT NULL,
                    title TEXT DEFAULT '',
                    file_path TEXT DEFAULT '',
                    created_at TEXT DEFAULT (datetime('now'))
                )",
            )?;
            let done: Vec<(String, String, String, String)> = {
                let mut stmt = self.conn.prepare(
                    "SELECT url, COALESCE(title, ''), COALESCE(file_path, ''), COALESCE(options, '')
                     FROM downloads WHERE status = 'completed'",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
                rows.filter_map(Result::ok).collect()
            };
            for (url, title, path, options) in done {
                if crate::download::DownloadOptions::from_json(&options).section.is_none() {
                    let _ = self.archive_add(&url, &title, &path);
                }
            }
            self.set_schema_version(6);
        }

        if current_version < 7 {
            // Migration 7: per-feed "record live streams" switch.
            let _ = self.conn.execute(
                "ALTER TABLE feeds ADD COLUMN watch_live INTEGER NOT NULL DEFAULT 0", []);
            self.set_schema_version(7);
        }

        // Indexes (idempotent — CREATE IF NOT EXISTS)
        self.conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_feed_items_feed_id_published
            ON feed_items(feed_id, published_at DESC);

            CREATE INDEX IF NOT EXISTS idx_feed_items_video_id
            ON feed_items(video_id);

            CREATE INDEX IF NOT EXISTS idx_feeds_created_at
            ON feeds(created_at DESC);

            CREATE INDEX IF NOT EXISTS idx_downloads_url_format
            ON downloads(url, format_id);
            ",
        )?;
        
        Ok(())
    }

    fn get_schema_version(&self) -> i32 {
        self.conn
            .query_row("SELECT MAX(version) FROM schema_version", [], |row| row.get(0))
            .unwrap_or(0)
    }

    fn set_schema_version(&self, version: i32) {
        let _ = self.conn.execute("DELETE FROM schema_version", []);
        let _ = self.conn.execute("INSERT INTO schema_version (version) VALUES (?1)", params![version]);
    }

    // --- Downloads ---

    pub fn insert_download(
        &self,
        id: &str,
        url: &str,
        title: &str,
        thumbnail: &str,
    ) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO downloads (id, url, title, thumbnail) VALUES (?1, ?2, ?3, ?4)",
            params![id, url, title, thumbnail],
        )?;
        Ok(())
    }

    pub fn insert_download_with_source(
        &self,
        id: &str,
        url: &str,
        title: &str,
        thumbnail: &str,
        source: &str,
    ) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO downloads (id, url, title, thumbnail, source) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, url, title, thumbnail, source],
        )?;
        Ok(())
    }

    pub fn update_download_status(&self, id: &str, status: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET status = ?2, updated_at = datetime('now') WHERE id = ?1",
            params![id, status],
        )?;
        Ok(())
    }

    pub fn update_download_progress(
        &self,
        id: &str,
        progress: f64,
        speed: &str,
        eta: &str,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET progress = ?2, speed = ?3, eta = ?4, updated_at = datetime('now') WHERE id = ?1",
            params![id, progress, speed, eta],
        )?;
        Ok(())
    }

    pub fn update_download_complete(
        &self,
        id: &str,
        file_path: &str,
        file_size: i64,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET status = 'completed', progress = 100.0, file_path = ?2, file_size = ?3, updated_at = datetime('now') WHERE id = ?1",
            params![id, file_path, file_size],
        )?;
        // Remember the whole video in the archive (a trimmed clip doesn't count).
        let row: Option<(String, String, String)> = self
            .conn
            .query_row(
                "SELECT url, COALESCE(title, ''), COALESCE(options, '') FROM downloads WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        if let Some((url, title, options)) = row {
            if crate::download::DownloadOptions::from_json(&options).section.is_none() {
                let _ = self.archive_add(&url, &title, file_path);
            }
        }
        Ok(())
    }

    // --- Download archive ---

    pub fn archive_add(&self, url: &str, title: &str, file_path: &str) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO download_archive (video_key, url, title, file_path) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(video_key) DO UPDATE SET title = excluded.title, file_path = excluded.file_path",
            params![crate::archive::video_key(url), url, title, file_path],
        )?;
        Ok(())
    }

    pub fn archive_contains(&self, url: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM download_archive WHERE video_key = ?1",
                params![crate::archive::video_key(url)],
                |_| Ok(()),
            )
            .is_ok()
    }

    pub fn archive_count(&self) -> AppResult<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM download_archive", [], |r| r.get(0))?)
    }

    pub fn archive_clear(&self) -> AppResult<()> {
        self.conn.execute("DELETE FROM download_archive", [])?;
        Ok(())
    }

    /// Skip videos already downloaded? On unless the user turned it off.
    pub fn skip_downloaded(&self) -> bool {
        self.get_setting("skip_downloaded").ok().flatten().as_deref() != Some("false")
    }

    pub fn update_download_error(&self, id: &str, error: &str) -> AppResult<()> {
        // Don't overwrite "paused" or "cancelled" status — those are user-initiated
        // and must be preserved so "Resume All" can find paused downloads.
        self.conn.execute(
            "UPDATE downloads SET status = 'error', error = ?2, updated_at = datetime('now') WHERE id = ?1 AND status NOT IN ('paused', 'cancelled')",
            params![id, error],
        )?;
        Ok(())
    }

    /// Update the title and thumbnail for a download (used by Termux poller
    /// after extracting metadata from .info.json).
    pub fn update_download_metadata(&self, id: &str, title: &str, thumbnail: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET title = ?2, thumbnail = ?3, updated_at = datetime('now') WHERE id = ?1",
            params![id, title, thumbnail],
        )?;
        Ok(())
    }

    pub fn delete_download(&self, id: &str) -> AppResult<()> {
        self.conn
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn update_download_options(&self, id: &str, options_json: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET options = ?2 WHERE id = ?1",
            params![id, options_json],
        )?;
        Ok(())
    }

    /// Persist the format the user picked so resume/retry/duplicate checks use it.
    pub fn update_download_format(&self, id: &str, format_id: &str, format_label: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET format_id = ?2, format_label = ?3 WHERE id = ?1",
            params![id, format_id, format_label],
        )?;
        Ok(())
    }

    /// Fetch the fields needed to restart / delete one download.
    pub fn get_download_core(&self, id: &str) -> AppResult<Option<DownloadCore>> {
        let mut stmt = self.conn.prepare(
            "SELECT url, COALESCE(format_id, ''), status, COALESCE(file_path, ''), title, COALESCE(options, '') FROM downloads WHERE id = ?1",
        )?;
        let row = stmt
            .query_row(params![id], |r| {
                Ok(DownloadCore {
                    url: r.get(0)?,
                    format_id: r.get(1)?,
                    status: r.get(2)?,
                    file_path: r.get(3)?,
                    title: r.get(4)?,
                    options: r.get(5)?,
                })
            })
            .ok();
        Ok(row)
    }

    pub fn get_download_status(&self, id: &str) -> Option<String> {
        self.conn
            .query_row("SELECT status FROM downloads WHERE id = ?1", params![id], |r| r.get(0))
            .ok()
    }

    /// Downloads that were running when the app quit can never report back.
    /// Mark them paused on startup so the user can resume them.
    /// Marks downloads that were running when the app quit as paused and
    /// returns their ids (highest priority, then oldest first), so they can
    /// be queued again.
    pub fn reset_interrupted_downloads(&self) -> AppResult<Vec<String>> {
        const INTERRUPTED: &str =
            "status IN ('downloading', 'queued', 'merging', 'pending', 'retrying', 'waiting', 'recording')";
        let ids = {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT id FROM downloads WHERE {} ORDER BY priority DESC, created_at ASC",
                INTERRUPTED
            ))?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        self.conn.execute(
            &format!(
                "UPDATE downloads SET status = 'paused', speed = '', eta = '', updated_at = datetime('now') WHERE {}",
                INTERRUPTED
            ),
            [],
        )?;
        Ok(ids)
    }

    pub fn update_download_priority(&self, id: &str, priority: i32) -> AppResult<()> {
        self.conn.execute(
            "UPDATE downloads SET priority = ?2, updated_at = datetime('now') WHERE id = ?1",
            params![id, priority],
        )?;
        Ok(())
    }

    pub fn get_download_priority(&self, id: &str) -> AppResult<i32> {
        let mut stmt = self
            .conn
            .prepare("SELECT priority FROM downloads WHERE id = ?1")?;
        let priority = stmt.query_row(params![id], |row| row.get(0)).unwrap_or(0);
        Ok(priority)
    }

    pub fn get_downloads(&self) -> AppResult<Vec<serde_json::Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, thumbnail, status, progress, speed, eta, file_path, file_size, format_id, format_label, error, priority, created_at, updated_at, COALESCE(source, 'single') FROM downloads ORDER BY priority DESC, created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
            let error: String = row.get(12)?;
            let error_code = if error.is_empty() {
                ""
            } else {
                crate::download::classify_download_error(&error)
            };
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "url": row.get::<_, String>(1)?,
                "title": row.get::<_, String>(2)?,
                "thumbnail": row.get::<_, String>(3)?,
                "status": row.get::<_, String>(4)?,
                "progress": row.get::<_, f64>(5)?,
                "speed": row.get::<_, String>(6)?,
                "eta": row.get::<_, String>(7)?,
                "filePath": row.get::<_, String>(8)?,
                "fileSize": row.get::<_, i64>(9)?,
                "formatId": row.get::<_, String>(10)?,
                "formatLabel": row.get::<_, String>(11)?,
                "error": row.get::<_, String>(12)?,
                "errorCode": error_code,
                "priority": row.get::<_, i32>(13).unwrap_or(0),
                "createdAt": row.get::<_, String>(14)?,
                "updatedAt": row.get::<_, String>(15)?,
                "source": row.get::<_, String>(16).unwrap_or_else(|_| "single".to_string()),
            }))
        })?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row?);
        }
        Ok(result)
    }

    /// Check if a download with the given URL and format already exists with an active status.
    /// Returns the status string if a duplicate is found, None otherwise.
    /// This is O(1) via SQL instead of loading all rows (Issue #15).
    pub fn download_exists_by_url(&self, url: &str, format_id: &str) -> AppResult<Option<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT status FROM downloads WHERE url = ?1 AND COALESCE(format_id, '') = ?2 AND status IN ('completed', 'downloading', 'queued', 'merging', 'recording', 'waiting', 'retrying') LIMIT 1"
        )?;
        let result = stmt.query_row(params![url, format_id], |row| row.get::<_, String>(0)).ok();
        Ok(result)
    }

    // --- Settings ---

    fn raw_setting(&self, key: &str) -> AppResult<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key = ?1")?;
        let result = stmt.query_row(params![key], |row| row.get(0)).ok();
        Ok(result)
    }

    fn save_raw_setting(&self, key: &str, value: &str) -> AppResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    /// A setting. Secrets (see `secrets`) come from the system password
    /// store; the table is only the fallback where there is no store.
    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        if crate::secrets::is_secret(key) {
            if let Ok(Some(v)) = crate::secrets::get(key) {
                if !v.is_empty() {
                    return Ok(Some(v));
                }
            }
        }
        self.raw_setting(key)
    }

    pub fn get_all_settings(&self) -> AppResult<serde_json::Value> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = serde_json::Map::new();
        for row in rows {
            let (key, value) = row?;
            map.insert(key, serde_json::Value::String(value));
        }
        for key in crate::secrets::SECRET_SETTINGS {
            let value = self.get_setting(key)?.unwrap_or_default();
            map.insert((*key).to_string(), serde_json::Value::String(value));
        }
        Ok(serde_json::Value::Object(map))
    }

    pub fn save_setting(&self, key: &str, value: &str) -> AppResult<()> {
        if crate::secrets::is_secret(key) {
            match crate::secrets::set(key, value.trim()) {
                // In the store: keep the table row, but empty
                Ok(()) => return self.save_raw_setting(key, ""),
                Err(e) => log::warn!("[secrets] system password store unavailable ({e}); keeping {key} in the database"),
            }
        }
        self.save_raw_setting(key, value)
    }

    /// Moves secrets saved by older versions from the table into the system
    /// password store. The table copy is cleared only once the store returns
    /// the same value.
    pub fn migrate_secrets(&self) -> AppResult<()> {
        for key in crate::secrets::SECRET_SETTINGS {
            let Some(old) = self.raw_setting(key)?.filter(|v| !v.trim().is_empty()) else {
                continue;
            };
            let moved = crate::secrets::set(key, old.trim()).is_ok()
                && crate::secrets::get(key).ok().flatten().as_deref() == Some(old.trim());
            if moved {
                self.save_raw_setting(key, "")?;
                log::info!("[secrets] moved {key} to the system password store");
            }
        }
        Ok(())
    }

    // --- Feeds ---

    pub fn insert_feed(&self, id: &str, url: &str, title: &str, thumbnail: &str) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO feeds (id, url, title, channel_name, thumbnail) VALUES (?1, ?2, ?3, '', ?4)",
            params![id, url, title, thumbnail],
        )?;
        Ok(())
    }

    pub fn get_feeds(&self) -> AppResult<Vec<serde_json::Value>> {
        // Batch-load all feed items to avoid N+1 queries
        let mut items_map: std::collections::HashMap<String, Vec<serde_json::Value>> =
            std::collections::HashMap::new();
        {
            let mut items_stmt = self.conn.prepare(
                "SELECT id, feed_id, video_id, title, thumbnail, url, published_at, downloaded, video_type FROM feed_items ORDER BY published_at DESC"
            )?;
            let item_rows = items_stmt.query_map([], |row| {
                let feed_id: String = row.get(1)?;
                let downloaded_raw: i64 = row.get::<_, i64>(7).unwrap_or(0);
                let item = serde_json::json!({
                    "id": row.get::<_, String>(0)?,
                    "videoId": row.get::<_, String>(2)?,
                    "title": row.get::<_, String>(3)?,
                    "thumbnail": row.get::<_, String>(4)?,
                    "url": row.get::<_, String>(5)?,
                    "publishedAt": row.get::<_, String>(6)?,
                    "status": if downloaded_raw != 0 { "downloaded" } else { "not_queued" },
                    "videoType": row.get::<_, Option<String>>(8)?.unwrap_or_else(|| "video".to_string()),
                });
                Ok((feed_id, item))
            })?;
            for row in item_rows {
                if let Ok((feed_id, item)) = row {
                    items_map.entry(feed_id).or_default().push(item);
                }
            }
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, channel_name, thumbnail, auto_download, keywords, last_checked, created_at, COALESCE(watch_live, 0) FROM feeds ORDER BY created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, bool>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, i64>(9).unwrap_or(0) != 0,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (
                id,
                url,
                title,
                channel_name,
                thumbnail,
                auto_download,
                keywords,
                last_checked,
                created_at,
                watch_live,
            ) = row?;
            let items = items_map.remove(&id).unwrap_or_default();
            result.push(serde_json::json!({
                "id": id,
                "url": url,
                "title": title,
                "channelName": channel_name,
                "channelAvatar": thumbnail,
                "autoDownload": auto_download,
                "keywords": keywords,
                "lastChecked": last_checked,
                "createdAt": created_at,
                "watchLive": watch_live,
                "items": items,
            }));
        }
        Ok(result)
    }

    pub fn set_feed_watch_live(&self, id: &str, on: bool) -> AppResult<()> {
        self.conn.execute(
            "UPDATE feeds SET watch_live = ?2 WHERE id = ?1",
            params![id, on as i32],
        )?;
        Ok(())
    }

    /// Feeds whose live streams are recorded: (feed url, channel name).
    pub fn live_watch_feeds(&self) -> AppResult<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT url, COALESCE(NULLIF(channel_name, ''), title) FROM feeds WHERE watch_live = 1",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn delete_feed(&self, id: &str) -> AppResult<()> {
        self.conn
            .execute("DELETE FROM feeds WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn update_feed_last_checked(&self, id: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE feeds SET last_checked = datetime('now') WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn update_feed_url(&self, id: &str, url: &str) -> AppResult<()> {
        self.conn
            .execute("UPDATE feeds SET url = ?2 WHERE id = ?1", params![id, url])?;
        Ok(())
    }

    pub fn update_feed_channel_info(
        &self,
        id: &str,
        channel_name: &str,
        thumbnail: &str,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE feeds SET channel_name = ?2, thumbnail = ?3 WHERE id = ?1",
            params![id, channel_name, thumbnail],
        )?;
        Ok(())
    }

    pub fn update_feed_settings(
        &self,
        id: &str,
        keywords: &str,
        auto_download: bool,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE feeds SET keywords = ?2, auto_download = ?3 WHERE id = ?1",
            params![id, keywords, auto_download as i32],
        )?;
        Ok(())
    }

    // --- Feed Items ---

    pub fn insert_feed_item(
        &self,
        id: &str,
        feed_id: &str,
        video_id: &str,
        title: &str,
        thumbnail: &str,
        url: &str,
        published_at: &str,
        video_type: &str,
    ) -> AppResult<()> {
                let result = self.conn.execute(
                        "INSERT INTO feed_items (id, feed_id, video_id, title, thumbnail, url, published_at, video_type) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                         ON CONFLICT(id) DO UPDATE SET \
                             feed_id = excluded.feed_id, \
                             video_id = excluded.video_id, \
                             title = excluded.title, \
                             thumbnail = excluded.thumbnail, \
                             url = excluded.url, \
                             published_at = excluded.published_at, \
                             video_type = excluded.video_type",
            params![id, feed_id, video_id, title, thumbnail, url, published_at, video_type],
        );

        if result.is_err() {
                        eprintln!("[DB] insert_feed_item full-schema failed: {:?}, trying fallback without video_type", result.as_ref().err());
                        let fallback_with_thumb_url = self.conn.execute(
                                "INSERT INTO feed_items (id, feed_id, video_id, title, thumbnail, url, published_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                                 ON CONFLICT(id) DO UPDATE SET \
                                     feed_id = excluded.feed_id, \
                                     video_id = excluded.video_id, \
                                     title = excluded.title, \
                                     thumbnail = excluded.thumbnail, \
                                     url = excluded.url, \
                                     published_at = excluded.published_at",
                params![id, feed_id, video_id, title, thumbnail, url, published_at],
            );

            if fallback_with_thumb_url.is_err() {
                                eprintln!("[DB] insert_feed_item fallback (7-col) also failed: {:?}, trying minimal insert", fallback_with_thumb_url.as_ref().err());
                                self.conn.execute(
                                        "INSERT INTO feed_items (id, feed_id, video_id, title, published_at) VALUES (?1, ?2, ?3, ?4, ?5) \
                                         ON CONFLICT(id) DO UPDATE SET \
                                             feed_id = excluded.feed_id, \
                                             video_id = excluded.video_id, \
                                             title = excluded.title, \
                                             published_at = excluded.published_at",
                    params![id, feed_id, video_id, title, published_at],
                )?;
            }
        }
        Ok(())
    }

    /// Check if a feed item exists by ID
    pub fn feed_item_exists(&self, id: &str) -> bool {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM feed_items WHERE id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .map(|count| count > 0)
            .unwrap_or(false)
    }

    pub fn get_feed_items(&self, feed_id: &str) -> AppResult<Vec<serde_json::Value>> {
        let query_with_type =
            "SELECT id, video_id, title, thumbnail, url, published_at, downloaded, video_type FROM feed_items WHERE feed_id = ?1 ORDER BY published_at DESC";

        let mut result = Vec::new();

        match self.conn.prepare(query_with_type) {
            Ok(mut stmt) => {
                let rows = stmt.query_map(params![feed_id], |row| {
                    let downloaded_raw: i64 = row.get::<_, i64>(6).unwrap_or(0);
                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "videoId": row.get::<_, String>(1)?,
                        "title": row.get::<_, String>(2)?,
                        "thumbnail": row.get::<_, String>(3)?,
                        "url": row.get::<_, String>(4)?,
                        "publishedAt": row.get::<_, String>(5)?,
                        "status": if downloaded_raw != 0 { "downloaded" } else { "not_queued" },
                        "videoType": row.get::<_, Option<String>>(7)?.unwrap_or_else(|| "video".to_string()),
                    }))
                })?;
                for row in rows {
                    result.push(row?);
                }
                Ok(result)
            }
            Err(e) => {
                println!("[DB] feed_items full-schema read failed, using fallback: {:?}", e);
                let with_thumb_url = self.conn.prepare(
                    "SELECT id, video_id, title, thumbnail, url, published_at, downloaded FROM feed_items WHERE feed_id = ?1 ORDER BY published_at DESC",
                );

                if let Ok(mut stmt) = with_thumb_url {
                    let rows = stmt.query_map(params![feed_id], |row| {
                        let downloaded_raw: i64 = row.get::<_, i64>(6).unwrap_or(0);
                        let url = row.get::<_, String>(4)?;
                        let title = row.get::<_, String>(2)?;
                        let inferred = if url.to_lowercase().contains("/shorts/")
                            || title.to_lowercase().contains("#short")
                            || title.to_lowercase().contains("#shorts")
                        {
                            "short"
                        } else {
                            "video"
                            };

                        Ok(serde_json::json!({
                            "id": row.get::<_, String>(0)?,
                            "videoId": row.get::<_, String>(1)?,
                            "thumbnail": row.get::<_, String>(3)?,
                            "url": url,
                            "publishedAt": row.get::<_, String>(5)?,
                            "status": if downloaded_raw != 0 { "downloaded" } else { "not_queued" },
                            "videoType": inferred,
                        }))
                    })?;
                    for row in rows {
                        result.push(row?);
                    }
                    println!("[DB] Read {} items with thumb/url fallback", result.len());
                    return Ok(result);
                }
                println!("[DB] Using minimal schema fallback read");
                let mut stmt = self.conn.prepare(
                    "SELECT id, video_id, title, published_at, downloaded FROM feed_items WHERE feed_id = ?1 ORDER BY published_at DESC",
                )?;
                let rows = stmt.query_map(params![feed_id], |row| {
                    let downloaded_raw: i64 = row.get::<_, i64>(4).unwrap_or(0);
                    let video_id = row.get::<_, String>(1)?;
                    let title = row.get::<_, String>(2)?;
                    let inferred = if title.to_lowercase().contains("#short")
                        || title.to_lowercase().contains("#shorts")
                    {
                        "short"
                    } else {
                        "video"
                    };
                    let url = if inferred == "short" {
                        format!("https://www.youtube.com/shorts/{}", video_id)
                    } else {
                        format!("https://www.youtube.com/watch?v={}", video_id)
                    };

                    Ok(serde_json::json!({
                        "id": row.get::<_, String>(0)?,
                        "videoId": video_id.clone(),
                        "title": title,
                        "thumbnail": format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", video_id),
                        "url": url,
                        "publishedAt": row.get::<_, String>(3)?,
                        "status": if downloaded_raw != 0 { "downloaded" } else { "not_queued" },
                        "videoType": inferred,
                    }))
                })?;
                for row in rows {
                    result.push(row?);
                }
                println!("[DB] Read {} items with minimal schema", result.len());
                Ok(result)
            }
        }
    }

    pub fn update_feed_item_downloaded(&self, id: &str, downloaded: bool) -> AppResult<()> {
        self.conn.execute(
            "UPDATE feed_items SET downloaded = ?2 WHERE id = ?1",
            params![id, downloaded],
        )?;
        Ok(())
    }

    // --- Transcripts ---

    pub fn insert_transcript(&self, id: &str, source: &str, title: &str) -> AppResult<()> {
        self.conn.execute(
            "INSERT INTO transcripts (id, source, title) VALUES (?1, ?2, ?3)",
            params![id, source, title],
        )?;
        Ok(())
    }

    pub fn get_transcripts(&self) -> AppResult<Vec<serde_json::Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, source, title, language, text, status, progress, duration_secs, error, created_at, COALESCE(segments, '') != '' FROM transcripts ORDER BY created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "source": row.get::<_, String>(1)?,
                "title": row.get::<_, String>(2)?,
                "language": row.get::<_, String>(3)?,
                "text": row.get::<_, String>(4)?,
                "status": row.get::<_, String>(5)?,
                "progress": row.get::<_, f64>(6)?,
                "durationSecs": row.get::<_, i64>(7)?,
                "error": row.get::<_, String>(8)?,
                "createdAt": row.get::<_, String>(9)?,
                "hasSegments": row.get::<_, bool>(10)?,
            }))
        })?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row?);
        }
        Ok(result)
    }

    pub fn update_transcript_status(&self, id: &str, status: &str, progress: f64) -> AppResult<()> {
        self.conn.execute(
            "UPDATE transcripts SET status = ?2, progress = ?3 WHERE id = ?1",
            params![id, status, progress],
        )?;
        Ok(())
    }

    pub fn update_transcript_complete(
        &self,
        id: &str,
        text: &str,
        language: &str,
        segments_json: &str,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE transcripts SET status = 'completed', progress = 100.0, text = ?2, language = ?3, segments = ?4 WHERE id = ?1",
            params![id, text, language, segments_json],
        )?;
        Ok(())
    }

    /// (source, title, text, segments JSON) of one transcript.
    /// Language code of a transcript ("ru", "pt-br"…), if known.
    pub fn get_transcript_language(&self, id: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT COALESCE(language, '') FROM transcripts WHERE id = ?1",
                params![id],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .filter(|l| !l.trim().is_empty())
    }

    pub fn get_transcript_content(&self, id: &str) -> AppResult<Option<(String, String, String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT source, title, COALESCE(text, ''), COALESCE(segments, '') FROM transcripts WHERE id = ?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        Ok(match rows.next()? {
            Some(r) => Some((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            None => None,
        })
    }

    pub fn update_transcript_error(&self, id: &str, error: &str) -> AppResult<()> {
        self.conn.execute(
            "UPDATE transcripts SET status = 'error', error = ?2 WHERE id = ?1",
            params![id, error],
        )?;
        Ok(())
    }

    pub fn delete_transcript(&self, id: &str) -> AppResult<()> {
        self.conn
            .execute("DELETE FROM transcripts WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- Playlists ---

    pub fn insert_playlist(
        &self,
        id: &str,
        url: &str,
        title: &str,
        total_videos: i32,
    ) -> AppResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO playlists (id, url, title, total_videos, status, created_at, updated_at) 
             VALUES (?1, ?2, ?3, ?4, 'downloading', datetime('now'), datetime('now'))",
            params![id, url, title, total_videos],
        )?;
        Ok(())
    }

    pub fn update_playlist_progress(&self, id: &str, downloaded_videos: i32) -> AppResult<()> {
        self.conn.execute(
            "UPDATE playlists SET downloaded_videos = ?2, updated_at = datetime('now') WHERE id = ?1",
            params![id, downloaded_videos],
        )?;
        Ok(())
    }

    pub fn update_playlist_settings(
        &self,
        id: &str,
        naming_template: &str,
        auto_sync: bool,
    ) -> AppResult<()> {
        self.conn.execute(
            "UPDATE playlists SET naming_template = ?2, auto_sync = ?3, updated_at = datetime('now') WHERE id = ?1",
            params![id, naming_template, auto_sync as i32],
        )?;
        Ok(())
    }

    pub fn get_playlists(&self) -> AppResult<Vec<serde_json::Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, thumbnail, total_videos, downloaded_videos, status, naming_template, auto_sync, last_sync, created_at, updated_at FROM playlists ORDER BY created_at DESC"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "url": row.get::<_, String>(1)?,
                "title": row.get::<_, String>(2)?,
                "thumbnail": row.get::<_, String>(3)?,
                "totalVideos": row.get::<_, i32>(4)?,
                "downloadedVideos": row.get::<_, i32>(5)?,
                "status": row.get::<_, String>(6)?,
                "namingTemplate": row.get::<_, String>(7)?,
                "autoSync": row.get::<_, i32>(8)? != 0,
                "lastSync": row.get::<_, String>(9)?,
                "createdAt": row.get::<_, String>(10)?,
                "updatedAt": row.get::<_, String>(11)?,
            }))
        })?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row?);
        }
        Ok(result)
    }

    pub fn delete_playlist(&self, id: &str) -> AppResult<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    fn temp_db(tag: &str) -> (Database, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("ytdl-{tag}-{}.db", uuid::Uuid::new_v4()));
        let db = Database::new(&path).unwrap();
        db.migrate().unwrap();
        (db, path)
    }

    #[test]
    fn api_key_goes_to_the_password_store_not_the_file() {
        crate::secrets::backend::available(true);
        let (db, path) = temp_db("secret");
        db.save_setting("openai_api_key", " sk-test-123 ").unwrap();
        assert_eq!(db.raw_setting("openai_api_key").unwrap().as_deref(), Some(""));
        assert_eq!(db.get_setting("openai_api_key").unwrap().as_deref(), Some("sk-test-123"));
        assert_eq!(db.get_all_settings().unwrap()["openai_api_key"], "sk-test-123");
        // Clearing the field removes it from the store
        db.save_setting("openai_api_key", "").unwrap();
        assert_eq!(crate::secrets::get("openai_api_key").unwrap(), None);
        // Other settings are untouched
        db.save_setting("theme", "dark").unwrap();
        assert_eq!(db.raw_setting("theme").unwrap().as_deref(), Some("dark"));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn old_key_in_the_file_is_moved_on_start() {
        crate::secrets::backend::available(true);
        let (db, path) = temp_db("move");
        db.save_raw_setting("openai_api_key", "sk-old").unwrap();
        db.migrate_secrets().unwrap();
        assert_eq!(db.raw_setting("openai_api_key").unwrap().as_deref(), Some(""));
        assert_eq!(crate::secrets::get("openai_api_key").unwrap().as_deref(), Some("sk-old"));
        assert_eq!(db.get_setting("openai_api_key").unwrap().as_deref(), Some("sk-old"));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn without_a_store_the_key_stays_in_the_file() {
        crate::secrets::backend::available(false);
        let (db, path) = temp_db("nostore");
        db.save_setting("openai_api_key", "sk-local").unwrap();
        assert_eq!(db.raw_setting("openai_api_key").unwrap().as_deref(), Some("sk-local"));
        assert_eq!(db.get_setting("openai_api_key").unwrap().as_deref(), Some("sk-local"));
        db.migrate_secrets().unwrap();
        assert_eq!(db.raw_setting("openai_api_key").unwrap().as_deref(), Some("sk-local"));
        crate::secrets::backend::available(true);
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn fresh_db_migrates_and_round_trips_options() {
        let path = std::env::temp_dir().join(format!("ytdl-mig-{}.db", uuid::Uuid::new_v4()));
        let db = Database::new(&path).unwrap();
        db.migrate().unwrap();
        // Running migrations twice must be harmless.
        db.migrate().unwrap();

        db.insert_download_with_source("d1", "https://example.com/v", "T", "", "rss").unwrap();
        db.update_download_options("d1", r#"{"section":"1:00-2:00"}"#).unwrap();
        let core = db.get_download_core("d1").unwrap().unwrap();
        assert_eq!(core.options, r#"{"section":"1:00-2:00"}"#);

        // Interrupted downloads are reset to paused on startup.
        db.update_download_status("d1", "downloading").unwrap();
        assert_eq!(db.reset_interrupted_downloads().unwrap(), vec!["d1".to_string()]);
        assert_eq!(db.get_download_status("d1").as_deref(), Some("paused"));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn archive_remembers_videos_after_history_is_cleared() {
        let path = std::env::temp_dir().join(format!("ytdl-arch-{}.db", uuid::Uuid::new_v4()));
        let db = Database::new(&path).unwrap();
        db.migrate().unwrap();

        db.insert_download_with_source("a", "https://youtu.be/dQw4w9WgXcQ", "Song", "", "single").unwrap();
        db.update_download_complete("a", "/music/song.mp4", 10).unwrap();
        // A trimmed clip is not the whole video.
        db.insert_download_with_source("b", "https://vimeo.com/1", "Clip", "", "single").unwrap();
        db.update_download_options("b", r#"{"section":"0:10-0:20"}"#).unwrap();
        db.update_download_complete("b", "/clip.mp4", 5).unwrap();

        db.delete_download("a").unwrap();
        assert!(db.archive_contains("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5"));
        assert!(!db.archive_contains("https://vimeo.com/1"));
        assert_eq!(db.archive_count().unwrap(), 1);
        assert!(db.skip_downloaded());

        db.archive_clear().unwrap();
        assert!(!db.archive_contains("https://youtu.be/dQw4w9WgXcQ"));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
