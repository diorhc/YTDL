use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::Manager;
use tokio::process::Command;

use crate::error::{AppError, AppResult};

/// On Android, returns the shared storage base directory for files accessible by
/// both our app and Termux.  Prefers the `EXTERNAL_STORAGE` environment variable
/// (set by Android runtime), falling back to `/sdcard` which is a stable symlink
/// on all supported Android versions.
#[cfg(target_os = "android")]
pub fn android_shared_download_dir() -> String {
    let base = std::env::var("EXTERNAL_STORAGE").unwrap_or_else(|_| "/sdcard".to_string());
    format!("{}/Download/YTDL", base)
}

/// Directory used for short-lived check output files (yt-dlp version probes, etc.)
/// shared between our app and Termux on Android.
#[cfg(target_os = "android")]
pub fn android_shared_checks_dir() -> String {
    let base = android_shared_download_dir();
    let dir = format!("{}/.checks", base);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Directory for Termux download completion sentinel files.
/// After yt-dlp finishes, the shell command writes exit status here so the
/// Rust poller can detect completion and update the DB/UI.
#[cfg(target_os = "android")]
pub fn android_shared_status_dir() -> String {
    let base = android_shared_download_dir();
    let dir = format!("{}/.status", base);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Cached result of nativeLibraryDir detection (computed once per process lifetime).
#[cfg(target_os = "android")]
static NATIVE_LIB_DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
#[cfg(target_os = "android")]
static NATIVE_LIB_DIR_OVERRIDE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_native_lib_dir_override(path: String) {
    let candidate = PathBuf::from(path.trim());
    if candidate.as_os_str().is_empty() {
        return;
    }

    if candidate.exists() {
        let _ = NATIVE_LIB_DIR_OVERRIDE.set(candidate.clone());
        log::info!(
            "[set_native_lib_dir_override] Android native lib dir set via JNI: {}",
            candidate.display()
        );
    } else {
        log::warn!(
            "[set_native_lib_dir_override] JNI provided non-existing path: {}",
            candidate.display()
        );
    }
}

/// On Android, find the nativeLibraryDir where APK jniLibs are extracted.
/// This directory has execute permissions (unlike app_data_dir which is noexec).
/// Detection uses multiple strategies in order of reliability.
#[cfg(target_os = "android")]
pub fn get_native_lib_dir() -> Option<PathBuf> {
    if let Some(path) = NATIVE_LIB_DIR_OVERRIDE.get() {
        return Some(path.clone());
    }

    NATIVE_LIB_DIR.get_or_init(get_native_lib_dir_impl).clone()
}

#[cfg(target_os = "android")]
fn get_native_lib_dir_impl() -> Option<PathBuf> {
    use std::io::BufRead;

    // Known .so file names to look for
    let known_libs = [
        "libytdl_lib.so", "libc++_shared.so",
        "libytdlp.so", "libffmpeg.so", "libffprobe.so",
    ];

    // 0) MOST RELIABLE: read file written by MainActivity.kt on startup.
    //    MainActivity writes applicationInfo.nativeLibraryDir to files/native_lib_dir.txt
    let pkg = "com.ytdl.desktop";
    let cache_file = PathBuf::from(format!("/data/data/{}/files/native_lib_dir.txt", pkg));
    if let Ok(content) = std::fs::read_to_string(&cache_file) {
        let dir = PathBuf::from(content.trim());
        if dir.exists() {
            log::info!("[get_native_lib_dir] Found via MainActivity file: {}", dir.display());
            return Some(dir);
        }
    }

    // 1) LD_LIBRARY_PATH env var (not always set in process env, but cheap to check)
    if let Ok(ld_path) = std::env::var("LD_LIBRARY_PATH") {
        for part in ld_path.split(':') {
            if part.is_empty() { continue; }
            let path = PathBuf::from(part);
            for lib in &known_libs {
                if path.join(lib).exists() {
                    log::info!("[get_native_lib_dir] Found via LD_LIBRARY_PATH: {}", path.display());
                    return Some(path);
                }
            }
        }
    }

    // 2) /proc/self/maps — reliable since it shows all mapped .so files
    'maps: {
        let Ok(maps_file) = std::fs::File::open("/proc/self/maps") else { break 'maps; };
        let reader = std::io::BufReader::new(maps_file);

        for line in reader.lines().flatten() {
            let is_known = known_libs.iter().any(|lib| line.contains(lib));
            if !is_known || !line.contains("/data/app/") {
                continue;
            }

            let Some(path_start) = line.find('/') else { continue };
            let mut full_path = line[path_start..].trim().to_string();

            // Handle APK-in-zip: /path/base.apk!/lib/arm64-v8a/lib.so
            // With extractNativeLibs="true", the extracted dir is next to the APK
            if let Some((apk_path, inner)) = full_path.split_once('!') {
                let apk_parent = std::path::Path::new(apk_path).parent()
                    .unwrap_or(std::path::Path::new("/"));
                let arch = if inner.contains("arm64-v8a") { "arm64-v8a" } else { "arm64" };
                let candidate = apk_parent.join("lib").join(arch);
                if candidate.exists() {
                    log::info!("[get_native_lib_dir] Resolved apk-in-zip → extracted lib dir: {}", candidate.display());
                    return Some(candidate);
                }
                continue;
            }

            // Strip " (deleted)" suffix
            if let Some(stripped) = full_path.strip_suffix(" (deleted)") {
                full_path = stripped.to_string();
            }

            if let Some(parent) = std::path::Path::new(&full_path).parent() {
                let dir = parent.to_path_buf();
                if dir.exists() {
                    log::info!("[get_native_lib_dir] Found via /proc/self/maps: {}", dir.display());
                    return Some(dir);
                }
            }
        }
    }

    // 3) /proc/self/map_files/ — symlinks to all mapped files
    if let Ok(fds) = std::fs::read_dir("/proc/self/map_files") {
        for fd in fds.flatten() {
            if let Ok(target) = std::fs::read_link(fd.path()) {
                let target_str = target.to_string_lossy();
                if known_libs.iter().any(|lib| target_str.ends_with(lib))
                    && target_str.contains("/data/app/")
                {
                    if let Some(parent) = target.parent() {
                        if parent.exists() {
                            log::info!("[get_native_lib_dir] Found via /proc/self/map_files: {}", parent.display());
                            return Some(parent.to_path_buf());
                        }
                    }
                }
            }
        }
    }

    // 4) Direct package scan in /data/app/
    let data_app = PathBuf::from("/data/app");
    if let Ok(level1) = std::fs::read_dir(&data_app) {
        for entry1 in level1.flatten() {
            let top = entry1.path();
            if let Ok(level2) = std::fs::read_dir(&top) {
                for entry2 in level2.flatten() {
                    let app_dir = entry2.path();
                    let app_name = app_dir.file_name().unwrap_or_default().to_string_lossy();
                    if !app_name.starts_with(pkg) {
                        continue;
                    }
                    for arch in &["lib/arm64-v8a", "lib/arm64"] {
                        let candidate = app_dir.join(arch);
                        if known_libs.iter().any(|lib| candidate.join(lib).exists()) {
                            log::info!("[get_native_lib_dir] Found by package scan: {}", candidate.display());
                            return Some(candidate);
                        }
                    }
                }
            }
        }
    }

    log::warn!("[get_native_lib_dir] Could not determine nativeLibraryDir");
    None
}

/// Resolves the binary directory for storing yt-dlp, ffmpeg, and whisper binaries.
/// Uses app_data_dir on all platforms to ensure a user-writable location.
/// On Linux desktop, resource_dir typically points to read-only installation directories
/// (e.g., /usr/lib/ytdl/ or /opt/ytdl/), which causes OS Error 13 (Permission Denied).
/// On Android, uses app_data_dir which is always writable.
pub fn get_binary_dir(app_handle: &tauri::AppHandle) -> PathBuf {
    // Try app_data_dir first (writable on all platforms including Android)
    if let Ok(base_dir) = app_handle.path().app_data_dir() {
        let bin_dir = base_dir.join("binaries");
        log::info!("[get_binary_dir] Using app_data_dir: {}", bin_dir.display());
        return bin_dir;
    }

    // Fallback: try cache_dir
    if let Ok(base_dir) = app_handle.path().cache_dir() {
        let bin_dir = base_dir.join("binaries");
        log::warn!("[get_binary_dir] app_data_dir failed, using cache_dir: {}", bin_dir.display());
        return bin_dir;
    }

    // Last fallback: temp directory
    if let Ok(base_dir) = app_handle.path().temp_dir() {
        let bin_dir = base_dir.join("binaries");
        log::warn!("[get_binary_dir] cache_dir failed, using temp_dir: {}", bin_dir.display());
        return bin_dir;
    }

    // Absolute last resort - use current directory
    let bin_dir = PathBuf::from("binaries");
    log::error!("[get_binary_dir] All directories failed, using current dir: {}", bin_dir.display());
    bin_dir
}

/// The app's tools folder (yt-dlp, ffmpeg, deno). Set once at startup.
static TOOLS_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_tools_dir(dir: PathBuf) {
    let _ = TOOLS_DIR.set(dir);
}

/// PATH with the tools folder first, so yt-dlp finds the bundled Deno (its
/// default JavaScript runtime for YouTube) and ffmpeg without extra flags.
#[cfg(not(target_os = "android"))]
fn path_with_tools_dir() -> Option<std::ffi::OsString> {
    let dir = TOOLS_DIR.get()?;
    let mut parts = vec![dir.clone()];
    if let Some(existing) = std::env::var_os("PATH") {
        parts.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(parts).ok()
}

/// Create a Command that hides the console window on Windows
#[cfg(windows)]
pub fn create_hidden_command(program: &str) -> Command {
    #[allow(unused_imports)]
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    if let Some(path) = path_with_tools_dir() {
        cmd.env("PATH", path);
    }
    cmd
}

#[cfg(not(windows))]
pub fn create_hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);

    #[cfg(not(target_os = "android"))]
    if let Some(path) = path_with_tools_dir() {
        cmd.env("PATH", path);
    }

    // On Android, configure the process environment so that:
    //  1. PyInstaller-bundled one-file binaries (yt-dlp musl-static) can extract to TMPDIR
    //  2. PATH includes nativeLibraryDir and system bin directories
    //  3. LD_LIBRARY_PATH includes native libs directory
    //  4. Python and SSL env vars are set for Python-based yt-dlp
    #[cfg(target_os = "android")]
    {
        // ── Writable temp directory (needed by PyInstaller --onefile) ────────
        // Use the app's cache dir, NOT the system /tmp (which doesn't exist on Android)
        let cache_dir = get_android_cache_dir();
        if let Some(ref cache) = cache_dir {
            let tmpdir = cache.join("pytmp");
            let _ = std::fs::create_dir_all(&tmpdir);
            cmd.env("TMPDIR", tmpdir.to_string_lossy().to_string());

            // HOME: Python stores user-site packages under ~/.local
            // Point it to app data dir so pip --user works
            if let Some(app_data) = cache.parent() {
                cmd.env("HOME", app_data.to_string_lossy().to_string());

                // Python user-site path (for pip-installed yt-dlp, cookiecutter, etc.)
                let user_site = app_data.join("python_user_site");
                let _ = std::fs::create_dir_all(&user_site);
                cmd.env("PYTHONUSERBASE", user_site.to_string_lossy().to_string());
            }
        }

        // ── PATH ─────────────────────────────────────────────────────────────
        let mut path_dirs: Vec<String> = Vec::new();
        // nativeLibraryDir first (exec permission, contains libytdlp.so etc.)
        if let Some(native_dir) = get_native_lib_dir() {
            path_dirs.push(native_dir.to_string_lossy().to_string());
        }
        // System bins (always present on Android)
        path_dirs.push("/system/bin".to_string());
        path_dirs.push("/system/xbin".to_string());
        // Note: Termux bins are in a separate SELinux domain and CANNOT be
        // executed from this app's context on non-rooted Android.  We leave
        // them in PATH for informational purposes but execution will fail due
        // to SELinux type-enforcement.  The TermuxBridge (Intent) is the
        // correct way to delegate work to Termux.
        path_dirs.push("/data/data/com.termux/files/usr/bin".to_string());
        if let Ok(existing) = std::env::var("PATH") {
            path_dirs.push(existing);
        }
        cmd.env("PATH", path_dirs.join(":"));

        // ── LD_LIBRARY_PATH ──────────────────────────────────────────────────
        let mut ld_dirs: Vec<String> = Vec::new();
        if let Some(native_dir) = get_native_lib_dir() {
            ld_dirs.push(native_dir.to_string_lossy().to_string());
        }
        // System libs
        ld_dirs.push("/system/lib64".to_string());
        ld_dirs.push("/system/lib".to_string());
        if let Ok(existing) = std::env::var("LD_LIBRARY_PATH") {
            ld_dirs.push(existing);
        }
        // The bundled ffmpeg/ffprobe need the libraries youtubedl-android unpacks,
        // and only those: this is the path the library itself uses.
        if program.ends_with("libffmpeg.so") || program.ends_with("libffprobe.so") {
            if let Some(data) = cache_dir.as_ref().and_then(|c| c.parent()) {
                let packages = data.join("no_backup/youtubedl-android/packages");
                ld_dirs = ["python", "ffmpeg"]
                    .iter()
                    .map(|p| packages.join(p).join("usr/lib").to_string_lossy().to_string())
                    .collect();
            }
        }
        if !ld_dirs.is_empty() {
            cmd.env("LD_LIBRARY_PATH", ld_dirs.join(":"));
        }

        // ── SSL / Python TLS ─────────────────────────────────────────────────
        // Android system CA bundle (used by statically-compiled Python in yt-dlp)
        let android_ca_certs = [
            "/system/etc/security/cacerts",     // Android system CA directory
            "/data/data/com.termux/files/usr/etc/tls/cert.pem",  // Termux CA bundle
            "/data/data/com.termux/files/usr/lib/python3.12/site-packages/certifi/cacert.pem",
        ];
        // SSL_CERT_FILE: single-file CA bundle used by Python's ssl module
        for ca in &android_ca_certs {
            let p = std::path::Path::new(ca);
            if p.is_file() {
                cmd.env("SSL_CERT_FILE", ca);
                break;
            }
        }
        // SSL_CERT_DIR: directory of CA certs (used when SSL_CERT_FILE isn't set)
        if std::path::Path::new("/system/etc/security/cacerts").is_dir() {
            cmd.env("SSL_CERT_DIR", "/system/etc/security/cacerts");
        }

        // ── Python for yt-dlp module approach ───────────────────────────────
        // If yt-dlp is running as "python3 -m yt_dlp" from Termux Python,
        // PYTHONPATH must include the Termux site-packages
        if let Some(ref cache) = cache_dir {
            if let Some(app_data) = cache.parent() {
                let user_site = app_data.join("python_user_site");
                if let Ok(existing_pp) = std::env::var("PYTHONPATH") {
                    cmd.env(
                        "PYTHONPATH",
                        format!("{}:{}", user_site.display(), existing_pp),
                    );
                } else {
                    cmd.env("PYTHONPATH", user_site.to_string_lossy().to_string());
                }
            }
        }

        // ── Text/locale settings ─────────────────────────────────────────────
        cmd.env("LANG", "en_US.UTF-8");
        cmd.env("LC_ALL", "en_US.UTF-8");
    }

    cmd
}

/// Get the app's cache directory on Android.
/// Prefers JNI-provided path from Kotlin, falls back to heuristics.
#[cfg(target_os = "android")]
fn get_android_cache_dir() -> Option<PathBuf> {
    // 1) Best: use the cache dir set by Kotlin via JNI (most reliable)
    if let Some(cache_dir) = crate::android_bridge::get_app_cache_dir() {
        if cache_dir.exists() || std::fs::create_dir_all(cache_dir).is_ok() {
            return Some(cache_dir.clone());
        }
    }

    // 2) Try TMPDIR environment variable
    if let Ok(tmpdir) = std::env::var("TMPDIR") {
        let path = PathBuf::from(&tmpdir);
        if path.exists() || std::fs::create_dir_all(&path).is_ok() {
            return Some(path);
        }
    }

    // 3) Try to find from /proc/self/cmdline (contains package name)
    if let Ok(cmdline) = std::fs::read_to_string("/proc/self/cmdline") {
        let pkg = cmdline.trim_matches('\0').split('\0').next().unwrap_or("");
        if !pkg.is_empty() {
            let cache = PathBuf::from(format!("/data/data/{}/cache", pkg));
            if cache.exists() || std::fs::create_dir_all(&cache).is_ok() {
                return Some(cache);
            }
        }
    }

    // 4) Fallback for our known package
    let fallback = PathBuf::from("/data/data/com.ytdl.desktop/cache");
    if fallback.exists() || std::fs::create_dir_all(&fallback).is_ok() {
        return Some(fallback);
    }

    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub id: String,
    pub title: String,
    pub thumbnail: String,
    pub duration: f64,
    pub uploader: String,
    pub url: String,
    pub formats: Vec<VideoFormat>,
    /// yt-dlp `live_status`: `is_live`, `is_upcoming` (scheduled stream or
    /// premiere), `post_live`, `was_live`, `not_live`.
    pub live_status: Option<String>,
    /// Scheduled start of an upcoming stream / premiere (Unix seconds).
    pub release_timestamp: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFormat {
    pub format_id: String,
    pub ext: String,
    pub resolution: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub filesize: Option<i64>,
    pub vcodec: String,
    pub acodec: String,
    pub fps: Option<f64>,
    pub tbr: Option<f64>,
    pub format_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub id: String,
    pub title: String,
    pub url: String,
    pub index: usize,
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    pub id: String,
    pub title: String,
    pub entries: Vec<PlaylistEntry>,
    pub entry_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub id: String,
    pub progress: f64,
    pub speed: String,
    pub eta: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ActiveDownload {
    pub id: String,
    pub url: String,
    pub status: String,
    pub cancel_token: tokio::sync::watch::Sender<bool>,
    /// Latest overall progress 0–100 (taskbar / tray summary).
    pub progress: f64,
}

pub struct DownloadManager {
    pub active: HashMap<String, ActiveDownload>,
    /// Number of yt-dlp processes currently holding a download slot.
    running: usize,
    /// Signalled whenever a slot is released so queued downloads can start.
    slot_freed: std::sync::Arc<tokio::sync::Notify>,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            active: HashMap::new(),
            running: 0,
            slot_freed: std::sync::Arc::new(tokio::sync::Notify::new()),
        }
    }

    /// Try to take one of `max_concurrent` download slots.
    /// Returns `Err(notify)` with a handle to wait on when all slots are busy.
    pub fn try_acquire_slot(
        &mut self,
        max_concurrent: usize,
    ) -> Result<(), std::sync::Arc<tokio::sync::Notify>> {
        if self.running < max_concurrent.max(1) {
            self.running += 1;
            Ok(())
        } else {
            Err(self.slot_freed.clone())
        }
    }

    /// Release a slot taken with [`try_acquire_slot`] and wake queued downloads.
    pub fn release_slot(&mut self) {
        self.running = self.running.saturating_sub(1);
        self.slot_freed.notify_waiters();
    }

    /// Store the latest progress of a running download.
    pub fn set_progress(&mut self, id: &str, progress: f64) {
        if let Some(d) = self.active.get_mut(id) {
            d.progress = progress;
        }
    }

    /// `(running, queued, average progress of running)` for the taskbar/tray.
    pub fn summary(&self) -> (usize, usize, f64) {
        let running: Vec<&ActiveDownload> = self
            .active
            .values()
            .filter(|d| d.status == "downloading" || d.status == "merging")
            .collect();
        let queued = self.active.values().filter(|d| d.status == "queued").count();
        let avg = if running.is_empty() {
            0.0
        } else {
            running.iter().map(|d| d.progress).sum::<f64>() / running.len() as f64
        };
        (running.len(), queued, avg)
    }

    /// Mark a queued download as running (used for pause/resume bookkeeping).
    pub fn set_status(&mut self, id: &str, status: &str) {
        if let Some(d) = self.active.get_mut(id) {
            d.status = status.to_string();
        }
    }

    pub fn pause(&mut self, id: &str) -> bool {
        if let Some(download) = self.active.get_mut(id) {
            if download.status == "downloading" {
                download.status = "paused".to_string();
                return true;
            }
        }
        false
    }

    pub fn resume(&mut self, id: &str) -> bool {
        if let Some(download) = self.active.get_mut(id) {
            if download.status == "paused" {
                download.status = "downloading".to_string();
                return true;
            }
        }
        false
    }

    pub fn cancel(&mut self, id: &str) {
        if let Some(download) = self.active.get(id) {
            let _ = download.cancel_token.send(true);
        }
        self.active.remove(id);
    }

    /// Get count of currently active downloads
    pub fn get_active_count(&self) -> usize {
        self.active.iter()
            .filter(|(_, d)| d.status == "downloading")
            .count()
    }

    /// Check if we can start a new download based on the concurrent limit
    pub fn can_start_download(&self, max_concurrent: usize) -> bool {
        self.get_active_count() < max_concurrent
    }

    /// Get queued downloads (downloads waiting to start)
    pub fn get_queued_ids(&self) -> Vec<String> {
        self.active.iter()
            .filter(|(_, d)| d.status == "queued")
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// Resolves the yt-dlp binary path.
/// Priority:
/// 1) Environment variable YTDLP_PATH
/// 2) [Android] Bundled libytdlp.so in nativeLibraryDir
/// 3) [Android] Termux yt-dlp installation
/// 4) Installed binary in bin_dir
/// 5) System PATH
pub fn get_ytdlp_path(app_handle: &tauri::AppHandle) -> String {
    // Check environment variable first (for custom path)
    if let Ok(custom_path) = std::env::var("YTDLP_PATH") {
        if !custom_path.is_empty() && PathBuf::from(&custom_path).exists() {
            log::info!("[get_ytdlp_path] Using custom path from YTDLP_PATH: {}", custom_path);
            return custom_path;
        }
    }
    
    // On Android, check nativeLibraryDir first (has exec permissions for .so files).
    // NOTE: Bundled Linux ARM64 `yt-dlp` binaries will likely fail on Android because
    // they reference a Linux ELF interpreter (/lib/ld-linux-aarch64.so.1 or musl equiv.)
    // that does NOT exist on Android (uses /system/bin/linker64). The kernel returns
    // ENOENT ("No such file or directory") even though the file itself exists.
    // The working approach is Termux RUN_COMMAND — see commands.rs.
    #[cfg(target_os = "android")]
    {
        if let Some(native_dir) = get_native_lib_dir() {
            let native_ytdlp = native_dir.join("libytdlp.so");
            if native_ytdlp.exists() {
                log::info!("[get_ytdlp_path] Found bundled yt-dlp in nativeLibraryDir: {}", native_ytdlp.display());
                return native_ytdlp.to_string_lossy().to_string();
            }
        }
        // NOTE: Termux direct path checks (/data/data/com.termux/...) are unreachable
        // from our app's SELinux domain (untrusted_app). Even if yt-dlp is installed
        // in Termux, PathBuf::exists() always returns false due to SELinux denials.
        // Use android_bridge::run_termux_check() via RUN_COMMAND Intent instead.
    }
    
    let bin_name: &str = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let bin_dir = get_binary_dir(app_handle);
    let sidecar: PathBuf = bin_dir.join(bin_name);
    
    log::info!("[get_ytdlp_path] Looking for yt-dlp at: {}", sidecar.display());
    
    if sidecar.exists() {
        log::info!("[get_ytdlp_path] Found yt-dlp at: {}", sidecar.display());
        return sidecar.to_string_lossy().to_string();
    }
    
    log::warn!("[get_ytdlp_path] yt-dlp not found at {}, falling back to PATH", sidecar.display());
    
    // Fallback to PATH
    let fallback = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" }.to_string();
    log::info!("[get_ytdlp_path] Using fallback: {}", fallback);
    fallback
}

/// Resolves the ffmpeg binary path.
/// Priority:
/// 1) Environment variable FFMPEG_PATH
/// 2) [Android] Bundled libffmpeg.so in nativeLibraryDir
/// 3) [Android] Termux ffmpeg installation
/// 4) Installed binary in bin_dir
/// 5) System PATH
pub fn get_ffmpeg_path(app_handle: &tauri::AppHandle) -> String {
    // Check environment variable first (for custom path)
    if let Ok(custom_path) = std::env::var("FFMPEG_PATH") {
        if !custom_path.is_empty() && PathBuf::from(&custom_path).exists() {
            log::info!("[get_ffmpeg_path] Using custom path from FFMPEG_PATH: {}", custom_path);
            return custom_path;
        }
    }
    
    // On Android, check nativeLibraryDir first (same ELF interpreter caveat as yt-dlp).
    #[cfg(target_os = "android")]
    {
        if let Some(native_dir) = get_native_lib_dir() {
            let native_ffmpeg = native_dir.join("libffmpeg.so");
            if native_ffmpeg.exists() {
                log::info!("[get_ffmpeg_path] Found bundled ffmpeg in nativeLibraryDir: {}", native_ffmpeg.display());
                return native_ffmpeg.to_string_lossy().to_string();
            }
        }
        // NOTE: Termux direct path checks are unreachable — see get_ytdlp_path() comment.
    }
    
    let bin_name: &str = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let bin_dir = get_binary_dir(app_handle);
    let sidecar: PathBuf = bin_dir.join(bin_name);
    
    log::info!("[get_ffmpeg_path] Looking for ffmpeg at: {}", sidecar.display());
    
    if sidecar.exists() {
        log::info!("[get_ffmpeg_path] Found ffmpeg at: {}", sidecar.display());
        return sidecar.to_string_lossy().to_string();
    }
    
    log::warn!("[get_ffmpeg_path] ffmpeg not found at {}, falling back to PATH", sidecar.display());
    
    // Fallback to PATH
    let fallback = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }.to_string();
    log::info!("[get_ffmpeg_path] Using fallback: {}", fallback);
    fallback
}

/// Get ffprobe path (used alongside ffmpeg)
pub fn get_ffprobe_path(app_handle: &tauri::AppHandle) -> String {
    // On Android, check nativeLibraryDir first
    #[cfg(target_os = "android")]
    {
        if let Some(native_dir) = get_native_lib_dir() {
            let native_ffprobe = native_dir.join("libffprobe.so");
            if native_ffprobe.exists() {
                return native_ffprobe.to_string_lossy().to_string();
            }
        }
        
        // Check Termux
        let termux_path = "/data/data/com.termux/files/usr/bin/ffprobe";
        if PathBuf::from(termux_path).exists() {
            return termux_path.to_string();
        }
    }
    
    let bin_name: &str = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let bin_dir = get_binary_dir(app_handle);
    let sidecar: PathBuf = bin_dir.join(bin_name);
    
    if sidecar.exists() {
        return sidecar.to_string_lossy().to_string();
    }
    
    if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" }.to_string()
}

/// Fetch video metadata via yt-dlp --dump-json
pub async fn fetch_video_info(ytdlp: &str, url: &str, cookie_args: &[String]) -> AppResult<VideoInfo> {
    log::info!("[fetch_video_info] Using yt-dlp: {}", ytdlp);
    log::info!("[fetch_video_info] URL: {}", url);
    
    // --no-playlist: a "watch?v=..&list=.." URL must describe ONE video, otherwise
    // yt-dlp prints one JSON object per playlist entry and parsing fails.
    let output = create_hidden_command(ytdlp)
        .args(cookie_args)
        // --ignore-no-formats-error: an upcoming stream / premiere has no
        // formats yet; still return its title and start time.
        .args(["--dump-json", "--no-download", "--no-warnings", "--no-playlist", "--ignore-no-formats-error", url])
        .output()
        .await
        .map_err(|e| {
            let error_code = e.raw_os_error().unwrap_or(0);
            if error_code == 13 {
                log::error!("[fetch_video_info] Permission denied (OS error 13) when running yt-dlp at {}", ytdlp);
                AppError::YtDlp(format!(
                    "Permission denied (OS error 13) when running yt-dlp.\n\
                    Please ensure yt-dlp is properly installed and has execute permissions.\n\
                    Path: {}",
                    ytdlp
                ))
            } else {
                AppError::YtDlp(format!("Failed to execute yt-dlp: {}", e))
            }
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::YtDlp(format!(
            "yt-dlp exited with code {}: {}",
            output.status,
            stderr.trim()
        )));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| AppError::YtDlp(format!("Failed to parse yt-dlp JSON: {}", e)))?;

    parse_video_info_json_inner(&json, url)
}

/// Parse a yt-dlp JSON object into a VideoInfo struct.
/// Used by both `fetch_video_info` (desktop) and the Termux-based flow (Android).
pub fn parse_video_info_json(json: &serde_json::Value) -> AppResult<VideoInfo> {
    let url = json["webpage_url"]
        .as_str()
        .or_else(|| json["original_url"].as_str())
        .unwrap_or("");
    parse_video_info_json_inner(json, url)
}

fn parse_video_info_json_inner(json: &serde_json::Value, url: &str) -> AppResult<VideoInfo> {
    let formats = json["formats"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|f| {
            Some(VideoFormat {
                format_id: f["format_id"].as_str()?.to_string(),
                ext: f["ext"].as_str().unwrap_or("unknown").to_string(),
                resolution: f["resolution"].as_str().unwrap_or("?").to_string(),
                width: f["width"].as_i64(),
                height: f["height"].as_i64(),
                filesize: f["filesize"].as_i64().or(f["filesize_approx"].as_i64()),
                vcodec: f["vcodec"].as_str().unwrap_or("none").to_string(),
                acodec: f["acodec"].as_str().unwrap_or("none").to_string(),
                fps: f["fps"].as_f64(),
                tbr: f["tbr"].as_f64(),
                format_note: f["format_note"].as_str().unwrap_or("").to_string(),
            })
        })
        .collect();

    Ok(VideoInfo {
        id: json["id"].as_str().unwrap_or("").to_string(),
        title: json["title"].as_str().unwrap_or("Unknown").to_string(),
        thumbnail: json["thumbnail"].as_str().unwrap_or("").to_string(),
        duration: json["duration"].as_f64().unwrap_or(0.0),
        uploader: json["uploader"].as_str().unwrap_or("Unknown").to_string(),
        url: url.to_string(),
        formats,
        live_status: json["live_status"].as_str().map(str::to_string).or_else(|| {
            json["is_live"].as_bool().filter(|l| *l).map(|_| "is_live".to_string())
        }),
        release_timestamp: json["release_timestamp"].as_i64(),
    })
}

/// Fetch playlist metadata via yt-dlp --flat-playlist
pub async fn fetch_playlist_info(ytdlp: &str, url: &str, cookie_args: &[String]) -> AppResult<PlaylistInfo> {
    let output = create_hidden_command(ytdlp)
        .args(cookie_args)
        .args([
            "-J",
            "--flat-playlist",
            "--no-warnings",
            url,
        ])
        .output()
        .await
        .map_err(|e| AppError::YtDlp(format!("Failed to execute yt-dlp: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::YtDlp(format!(
            "yt-dlp exited with code {}: {}",
            output.status,
            stderr.trim()
        )));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| AppError::YtDlp(format!("Failed to parse yt-dlp JSON: {}", e)))?;
    Ok(parse_playlist_json(&json))
}

/// Parse `yt-dlp -J --flat-playlist` output (desktop and Android).
pub fn parse_playlist_json(json: &serde_json::Value) -> PlaylistInfo {
    let entries = json["entries"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let id = entry["id"].as_str()?;
            let title = entry["title"].as_str().unwrap_or("Unknown");
            
            // Try to get URL from entry
            let entry_url = if let Some(url_str) = entry["url"].as_str() {
                url_str.to_string()
            } else if let Some(webpage_url) = entry["webpage_url"].as_str() {
                webpage_url.to_string()
            } else if let Some(ie_key) = entry["ie_key"].as_str() {
                if ie_key.contains("Youtube") {
                    format!("https://www.youtube.com/watch?v={}", id)
                } else {
                    return None;
                }
            } else {
                return None;
            };

            Some(PlaylistEntry {
                id: id.to_string(),
                title: title.to_string(),
                url: entry_url,
                index: idx + 1,
                thumbnail: entry["thumbnail"].as_str().map(String::from),
            })
        })
        .collect::<Vec<_>>();

    PlaylistInfo {
        id: json["id"].as_str().unwrap_or("").to_string(),
        title: json["title"].as_str().unwrap_or("Playlist").to_string(),
        entry_count: entries.len(),
        entries,
    }
}

/// Extract a SHA-256 hash from a checksum file. Handles both `sha256sum`
/// output (`<hash>  file.zip`) and PowerShell's `Get-FileHash` format used
/// for Deno's Windows builds (`Hash      : ABC…`).
pub fn parse_sha256_file(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_hexdigit())
        .find(|tok| tok.len() == 64)
        .map(|h| h.to_lowercase())
}

/// Release asset name of Deno for this machine, or None if unsupported.
pub fn deno_asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("deno-x86_64-pc-windows-msvc.zip"),
        ("windows", "aarch64") => Some("deno-aarch64-pc-windows-msvc.zip"),
        ("macos", "x86_64") => Some("deno-x86_64-apple-darwin.zip"),
        ("macos", "aarch64") => Some("deno-aarch64-apple-darwin.zip"),
        ("linux", "x86_64") => Some("deno-x86_64-unknown-linux-gnu.zip"),
        ("linux", "aarch64") => Some("deno-aarch64-unknown-linux-gnu.zip"),
        _ => None,
    }
}

/// Translate a format id coming from the UI into yt-dlp arguments.
///
/// Accepts either a raw yt-dlp format selector (e.g. `137+140`) or one of the
/// quality keywords used by the settings page / playlist dialog
/// (`best`, `2160p`/`4k`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `audio`/`bestaudio`).
/// Returns the args and whether the result is audio-only.
pub fn resolve_format_args(format_id: Option<&str>, default_quality: &str) -> (Vec<String>, bool) {
    resolve_format_args_with(format_id, default_quality, &FormatPrefs::default())
}

/// How the user wants video and audio files made (Settings → Downloads).
#[derive(Debug, Clone, PartialEq)]
pub struct FormatPrefs {
    /// `mp4` | `mkv` | `webm`
    pub container: String,
    /// `best` (best codec, SDR) | `compatible` (H.264/AAC) | `hdr` (best codec, HDR allowed)
    pub video_codec: String,
    /// `best` (keep the source format) | `mp3` | `m4a` | `opus` | `flac` | `wav`
    pub audio_format: String,
    /// kbit/s for lossy audio formats
    pub audio_bitrate: u32,
}

impl Default for FormatPrefs {
    fn default() -> Self {
        Self {
            container: "mp4".into(),
            video_codec: "best".into(),
            audio_format: "best".into(),
            audio_bitrate: 192,
        }
    }
}

impl FormatPrefs {
    /// Read from stored settings, falling back to the defaults for anything unknown.
    pub fn from_settings(get: impl Fn(&str) -> String) -> Self {
        let d = Self::default();
        let pick = |key: &str, allowed: &[&str], default: &str| {
            let v = get(key).trim().to_lowercase();
            if allowed.contains(&v.as_str()) { v } else { default.to_string() }
        };
        Self {
            container: pick("container", &["mp4", "mkv", "webm"], &d.container),
            video_codec: pick("video_codec", &["best", "compatible", "hdr"], &d.video_codec),
            audio_format: pick("audio_format", &["best", "mp3", "m4a", "opus", "flac", "wav"], &d.audio_format),
            audio_bitrate: get("audio_bitrate")
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|b| (64..=320).contains(b))
                .unwrap_or(d.audio_bitrate),
        }
    }

    /// The file can carry a cover image (yt-dlp refuses WebM and WAV).
    pub fn can_hold_cover(&self, audio_only: bool) -> bool {
        if audio_only {
            self.audio_format != "wav"
        } else {
            self.container != "webm"
        }
    }

    /// yt-dlp -S: which of the formats that fit the selector wins.
    fn format_sort(&self, audio_only: bool) -> Option<String> {
        if audio_only {
            return match self.audio_format.as_str() {
                "m4a" => Some("acodec:aac".into()),
                "opus" => Some("acodec:opus".into()),
                _ => None,
            };
        }
        // HDR before fps: at low resolutions YouTube often has SDR only at
        // 30 fps, and an HDR 60 fps stream would win and look washed out
        let hdr = if self.video_codec == "hdr" { "hdr:12" } else { "hdr:sdr" };
        Some(match (self.container.as_str(), self.video_codec.as_str()) {
            ("webm", _) => format!("res,{hdr},fps,vcodec:vp9,acodec:opus"),
            // H.264 has no HDR, so it is only preferred for SDR
            (_, "compatible") => format!("res,{hdr},fps,vcodec:h264,acodec:aac"),
            _ => format!("res,{hdr},fps"),
        })
    }
}

/// `--remux-video` rules for the MP4 setting: `source>target`, the last is the fallback.
const MP4_REMUX_RULES: &str = "mp4>mp4/m4v>mp4/mov>mp4/webm>mp4/mkv>mkv/mkv";

/// [`resolve_format_args`] with the user's container, codec and audio choices.
pub fn resolve_format_args_with(
    format_id: Option<&str>,
    default_quality: &str,
    prefs: &FormatPrefs,
) -> (Vec<String>, bool) {
    let raw = format_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_quality)
        .to_lowercase();

    let capped = |h: u32| {
        format!(
            "bestvideo[height<={h}]+bestaudio/best[height<={h}]/bestvideo+bestaudio/best"
        )
    };

    let (selector, audio_only, raw_selector) = match raw.as_str() {
        "" | "best" => ("bestvideo+bestaudio/best".to_string(), false, false),
        "4k" | "2160p" | "2160" => (capped(2160), false, false),
        "1440p" | "1440" => (capped(1440), false, false),
        "1080p" | "1080" => (capped(1080), false, false),
        "720p" | "720" => (capped(720), false, false),
        "480p" | "480" => (capped(480), false, false),
        "360p" | "360" => (capped(360), false, false),
        "audio" | "bestaudio" => ("bestaudio/best".to_string(), true, false),
        // Anything else is treated as a raw yt-dlp selector picked in the quality dialog.
        _ => (format_id.unwrap_or("").trim().to_string(), false, true),
    };

    let mut args = vec!["-f".to_string(), selector];
    // A format picked by id is exactly what the user chose: no re-sorting.
    if !raw_selector {
        if let Some(sort) = prefs.format_sort(audio_only) {
            args.push("-S".to_string());
            args.push(sort);
        }
    }
    if audio_only {
        args.push("-x".to_string());
        if prefs.audio_format != "best" {
            args.push("--audio-format".to_string());
            args.push(prefs.audio_format.clone());
            if matches!(prefs.audio_format.as_str(), "mp3" | "m4a" | "opus") {
                args.push("--audio-quality".to_string());
                args.push(format!("{}K", prefs.audio_bitrate));
            }
        }
    } else {
        args.push("--merge-output-format".to_string());
        // A single-file format (no merge) is repacked into the container too,
        // but never a stream picked by id: that may be an audio-only stream
        let remux = match prefs.container.as_str() {
            "mkv" => {
                args.push("mkv".to_string());
                Some("mkv")
            }
            // WebM holds only VP9/AV1 + Opus/Vorbis: anything else falls back to MKV
            "webm" => {
                args.push("webm/mkv".to_string());
                None
            }
            _ => {
                args.push("mp4".to_string());
                // WebM/MOV become MP4 (the codecs fit); anything MP4 can't hold
                // without re-encoding (OGG/Theora, FLV, ...) becomes MKV instead
                // of failing; MP4 and MKV stay as they are
                Some(MP4_REMUX_RULES)
            }
        };
        if let (Some(target), false) = (remux, raw_selector) {
            args.push("--remux-video".to_string());
            args.push(target.to_string());
        }
    }
    (args, audio_only)
}

/// Machine-readable category for a download failure, so the UI can explain
/// what happened and offer the right action (cookies, update yt-dlp, …).
/// Derived from the message, so it also works for rows stored before this existed.
pub fn classify_download_error(message: &str) -> &'static str {
    let m = message.to_lowercase();
    let any = |needles: &[&str]| needles.iter().any(|n| m.contains(n));

    if any(&["failed to spawn yt-dlp", "failed to execute yt-dlp", "yt-dlp path:", "program not found"]) {
        "ytdlp_missing"
    } else if any(&["ffmpeg not found", "ffprobe and ffmpeg not found", "ffmpeg is not installed"]) {
        "ffmpeg_missing"
    } else if any(&["no space left", "not enough space", "errno 28", "read-only file system", "cannot create download folder"]) {
        "disk"
    } else if any(&["could not copy chrome cookie database", "cookie database is locked", "database is locked"]) {
        // Chromium keeps its cookie DB locked while running (Windows).
        "cookies_locked"
    } else if any(&[
        "failed to decrypt with dpapi",
        "failed to decrypt",
        "app-bound",
        "cookies database in",
        "unsupported browser specified for cookies",
        "does not look like a netscape format cookies file",
    ]) {
        "cookies_unreadable"
    } else if any(&["http error 429", "too many requests", "rate-limit", "rate limit"]) {
        "rate_limited"
    } else if any(&[
        "sign in to confirm",
        "private video",
        "members-only",
        "join this channel",
        "confirm your age",
        "age-restricted",
        "login required",
        "use --cookies",
        "cookies-from-browser",
        "registered users",
    ]) {
        "auth_required"
    } else if any(&[
        "available in your country",
        "geo restrict",
        "geo-restrict",
        "blocked it in your country",
        "ip address is blocked",
    ]) {
        "geo_blocked"
    } else if any(&[
        "requested format is not available",
        "no video formats found",
        "supported filetypes for thumbnail embedding",
    ]) {
        "format_unavailable"
    } else if any(&["unsupported url", "is not a valid url"]) {
        "unsupported_url"
    } else if any(&[
        "unable to extract",
        "nsig extraction failed",
        "signature extraction failed",
        "please report this issue",
        "latest version",
        // Python crashes inside an extractor: the site changed under it.
        "object is not subscriptable",
        "nonetype",
    ]) {
        "extractor_outdated"
    } else if any(&[
        "video unavailable",
        "has been removed",
        "does not exist",
        "http error 404",
        "has been terminated",
        "this live event will begin",
        "no video could be found",
        "is unavailable",
        "rights expired",
    ]) {
        "unavailable"
    } else if any(&[
        "unable to download webpage",
        "timed out",
        "getaddrinfo",
        "connection reset",
        "failed to resolve",
        "network is unreachable",
        "no route to host",
        "urlopen error",
        "ssl:",
        "connection refused",
        "actively refused",
        "failed to establish a new connection",
        "unable to connect to proxy",
        "proxy error",
        "remote end closed",
        "connection aborted",
        "temporary failure in name resolution",
        "name or service not known",
        "winerror 10054",
        "winerror 10060",
        "winerror 10065",
        "eof occurred in violation of protocol",
        "incompleteread",
        "content too short",
        "giving up after",
        "download stalled",
    ]) {
        "network"
    } else {
        "unknown"
    }
}

/// Per-download choices stored with the row (JSON in `downloads.options`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadOptions {
    /// Only download this time range, e.g. `"1:30-2:45"` (yt-dlp --download-sections).
    pub section: Option<String>,
    /// Folder under the download directory (playlist name), already sanitized.
    pub subfolder: Option<String>,
    /// Position in the playlist, used as a file name prefix (`03 - Title`).
    pub index: Option<usize>,
    /// Live stream: record from its beginning (`--live-from-start`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live_from_start: bool,
    /// Scheduled stream / premiere: wait until it starts (`--wait-for-video`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wait_for_video: bool,
    /// Live stream: also save the chat (`.live_chat.json`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live_chat: bool,
    /// Live stream: cut the finished recording into parts of N minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_minutes: Option<u32>,
}

impl DownloadOptions {
    /// yt-dlp arguments for the live choices.
    pub fn live_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.wait_for_video {
            // Check again every 1–5 minutes until the stream begins.
            args.push("--wait-for-video".to_string());
            args.push("60-300".to_string());
        }
        if self.live_from_start {
            args.push("--live-from-start".to_string());
        }
        args
    }
}

impl DownloadOptions {
    pub fn from_json(s: &str) -> Self {
        if s.trim().is_empty() {
            Self::default()
        } else {
            serde_json::from_str(s).unwrap_or_default()
        }
    }
    pub fn to_json(&self) -> String {
        if *self == Self::default() {
            String::new()
        } else {
            serde_json::to_string(self).unwrap_or_default()
        }
    }
}

/// Validate a trim range typed by the user: `start-end`, each `S`, `M:SS` or
/// `H:MM:SS`, with end after start. Returns the normalized range.
pub fn parse_section(input: &str) -> Result<String, String> {
    fn secs(part: &str) -> Option<u32> {
        let nums: Vec<u32> = part.trim().split(':').map(|p| p.parse::<u32>().ok()).collect::<Option<_>>()?;
        match nums.as_slice() {
            [s] => Some(*s),
            [m, s] if *s < 60 => Some(m * 60 + s),
            [h, m, s] if *m < 60 && *s < 60 => Some(h * 3600 + m * 60 + s),
            _ => None,
        }
    }
    let (a, b) = input
        .trim()
        .split_once('-')
        .ok_or_else(|| "Use the form start-end, e.g. 1:30-2:45".to_string())?;
    let (start, end) = (
        secs(a).ok_or_else(|| format!("Invalid start time: {}", a.trim()))?,
        secs(b).ok_or_else(|| format!("Invalid end time: {}", b.trim()))?,
    );
    if end <= start {
        return Err("End time must be after start time".to_string());
    }
    Ok(format!("{}-{}", a.trim(), b.trim()))
}

/// Make a user/site provided name safe as ONE folder name on every OS.
pub fn sanitize_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let short: String = trimmed.chars().take(100).collect();
    if short.is_empty() || short == ".." {
        "Playlist".to_string()
    } else {
        short
    }
}

/// Build the yt-dlp `-o` template from the folder layout setting and the
/// download's own options. `%` in user-provided parts is escaped.
pub fn build_output_template(
    download_dir: &str,
    layout: &str,
    opts: &DownloadOptions,
    file_suffix: &str,
) -> String {
    let esc = |s: &str| s.replace('%', "%%");
    let mut path = download_dir.trim_end_matches(['/', '\\']).to_string();
    if let Some(folder) = opts.subfolder.as_deref().filter(|f| !f.is_empty()) {
        path.push('/');
        path.push_str(&esc(folder));
    } else if layout == "channel" {
        path.push_str("/%(uploader,channel|Unknown)s");
    }
    let prefix = opts.index.map(|i| format!("{:02} - ", i)).unwrap_or_default();
    let section_tag = opts
        .section
        .as_deref()
        .map(|s| format!(" [{}]", s.replace(':', ".")))
        .unwrap_or_default();
    format!(
        "{}/{}%(title)s{}{}.%(ext)s",
        path,
        esc(&prefix),
        esc(file_suffix),
        esc(&section_tag)
    )
}

/// Whether `--embed-thumbnail` is safe for this format choice.
///
/// yt-dlp fails the whole download ("Supported filetypes for thumbnail
/// embedding are: mp3, mkv/mka, ogg/opus/flac, m4a/mp4/m4v/mov") when the
/// output is e.g. a single WEBM stream picked in the quality dialog. Only
/// embed when the container is guaranteed: quality keywords (merged into mp4
/// or extracted audio) and merged raw selectors (`137+140` → mp4).
pub fn can_embed_thumbnail(format_id: Option<&str>, default_quality: &str) -> bool {
    let raw = format_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_quality)
        .trim()
        .to_lowercase();
    matches!(
        raw.as_str(),
        "" | "best" | "4k" | "2160" | "2160p" | "1440" | "1440p" | "1080" | "1080p" | "720"
            | "720p" | "480" | "480p" | "360" | "360p" | "audio" | "bestaudio"
    ) || raw.contains('+')
}

/// Filename suffix that keeps different qualities of the same video apart.
///
/// Without it every quality is saved as `Title.mp4`; with `--continue`
/// yt-dlp then treats the existing file as "already downloaded" and silently
/// returns the old file instead of the quality the user picked.
/// Default/best keeps the plain name (backwards compatible).
pub fn quality_file_suffix(format_id: Option<&str>, default_quality: &str) -> String {
    let raw = format_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_quality)
        .trim()
        .to_lowercase();
    let tag = match raw.as_str() {
        "" | "best" => return String::new(),
        "4k" | "2160" | "2160p" => "2160p".to_string(),
        "audio" | "bestaudio" => return String::new(), // extension (.m4a/.opus) already differs
        other => other
            .chars()
            .map(|ch| match ch {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '[' | ']' => '_',
                c if c.is_control() => '_',
                c => c,
            })
            .collect(),
    };
    format!(" [{}]", tag)
}

/// Keep the last few stderr lines of yt-dlp so failures carry a real reason.
fn summarize_stderr(lines: &std::collections::VecDeque<String>) -> String {
    // Prefer explicit "ERROR:" lines, they are what the user needs to see.
    let errors: Vec<&str> = lines
        .iter()
        .filter(|l| l.contains("ERROR"))
        .map(|l| l.as_str())
        .collect();
    let picked: Vec<&str> = if errors.is_empty() {
        lines.iter().rev().take(3).rev().map(|l| l.as_str()).collect()
    } else {
        errors.into_iter().rev().take(2).rev().collect()
    };
    picked.join("\n").trim().to_string()
}

/// Run yt-dlp download with progress reporting
#[allow(clippy::too_many_arguments)]
pub async fn run_download(
    ytdlp: &str,
    ffmpeg: &str,
    url: &str,
    output_template: &str,
    format_args: &[String],
    extra_args: &[String],
    progress_tx: tokio::sync::mpsc::Sender<DownloadProgress>,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    download_id: String,
) -> AppResult<String> {
    let output_template = output_template.to_string();

    // For --ffmpeg-location: on Android with bundled .so files, create symlinks
    // from libffmpeg.so -> ffmpeg so yt-dlp can find them by standard name
    let ffmpeg_location = {
        let ffmpeg_path = std::path::Path::new(ffmpeg);
        if let Some(parent) = ffmpeg_path.parent() {
            // If ffmpeg is named libffmpeg.so (Android bundled), create symlinks
            #[cfg(unix)]
            {
                let ffmpeg_name = ffmpeg_path.file_name().unwrap_or_default().to_string_lossy();
                if ffmpeg_name == "libffmpeg.so" {
                    // Create symlink ffmpeg -> libffmpeg.so in a writable temp dir
                    if let Ok(app_cache) = std::env::var("TMPDIR") {
                        let link_dir = std::path::PathBuf::from(&app_cache).join("ffmpeg_links");
                        let _ = std::fs::create_dir_all(&link_dir);
                        let ffmpeg_link = link_dir.join("ffmpeg");
                        let ffprobe_link = link_dir.join("ffprobe");
                        let _ = std::fs::remove_file(&ffmpeg_link);
                        let _ = std::fs::remove_file(&ffprobe_link);
                        let _ = std::os::unix::fs::symlink(ffmpeg_path, &ffmpeg_link);
                        // Also link ffprobe
                        let ffprobe_so = parent.join("libffprobe.so");
                        if ffprobe_so.exists() {
                            let _ = std::os::unix::fs::symlink(&ffprobe_so, &ffprobe_link);
                        }
                        link_dir.to_string_lossy().to_string()
                    } else {
                        parent.to_string_lossy().to_string()
                    }
                } else {
                    parent.to_string_lossy().to_string()
                }
            }
            #[cfg(not(unix))]
            {
                parent.to_string_lossy().to_string()
            }
        } else {
            ffmpeg.to_string()
        }
    };

    let mut args = vec!["--ffmpeg-location".to_string(), ffmpeg_location];
    args.extend(base_download_args(&output_template));

    args.extend(format_args.iter().cloned());

    for extra in extra_args {
        args.push(extra.clone());
    }
    // "--" ends the options: a link can never be read as a yt-dlp flag
    args.push("--".to_string());
    args.push(url.to_string());

    log::info!("[run_download] Starting yt-dlp: {} {}", ytdlp, args.join(" "));
    log::info!("[run_download] Output template: {}", output_template);

    let mut command = create_hidden_command(ytdlp);
    command
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        // Never leave an orphaned yt-dlp behind if this task is dropped.
        .kill_on_drop(true);
    // Own process group so cancel can stop yt-dlp AND the ffmpeg it spawned.
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command
        .spawn()
        .map_err(|e| {
            let error_code = e.raw_os_error().unwrap_or(0);
            if error_code == 13 {
                log::error!("[run_download] Permission denied (OS error 13) when running yt-dlp at {}", ytdlp);
                AppError::Download(format!(
                    "Permission denied (OS error 13).\n\
                    yt-dlp path: {}\n\
                    Please check if yt-dlp is properly installed and has execute permissions.",
                    ytdlp
                ))
            } else {
                AppError::Download(format!("Failed to spawn yt-dlp: {}", e))
            }
        })?;

    let stdout = child.stdout.take()
        .ok_or_else(|| AppError::Download("Failed to capture yt-dlp stdout".to_string()))?;
    let stderr = child.stderr.take()
        .ok_or_else(|| AppError::Download("Failed to capture yt-dlp stderr".to_string()))?;
    let id = download_id.clone();
    let activity = std::sync::Arc::new(Activity::new());
    let out_activity = activity.clone();
    let err_activity = activity.clone();

    // Read stdout for progress. The task returns the final output path once
    // stdout closes, so the last `after_move:filepath` line is never lost.
    let stdout_handle = tokio::spawn(async move {
        use tokio::io::BufReader;
        let activity = out_activity;
        let mut lines = ProgressLines::new(BufReader::new(stdout));
        let mut output_path = String::new();
        let mut post_processing = false;
        let mut tracker = ProgressTracker::default();
        while let Ok(Some(line)) = lines.next_line().await {
            activity.touch();
            if tracker.observe_layout(&line) {
                if tracker.live {
                    let _ = progress_tx
                        .send(DownloadProgress {
                            id: id.clone(),
                            progress: 0.0,
                            speed: String::new(),
                            eta: String::new(),
                            status: "recording".to_string(),
                        })
                        .await;
                }
                continue;
            }
            if tracker.live && !post_processing {
                // Recording: report the size so far instead of a percentage
                // (sent in `eta`, which the UI shows as text).
                if let Some((size, speed)) = parse_live_progress(&line) {
                    activity.arm(true);
                    let _ = progress_tx
                        .send(DownloadProgress {
                            id: id.clone(),
                            progress: 0.0,
                            speed,
                            eta: size,
                            status: "recording".to_string(),
                        })
                        .await;
                    continue;
                }
            }
            if let Some((overall, speed, eta)) = tracker.observe_progress(&line) {
                activity.arm(true);
                let _ = progress_tx
                    .send(DownloadProgress {
                        id: id.clone(),
                        progress: overall,
                        speed,
                        eta,
                        status: "downloading".to_string(),
                    })
                    .await;
            }
            let entering_post_processing =
                tracker.all_streams_done() || is_post_processing_line(&line);
            if !post_processing && entering_post_processing {
                post_processing = true;
                // ffmpeg merging prints nothing for a while: not a stall.
                activity.arm(false);
                let _ = progress_tx
                    .send(DownloadProgress {
                        id: id.clone(),
                        progress: 100.0,
                        speed: String::new(),
                        eta: String::new(),
                        status: "merging".to_string(),
                    })
                    .await;
            }
            if let Some(found_path) = extract_output_file_path_from_line(&line) {
                output_path = found_path;
            }
        }
        output_path
    });

    // Drain stderr continuously: an unread pipe fills up and blocks yt-dlp forever.
    // Keep only the tail so error messages can be surfaced to the user.
    let stderr_handle = tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut lines = BufReader::new(stderr).lines();
        let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        while let Ok(Some(line)) = lines.next_line().await {
            err_activity.touch();
            if line.trim().is_empty() {
                continue;
            }
            if tail.len() >= 20 {
                tail.pop_front();
            }
            tail.push_back(line);
        }
        tail
    });

    // Wait for completion or cancellation
    tokio::select! {
        result = child.wait() => {
            let file_path = stdout_handle.await.unwrap_or_default();
            let stderr_tail = stderr_handle.await.unwrap_or_default();
            match result {
                Ok(status) if status.success() => {
                    if file_path.is_empty() {
                        Ok(download_id)
                    } else {
                        Ok(file_path)
                    }
                }
                Ok(status) => {
                    let reason = summarize_stderr(&stderr_tail);
                    if reason.is_empty() {
                        Err(AppError::Download(format!("yt-dlp exited with code: {}", status)))
                    } else {
                        Err(AppError::Download(reason))
                    }
                }
                Err(e) => Err(AppError::Download(format!("yt-dlp process error: {}", e))),
            }
        }
        _ = wait_for_cancel(cancel_rx) => {
            kill_process_tree(&mut child).await;
            stdout_handle.abort();
            stderr_handle.abort();
            Err(AppError::Cancelled)
        }
        idle = activity.wait_for_stall() => {
            // No data for a long time (dead socket after sleep, Wi-Fi switch):
            // stop yt-dlp and report a network error, so the download waits
            // for the network and continues from the partial file.
            log::warn!("[run_download] {}: no data for {} s, restarting", download_id, idle.as_secs());
            kill_process_tree(&mut child).await;
            stdout_handle.abort();
            stderr_handle.abort();
            Err(AppError::Download(format!(
                "ERROR: download stalled: no data for {} s",
                idle.as_secs()
            )))
        }
    }
}

/// How long a running download may receive nothing before it is restarted.
static STALL_TIMEOUT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(90_000);
/// Right after the computer wakes up, a silent download is restarted sooner.
const STALL_AFTER_WAKE: std::time::Duration = std::time::Duration::from_secs(15);

/// Counts system wake-ups seen by [`watch_for_sleep`].
static WAKE_COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Notices that the computer slept: a 5 s timer that returns much later by
/// the wall clock means the system was suspended. Runs for the app's life.
pub async fn watch_for_sleep() {
    use std::time::{Duration, SystemTime};
    loop {
        let before = SystemTime::now();
        tokio::time::sleep(Duration::from_secs(5)).await;
        let gap = SystemTime::now().duration_since(before).unwrap_or_default();
        if slept(gap) {
            WAKE_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            log::info!("[download] system woke up after about {} s", gap.as_secs());
        }
    }
}

/// Whether a 5 s timer that took `gap` by the wall clock spanned a sleep.
fn slept(gap: std::time::Duration) -> bool {
    gap > std::time::Duration::from_secs(30)
}

/// When yt-dlp last printed something, and whether silence counts as a stall
/// (only while data is being downloaded, not before the start or while merging).
struct Activity {
    last: std::sync::Mutex<std::time::Instant>,
    armed: std::sync::atomic::AtomicBool,
}

impl Activity {
    fn new() -> Self {
        Self {
            last: std::sync::Mutex::new(std::time::Instant::now()),
            armed: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn touch(&self) {
        if let Ok(mut last) = self.last.lock() {
            *last = std::time::Instant::now();
        }
    }

    fn arm(&self, on: bool) {
        self.armed.store(on, std::sync::atomic::Ordering::SeqCst);
    }

    /// Resolves with the silence length once the download has stalled.
    async fn wait_for_stall(&self) -> std::time::Duration {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        let mut wakes = WAKE_COUNT.load(Ordering::SeqCst);
        let mut woke_at: Option<Instant> = None;
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now_wakes = WAKE_COUNT.load(Ordering::SeqCst);
            if now_wakes != wakes {
                wakes = now_wakes;
                woke_at = Some(Instant::now());
            }
            let last = self.last.lock().map(|l| *l).unwrap_or_else(|_| Instant::now());
            let timeout = Duration::from_millis(STALL_TIMEOUT_MS.load(Ordering::SeqCst));
            if let Some(idle) = stall_due(
                self.armed.load(Ordering::SeqCst),
                last,
                woke_at,
                Instant::now(),
                timeout,
            ) {
                return idle;
            }
        }
    }
}

/// The silence length when a download counts as stalled: no output for
/// `timeout`, or for a short while after a wake-up with nothing since.
fn stall_due(
    armed: bool,
    last: std::time::Instant,
    woke_at: Option<std::time::Instant>,
    now: std::time::Instant,
    timeout: std::time::Duration,
) -> Option<std::time::Duration> {
    if !armed {
        return None;
    }
    let idle = now.saturating_duration_since(last);
    if idle >= timeout {
        return Some(idle);
    }
    if let Some(woke) = woke_at {
        if last < woke && now.saturating_duration_since(woke) >= STALL_AFTER_WAKE {
            return Some(idle);
        }
    }
    None
}

/// Arguments every download uses (desktop and Android): progress lines,
/// output template, final path + stream layout prints, resume, single item.
pub fn base_download_args(output_template: &str) -> Vec<String> {
    vec![
        "--newline".to_string(),
        "--progress".to_string(),
        "--no-warnings".to_string(),
        "-o".to_string(),
        output_template.to_string(),
        "--print".to_string(),
        "after_move:filepath".to_string(),
        // Stream layout for an overall progress bar (video+audio are downloaded
        // one after another, each going 0→100 %). Printed once before download.
        "--print".to_string(),
        format!("before_dl:{}", STREAMS_PRINT_TEMPLATE),
        "--no-simulate".to_string(),
        // Enable partial download resume (yt-dlp supports continuing partial files)
        "--continue".to_string(),
        // A dead connection fails in 30 s instead of hanging (custom flags,
        // added later, still override this).
        "--socket-timeout".to_string(),
        "30".to_string(),
        // Single-item downloads must never expand into a whole playlist.
        "--no-playlist".to_string(),
    ]
}

/// Video metadata through whichever yt-dlp this platform uses
/// (embedded plugin on Android when available, executable elsewhere).
pub async fn video_info_for(app: &tauri::AppHandle, url: &str) -> AppResult<VideoInfo> {
    #[cfg(target_os = "android")]
    if crate::android_ytdl::is_ready(app).await {
        return crate::android_ytdl::video_info(app, url).await;
    }
    let ytdlp = get_ytdlp_path(app);
    fetch_video_info(&ytdlp, url, &crate::cookies::cookie_args_for(app)).await
}

pub async fn playlist_info_for(app: &tauri::AppHandle, url: &str) -> AppResult<PlaylistInfo> {
    #[cfg(target_os = "android")]
    if crate::android_ytdl::is_ready(app).await {
        return crate::android_ytdl::playlist_info(app, url).await;
    }
    let ytdlp = get_ytdlp_path(app);
    fetch_playlist_info(&ytdlp, url, &crate::cookies::cookie_args_for(app)).await
}

/// Output lines split on `\n` and also on `\r` (a tool that redraws its
/// progress with `\r` would otherwise show none until the line ends).
/// Blank pieces are skipped.
pub struct ProgressLines<R> {
    reader: R,
    buf: Vec<u8>,
}

impl<R: tokio::io::AsyncBufRead + Unpin> ProgressLines<R> {
    pub fn new(reader: R) -> Self {
        Self { reader, buf: Vec::new() }
    }

    pub async fn next_line(&mut self) -> std::io::Result<Option<String>> {
        use tokio::io::AsyncBufReadExt;
        loop {
            let available = self.reader.fill_buf().await?;
            if available.is_empty() {
                if self.buf.is_empty() {
                    return Ok(None);
                }
                let line = String::from_utf8_lossy(&self.buf).into_owned();
                self.buf.clear();
                return Ok(Some(line));
            }
            match available.iter().position(|b| *b == b'\n' || *b == b'\r') {
                Some(pos) => {
                    self.buf.extend_from_slice(&available[..pos]);
                    self.reader.consume(pos + 1);
                    let line = String::from_utf8_lossy(&self.buf).into_owned();
                    self.buf.clear();
                    if !line.trim().is_empty() {
                        return Ok(Some(line));
                    }
                }
                None => {
                    let n = available.len();
                    self.buf.extend_from_slice(available);
                    self.reader.consume(n);
                }
            }
        }
    }
}

/// Marker + template printed by yt-dlp before the download starts:
/// `YTDL_STREAMS <id0> <size0> <id1> <size1>` (missing values print as `NA`).
const STREAMS_MARKER: &str = "YTDL_STREAMS";
const STREAMS_PRINT_TEMPLATE: &str = "YTDL_STREAMS %(requested_formats.0.format_id|NA)s \
%(requested_formats.0.filesize,requested_formats.0.filesize_approx|NA)s \
%(requested_formats.1.format_id|NA)s \
%(requested_formats.1.filesize,requested_formats.1.filesize_approx|NA)s \
%(is_live|NA)s";

/// Turns yt-dlp's per-stream progress (video 0→100 %, then audio 0→100 %)
/// into one monotonic 0→100 % value for the whole download.
///
/// Because we always pass `--print`, yt-dlp runs in quiet mode: it prints NO
/// `[download] Destination:` or `[Merger]` lines, only progress lines. The one
/// reliable stream boundary is the completion line
/// `[download] 100% of 218.53KiB in 00:00:00 at 1.77MiB/s`.
#[derive(Debug)]
pub struct ProgressTracker {
    /// Share of the total for each stream; sums to 1.0.
    weights: Vec<f64>,
    stream: usize,
    /// The current stream printed its completion line.
    stream_done: bool,
    /// Last raw percentage within the current stream (to detect a reset).
    stream_pct: f64,
    last: f64,
    /// The video is a live stream being recorded (no total size, no %).
    pub live: bool,
}

impl Default for ProgressTracker {
    fn default() -> Self {
        Self { weights: vec![1.0], stream: 0, stream_done: false, stream_pct: 0.0, last: 0.0, live: false }
    }
}

impl ProgressTracker {
    /// Handles the layout marker line. Returns `true` when the line was the
    /// internal marker (it must not reach the UI or be taken for a file path).
    pub fn observe_layout(&mut self, line: &str) -> bool {
        let Some(rest) = line.trim().strip_prefix(STREAMS_MARKER) else {
            return false;
        };
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let size = |i: usize| parts.get(i).and_then(|s| s.parse::<f64>().ok()).filter(|v| *v > 0.0);
        self.live = parts.get(4).is_some_and(|s| s.eq_ignore_ascii_case("true"));
        let has_second = parts.get(2).is_some_and(|s| *s != "NA");
        self.weights = if has_second {
            match (size(1), size(3)) {
                (Some(a), Some(b)) => vec![a / (a + b), b / (a + b)],
                // Sizes unknown: video is usually ~90 % of the bytes.
                _ => vec![0.9, 0.1],
            }
        } else {
            vec![1.0]
        };
        true
    }

    /// Parses a progress line and returns the overall percentage (never decreasing).
    pub fn observe_progress(&mut self, line: &str) -> Option<(f64, String, String)> {
        let (pct, speed, eta) = parse_ytdlp_progress(line)?;
        let last_stream = self.weights.len() - 1;

        // A new stream starts after a completion line, or (fallback) when the
        // percentage clearly resets.
        if self.stream < last_stream && (self.stream_done || pct + 5.0 < self.stream_pct) {
            self.stream += 1;
            self.stream_done = false;
        }
        self.stream_pct = pct;
        if pct >= 100.0 && is_completion_line(line) {
            self.stream_done = true;
        }

        let before: f64 = self.weights[..self.stream].iter().sum();
        let overall = ((before + self.weights[self.stream] * pct / 100.0) * 100.0).clamp(0.0, 100.0);
        self.last = self.last.max(overall);
        Some((self.last, speed, eta))
    }

    /// Every expected stream has finished downloading: yt-dlp is now merging /
    /// embedding (in quiet mode this is the only way to know).
    pub fn all_streams_done(&self) -> bool {
        self.stream_done && self.stream == self.weights.len() - 1
    }
}

/// `[download] 100% of 218.53KiB in 00:00:00 at 1.77MiB/s`
fn is_completion_line(line: &str) -> bool {
    let l = line.trim();
    l.starts_with("[download]") && l.contains("% of") && l.contains(" in ") && !l.contains("ETA")
}

/// yt-dlp post-processing steps run after the byte download hits 100 %.
pub fn is_post_processing_line(line: &str) -> bool {
    let l = line.trim_start();
    l.starts_with("[Merger]")
        || l.starts_with("[ExtractAudio]")
        || l.starts_with("[EmbedThumbnail]")
        || l.starts_with("[Metadata]")
        || l.starts_with("[VideoConvertor]")
        || l.starts_with("[VideoRemuxer]")
}

/// Stop yt-dlp together with its children (ffmpeg merger / post-processors).
/// Killing only the parent leaves ffmpeg running and the output file locked.
async fn kill_process_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        #[cfg(windows)]
        {
            let _ = create_hidden_command("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await;
        }
        #[cfg(unix)]
        {
            // Negative PID = the whole process group created with process_group(0).
            let _ = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", pid)])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await;
        }
    }
    let _ = child.kill().await;
}

/// How many times one download waits for the network and continues.
pub const MAX_NETWORK_RETRIES: u32 = 8;

/// Delay before checking the network again after the `attempt`-th failure:
/// 10 s, 20 s, 40 s, then once a minute.
pub fn network_backoff(attempt: u32) -> std::time::Duration {
    let secs = 10u64.saturating_mul(1 << attempt.saturating_sub(1).min(3));
    std::time::Duration::from_secs(secs.min(60))
}

/// What [`run_with_network_retries`] reports between attempts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RetryEvent {
    /// The `n`-th network failure: waiting for the network.
    Waiting(u32),
    /// The network is back: the next attempt starts.
    Resumed,
}

/// Runs `attempt` and, after each network error, waits with `wait(n)` and
/// runs it again (at most [`MAX_NETWORK_RETRIES`] times). `wait` returns
/// `false` when the download was paused or cancelled meanwhile.
pub async fn run_with_network_retries<A, AF, W, WF, E, EF>(
    mut attempt: A,
    mut wait: W,
    mut event: E,
) -> AppResult<String>
where
    A: FnMut() -> AF,
    AF: std::future::Future<Output = AppResult<String>>,
    W: FnMut(u32) -> WF,
    WF: std::future::Future<Output = bool>,
    E: FnMut(RetryEvent) -> EF,
    EF: std::future::Future<Output = ()>,
{
    let mut retries = 0u32;
    loop {
        let res = attempt().await;
        let retry = match &res {
            Err(AppError::Download(msg)) => {
                classify_download_error(msg) == "network" && retries < MAX_NETWORK_RETRIES
            }
            _ => false,
        };
        if !retry {
            return res;
        }
        retries += 1;
        event(RetryEvent::Waiting(retries)).await;
        if !wait(retries).await {
            return Err(AppError::Cancelled);
        }
        event(RetryEvent::Resumed).await;
    }
}

/// Whether the internet answers (YouTube or Cloudflare, port 443).
pub async fn network_available() -> bool {
    use std::time::Duration;
    for host in [("www.youtube.com", 443u16), ("1.1.1.1", 443u16)] {
        let connect = tokio::net::TcpStream::connect(host);
        if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(5), connect).await {
            return true;
        }
    }
    false
}

/// Waits after a network error until the internet is back (at most 30 min).
/// Returns `false` when the download was paused or cancelled meanwhile.
pub async fn wait_for_network(attempt: u32, cancel_rx: tokio::sync::watch::Receiver<bool>) -> bool {
    use std::time::{Duration, Instant};
    let sleep = |d: Duration| {
        let rx = cancel_rx.clone();
        async move {
            tokio::select! {
                _ = tokio::time::sleep(d) => true,
                _ = wait_for_cancel(rx) => false,
            }
        }
    };
    if !sleep(network_backoff(attempt)).await {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(30 * 60);
    while !network_available().await && Instant::now() < deadline {
        if !sleep(Duration::from_secs(5)).await {
            return false;
        }
    }
    !*cancel_rx.borrow()
}

/// Resolve a future once the cancel flag flips to `true`.
pub async fn wait_until_cancelled(rx: tokio::sync::watch::Receiver<bool>) {
    wait_for_cancel(rx).await
}

async fn wait_for_cancel(mut rx: tokio::sync::watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            // Channel closed, just wait forever
            std::future::pending::<()>().await;
        }
    }
}

pub fn extract_output_file_path_from_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(STREAMS_MARKER) {
        return None;
    }

    if !trimmed.starts_with('[')
        && std::path::Path::new(trimmed).extension().is_some()
    {
        return Some(trimmed.to_string());
    }

    if let Some(rest) = trimmed.strip_prefix("[download] Destination: ") {
        let candidate = rest.trim();
        if std::path::Path::new(candidate).extension().is_some() {
            return Some(candidate.to_string());
        }
    }

    if let Some(rest) = trimmed.strip_prefix("[download] ") {
        if let Some(path_part) = rest.strip_suffix(" has already been downloaded") {
            let candidate = path_part.trim();
            if std::path::Path::new(candidate).extension().is_some() {
                return Some(candidate.to_string());
            }
        }
    }

    if let Some(rest) = trimmed.strip_prefix("[Merger] Merging formats into ") {
        let candidate = rest
            .trim()
            .trim_matches('"')
            .to_string();
        if std::path::Path::new(&candidate).extension().is_some() {
            return Some(candidate);
        }
    }

    None
}

/// Parse yt-dlp progress line like "[download]  50.0% of ~100MiB at 5.00MiB/s ETA 00:10"
/// A live recording's progress line has no percentage:
/// `[download]   12.30MiB at  1.20MiB/s (00:01:05)` → (`12.30MiB`, `1.20MiB/s`).
pub fn parse_live_progress(line: &str) -> Option<(String, String)> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"\[download\]\s+~?\s*(\d+(?:\.\d+)?\s?[KMGT]?i?B)(?:\s+at\s+(\S+))?").unwrap()
    });
    let cap = re.captures(line)?;
    let size = cap.get(1)?.as_str().replace(' ', "");
    let speed = cap
        .get(2)
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.starts_with("Unknown"))
        .unwrap_or_default();
    Some((size, speed))
}

fn parse_ytdlp_progress(line: &str) -> Option<(f64, String, String)> {
    use std::sync::OnceLock;

    static RE_PROGRESS: OnceLock<regex::Regex> = OnceLock::new();
    static RE_SPEED: OnceLock<regex::Regex> = OnceLock::new();
    static RE_ETA: OnceLock<regex::Regex> = OnceLock::new();

    if !line.contains("[download]") || !line.contains('%') {
        return None;
    }

    let re_progress = RE_PROGRESS.get_or_init(|| regex::Regex::new(r"(\d+\.?\d*)%").unwrap());
    let re_speed = RE_SPEED.get_or_init(|| regex::Regex::new(r"at\s+(\S+)").unwrap());
    let re_eta = RE_ETA.get_or_init(|| regex::Regex::new(r"ETA\s+(\S+)").unwrap());

    let progress = {
        let cap = re_progress.captures(line)?;
        cap.get(1)?.as_str().parse::<f64>().ok()?
    };

    let speed = re_speed
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();

    let eta = re_eta
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();

    Some((progress, speed, eta))
}

#[cfg(test)]
mod format_tests {
    use super::*;

    #[tokio::test]
    async fn progress_lines_split_on_carriage_returns() {
        let data: &[u8] = b"\r   \r[#a 1MiB/9MiB(11%) CN:8]\r[#a 5MiB/9MiB(55%) CN:8]\r\nC:\\out.mp4\r\nlast";
        let mut lines = ProgressLines::new(tokio::io::BufReader::new(data));
        let mut got = Vec::new();
        while let Some(l) = lines.next_line().await.unwrap() {
            got.push(l);
        }
        assert_eq!(got, vec!["[#a 1MiB/9MiB(11%) CN:8]", "[#a 5MiB/9MiB(55%) CN:8]", "C:\\out.mp4", "last"]);
    }

    #[test]
    fn dead_proxy_is_a_network_error() {
        let m = "ERROR: [youtube] x: Unable to download API page: SocksHTTPSConnection(host='www.youtube.com', port=443): Failed to establish a new connection: [WinError 10061] No connection could be made because the target machine actively refused it";
        assert_eq!(classify_download_error(m), "network");
    }

    #[test]
    fn prefs_shape_format_arguments() {
        let mkv = FormatPrefs { container: "mkv".into(), ..Default::default() };
        let (args, _) = resolve_format_args_with(Some("1080p"), "best", &mkv);
        assert!(args.windows(2).any(|w| w == ["--merge-output-format", "mkv"]));
        assert!(args.windows(2).any(|w| w == ["--remux-video", "mkv"]));
        assert!(args.windows(2).any(|w| w == ["-S", "res,hdr:sdr,fps"]));

        let compat = FormatPrefs { video_codec: "compatible".into(), ..Default::default() };
        let (args, _) = resolve_format_args_with(None, "best", &compat);
        assert!(args.windows(2).any(|w| w == ["-S", "res,hdr:sdr,fps,vcodec:h264,acodec:aac"]));

        let mp3 = FormatPrefs { audio_format: "mp3".into(), audio_bitrate: 320, ..Default::default() };
        let (args, audio) = resolve_format_args_with(Some("audio"), "best", &mp3);
        assert!(audio);
        assert!(args.windows(2).any(|w| w == ["--audio-format", "mp3"]));
        assert!(args.windows(2).any(|w| w == ["--audio-quality", "320K"]));

        // A stream picked by id is not re-sorted or remuxed (it may be audio only)
        let (args, _) = resolve_format_args_with(Some("251"), "best", &FormatPrefs::default());
        assert!(!args.contains(&"-S".to_string()));
        assert!(!args.contains(&"--remux-video".to_string()));
    }

    #[test]
    fn prefs_from_settings_reject_unknown_values() {
        let p = FormatPrefs::from_settings(|k| match k {
            "container" => "avi".into(),
            "audio_format" => "OPUS".into(),
            "audio_bitrate" => "9000".into(),
            _ => String::new(),
        });
        assert_eq!(p.container, "mp4");
        assert_eq!(p.audio_format, "opus");
        assert_eq!(p.audio_bitrate, 192);
        assert!(!FormatPrefs { container: "webm".into(), ..Default::default() }.can_hold_cover(false));
    }

    #[test]
    fn quality_keywords_map_to_capped_selectors() {
        let (args, audio) = resolve_format_args(Some("1080p"), "best");
        assert!(!audio);
        assert_eq!(args[0], "-f");
        assert!(args[1].starts_with("bestvideo[height<=1080]"));
        assert!(args.contains(&"--merge-output-format".to_string()));
    }

    #[test]
    fn audio_keyword_extracts_audio() {
        let (args, audio) = resolve_format_args(Some("bestaudio"), "best");
        assert!(audio);
        assert_eq!(args, vec!["-f", "bestaudio/best", "-x"]);
    }

    #[test]
    fn missing_format_uses_default_quality() {
        let (args, _) = resolve_format_args(None, "720p");
        assert!(args[1].starts_with("bestvideo[height<=720]"));
        let (args, _) = resolve_format_args(Some("  "), "best");
        assert_eq!(args[1], "bestvideo+bestaudio/best");
    }

    #[test]
    fn different_qualities_get_different_file_names() {
        assert_eq!(quality_file_suffix(None, "best"), "");
        assert_eq!(quality_file_suffix(Some("best"), "1080p"), "");
        assert_eq!(quality_file_suffix(None, "1080p"), " [1080p]");
        assert_eq!(quality_file_suffix(Some("4k"), "best"), " [2160p]");
        assert_eq!(quality_file_suffix(Some("137+140"), "best"), " [137+140]");
        assert_eq!(quality_file_suffix(Some("bestvideo[height<=720]/best"), "best"), " [bestvideo_height_=720__best]");
        assert_eq!(quality_file_suffix(Some("audio"), "best"), "");
    }

    #[test]
    fn thumbnail_embedding_only_for_safe_containers() {
        assert!(can_embed_thumbnail(None, "best"));
        assert!(can_embed_thumbnail(Some("1080p"), "best"));
        assert!(can_embed_thumbnail(Some("audio"), "best"));
        assert!(can_embed_thumbnail(Some("137+140"), "best"));
        // single raw stream (e.g. 240p WEBM from the dialog) → may not support it
        assert!(!can_embed_thumbnail(Some("242"), "best"));
    }

    #[test]
    fn output_template_layouts() {
        let none = DownloadOptions::default();
        assert_eq!(build_output_template("D:/dl/", "flat", &none, ""), "D:/dl/%(title)s.%(ext)s");
        assert_eq!(
            build_output_template("D:/dl", "channel", &none, " [1080p]"),
            "D:/dl/%(uploader,channel|Unknown)s/%(title)s [1080p].%(ext)s"
        );
        let pl = DownloadOptions { subfolder: Some("My 100% list".into()), index: Some(3), ..Default::default() };
        assert_eq!(
            build_output_template("D:/dl", "channel", &pl, ""),
            "D:/dl/My 100%% list/03 - %(title)s.%(ext)s"
        );
        let trim = DownloadOptions { section: Some("1:30-2:45".into()), ..Default::default() };
        assert_eq!(build_output_template("D:/dl", "flat", &trim, ""), "D:/dl/%(title)s [1.30-2.45].%(ext)s");
    }

    #[test]
    fn sections_are_validated() {
        assert_eq!(parse_section(" 1:30 - 2:45 ").unwrap(), "1:30-2:45");
        assert_eq!(parse_section("90-120").unwrap(), "90-120");
        assert!(parse_section("1:00:00-1:30:00").is_ok());
        assert!(parse_section("2:00-1:00").is_err());
        assert!(parse_section("1:75-2:00").is_err());
        assert!(parse_section("abc").is_err());
        assert!(parse_section("--exec").is_err());
    }

    #[test]
    fn folder_names_are_sanitized_and_options_roundtrip() {
        assert_eq!(sanitize_folder_name("A/B: C?"), "A_B_ C_");
        assert_eq!(sanitize_folder_name("  ..  "), "Playlist");
        assert_eq!(sanitize_folder_name(&"x".repeat(300)).len(), 100);
        let o = DownloadOptions { section: Some("1-2".into()), subfolder: None, index: Some(1), ..Default::default() };
        assert_eq!(DownloadOptions::from_json(&o.to_json()), o);
        assert_eq!(DownloadOptions::default().to_json(), "");
        assert_eq!(DownloadOptions::from_json("garbage"), DownloadOptions::default());
    }

    #[test]
    fn child_processes_get_tools_dir_first_on_path() {
        let dir = std::env::temp_dir().join("ytdl-tools-test");
        set_tools_dir(dir.clone());
        let cmd = create_hidden_command("yt-dlp");
        let path = cmd
            .as_std()
            .get_envs()
            .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case("PATH"))
            .and_then(|(_, v)| v.map(|v| v.to_os_string()))
            .expect("PATH is set for child processes");
        let first = std::env::split_paths(&path).next().unwrap();
        // OnceLock: another test may have set it first; either way it must lead.
        assert_eq!(first, TOOLS_DIR.get().unwrap().clone());
    }

    #[test]
    fn checksum_files_in_both_formats() {
        let ps = "\nAlgorithm : SHA256\nHash      : CBA84B26E0DF5AE7F74FC66B86A95B866872A86292EBD84FA1E959927EDD93BF\nPath      : C:\\a\\deno.zip\n";
        assert_eq!(
            parse_sha256_file(ps).as_deref(),
            Some("cba84b26e0df5ae7f74fc66b86a95b866872a86292ebd84fa1e959927edd93bf")
        );
        let unix = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  deno.zip";
        assert_eq!(parse_sha256_file(unix).unwrap().len(), 64);
        assert_eq!(parse_sha256_file("no hash here"), None);
        assert!(deno_asset_name().is_some(), "dev machines are supported targets");
    }

    #[test]
    fn raw_selector_is_passed_through() {
        let (args, audio) = resolve_format_args(Some("137+140"), "best");
        assert!(!audio);
        assert_eq!(args[1], "137+140");
    }

    #[test]
    fn stderr_summary_prefers_error_lines() {
        let mut tail = std::collections::VecDeque::new();
        tail.push_back("[youtube] abc: Downloading webpage".to_string());
        tail.push_back("ERROR: [youtube] abc: Video unavailable".to_string());
        tail.push_back("some trailing noise".to_string());
        assert_eq!(summarize_stderr(&tail), "ERROR: [youtube] abc: Video unavailable");
    }

    #[test]
    fn progress_line_is_parsed() {
        let p = parse_ytdlp_progress("[download]  42.5% of ~10.00MiB at  2.00MiB/s ETA 00:05").unwrap();
        assert!((p.0 - 42.5).abs() < f64::EPSILON);
        assert_eq!(p.1, "2.00MiB/s");
        assert_eq!(p.2, "00:05");
    }
}

#[cfg(test)]
mod tracker_and_classify_tests {
    use super::*;

    // Real output of yt-dlp 2026.11.23 for "Me at the zoo", best video+audio:
    // quiet mode (because of --print) prints only progress + completion lines.
    const REAL_QUIET_OUTPUT: &[&str] = &[
        "YTDL_STREAMS 395 223779 251 252182",
        "[download]   0.5% of  218.53KiB at  506.31KiB/s ETA 00:00",
        "[download]  50.0% of  218.53KiB at    2.00MiB/s ETA 00:00",
        "[download] 100.0% of  218.53KiB at    3.54MiB/s ETA 00:00",
        "[download] 100% of  218.53KiB in 00:00:00 at 1.77MiB/s",
        "[download]   0.4% of  246.27KiB at  325.29KiB/s ETA 00:00",
        "[download]  50.0% of  246.27KiB at    3.00MiB/s ETA 00:00",
        "[download] 100.0% of  246.27KiB at    5.80MiB/s ETA 00:00",
        "[download] 100% of  246.27KiB in 00:00:00 at 2.89MiB/s",
    ];

    #[test]
    fn real_quiet_output_gives_monotonic_weighted_progress() {
        let mut t = ProgressTracker::default();
        let mut seen = Vec::new();
        for line in REAL_QUIET_OUTPUT {
            if t.observe_layout(line) {
                continue;
            }
            seen.push(t.observe_progress(line).unwrap().0);
        }
        let w0 = 223779.0 / (223779.0 + 252182.0) * 100.0; // ≈ 47 %
        assert!(seen.windows(2).all(|w| w[1] >= w[0]), "went backwards: {seen:?}");
        assert!((seen[3] - w0).abs() < 0.01, "video done = video share: {seen:?}");
        assert!((seen[5] - (w0 + (100.0 - w0) * 0.5)).abs() < 0.01, "audio half-way: {seen:?}");
        assert!((seen.last().unwrap() - 100.0).abs() < 0.01);
        assert!(t.all_streams_done(), "merging must be detected after the last stream");
    }

    #[test]
    fn merging_is_not_signalled_after_the_first_stream() {
        let mut t = ProgressTracker::default();
        for line in &REAL_QUIET_OUTPUT[..5] {
            if !t.observe_layout(line) {
                t.observe_progress(line);
            }
        }
        assert!(!t.all_streams_done());
    }

    #[test]
    fn unknown_sizes_use_default_split_and_single_stream_is_identity() {
        let mut t = ProgressTracker::default();
        t.observe_layout("YTDL_STREAMS 137 NA 140 NA");
        let p = t.observe_progress("[download] 100.0% of 9MiB at 1MiB/s ETA 00:00").unwrap().0;
        assert!((p - 90.0).abs() < 0.01);

        let mut single = ProgressTracker::default();
        single.observe_layout("YTDL_STREAMS NA NA NA NA");
        let p = single.observe_progress("[download]  42.0% of 9MiB at 1MiB/s ETA 00:05").unwrap().0;
        assert!((p - 42.0).abs() < 0.01);
        single.observe_progress("[download] 100% of 9MiB in 00:00:03 at 3MiB/s");
        assert!(single.all_streams_done());
    }

    #[test]
    fn percentage_reset_without_completion_line_still_advances() {
        let mut t = ProgressTracker::default();
        t.observe_layout("YTDL_STREAMS 1 900 2 100");
        t.observe_progress("[download]  80.0% of 900B at 1KiB/s ETA 00:01");
        let p = t.observe_progress("[download]  10.0% of 100B at 1KiB/s ETA 00:01").unwrap().0;
        assert!((p - 91.0).abs() < 0.01, "{p}");
    }

    #[test]
    fn marker_line_is_never_an_output_path() {
        assert_eq!(extract_output_file_path_from_line("YTDL_STREAMS 1.0 2 x.y NA"), None);
    }

    #[test]
    fn errors_are_classified() {
        let cases = [
            ("ERROR: [youtube] abc: Sign in to confirm you are not a bot", "auth_required"),
            ("ERROR: [youtube] abc: Private video. Sign in if you have been granted access", "auth_required"),
            ("ERROR: unable to download video data: HTTP Error 429: Too Many Requests", "rate_limited"),
            ("ERROR: [youtube] abc: Video unavailable", "unavailable"),
            ("ERROR: Requested format is not available. Use --list-formats", "format_unavailable"),
            ("ERROR: [youtube] abc: nsig extraction failed: You may experience throttling", "extractor_outdated"),
            ("ERROR: Unsupported URL: https://example.com", "unsupported_url"),
            ("ERROR: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>", "network"),
            ("ERROR: Postprocessing: ffprobe and ffmpeg not found", "ffmpeg_missing"),
            ("Failed to spawn yt-dlp: program not found", "ytdlp_missing"),
            ("ERROR: unable to write data: [Errno 28] No space left on device", "disk"),
            ("ERROR: The uploader has not made this video available in your country", "geo_blocked"),
            ("ERROR: [TikTok] 674: Your IP address is blocked from accessing this post", "geo_blocked"),
            ("ERROR: [Reddit] 6rr: Account authentication is required. Use --cookies-from-browser", "auth_required"),
            ("ERROR: Could not copy Chrome cookie database. See  https://github.com/yt-dlp/yt-dlp/issues/7271 for more info", "cookies_locked"),
            ("ERROR: Failed to decrypt with DPAPI. See  https://github.com/yt-dlp/yt-dlp/issues/10927 for more info", "cookies_unreadable"),
            ("ERROR: could not find firefox cookies database in /home/x/.mozilla", "cookies_unreadable"),
            ("ERROR: 'cookies.txt' does not look like a Netscape format cookies file", "cookies_unreadable"),
            ("ERROR: [twitter] 643: No video could be found in this tweet", "unavailable"),
            ("ERROR: [ArteTV] 109: Video is not available in this language edition of Arte or broadcast rights expired", "unavailable"),
            ("ERROR: 'NoneType' object is not subscriptable", "extractor_outdated"),
            ("ERROR: [TikTok] 704: Unable to download webpage: curl: (28) Connection timed out after 20013 milliseconds", "network"),
            ("ERROR: unable to download video data: <urlopen error [WinError 10054] An existing connection was forcibly closed>", "network"),
            ("ERROR: fragment 12 not found, unable to continue: Giving up after 10 fragment retries", "network"),
            ("ERROR: [Errno -3] Temporary failure in name resolution", "network"),
            ("something weird", "unknown"),
        ];
        for (msg, code) in cases {
            assert_eq!(classify_download_error(msg), code, "{msg}");
        }
    }

    #[test]
    fn live_layout_and_progress_are_recognised() {
        let mut t = ProgressTracker::default();
        assert!(t.observe_layout("YTDL_STREAMS 299 NA 140 NA True"));
        assert!(t.live);
        assert_eq!(
            parse_live_progress("[download]   12.30MiB at  1.20MiB/s (00:01:05)"),
            Some(("12.30MiB".to_string(), "1.20MiB/s".to_string()))
        );
        assert_eq!(
            parse_live_progress("[download] 3.5MiB at Unknown B/s (00:00:04) (frag 3/?)"),
            Some(("3.5MiB".to_string(), String::new()))
        );
        let mut vod = ProgressTracker::default();
        assert!(vod.observe_layout("YTDL_STREAMS 299 100 140 10 False"));
        assert!(!vod.live);
        // Old two-stream layout lines (no live field) still parse.
        assert!(vod.observe_layout("YTDL_STREAMS 299 100 140 10"));
        assert!(!vod.live);
    }

    #[test]
    fn live_choices_map_to_yt_dlp_flags() {
        let opts = DownloadOptions { live_from_start: true, wait_for_video: true, ..Default::default() };
        assert_eq!(opts.live_args(), vec!["--wait-for-video", "60-300", "--live-from-start"]);
        assert_eq!(DownloadOptions::default().live_args(), Vec::<String>::new());
        // Unset flags are not stored, so old rows keep an empty options string.
        assert_eq!(DownloadOptions::default().to_json(), "");
        let json = DownloadOptions { live_from_start: true, ..Default::default() }.to_json();
        assert_eq!(DownloadOptions::from_json(&json).live_from_start, true);
    }

    #[test]
    fn upcoming_stream_info_keeps_start_time() {
        let json = serde_json::json!({
            "id": "abc", "title": "Premiere", "webpage_url": "https://www.youtube.com/watch?v=abc",
            "live_status": "is_upcoming", "release_timestamp": 1_900_000_000i64
        });
        let info = parse_video_info_json(&json).unwrap();
        assert_eq!(info.live_status.as_deref(), Some("is_upcoming"));
        assert_eq!(info.release_timestamp, Some(1_900_000_000));
        assert!(info.formats.is_empty());
    }

    #[test]
    fn network_retries_back_off_up_to_a_minute() {
        let secs: Vec<u64> = (1..=6).map(|a| network_backoff(a).as_secs()).collect();
        assert_eq!(secs, vec![10, 20, 40, 60, 60, 60]);
    }

    #[tokio::test]
    async fn waiting_for_the_network_stops_on_cancel() {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let wait = tokio::spawn(wait_for_network(1, rx));
        tx.send(true).unwrap();
        let done = tokio::time::timeout(std::time::Duration::from_secs(2), wait).await;
        assert_eq!(done.expect("returns quickly").unwrap(), false);
    }
}

/// End-to-end tests of `run_download` against a fake yt-dlp script, covering
/// progress, output-path capture, stderr error reporting and cancellation.
#[cfg(test)]
mod run_download_tests {
    use super::*;
    use std::path::PathBuf;

    fn fake_ytdlp(name: &str, windows_body: &str, unix_body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ytdl-test-{}-{}", name, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        if cfg!(windows) {
            let p = dir.join("yt-dlp.cmd");
            std::fs::write(&p, format!("@echo off\r\n{}", windows_body.replace('\n', "\r\n"))).unwrap();
            p
        } else {
            let p = dir.join("yt-dlp");
            std::fs::write(&p, format!("#!/bin/sh\n{}", unix_body)).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            p
        }
    }

    async fn run(
        script: &std::path::Path,
        cancel_after: Option<std::time::Duration>,
    ) -> (AppResult<String>, Vec<DownloadProgress>) {
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let keep_alive = if let Some(delay) = cancel_after {
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let _ = cancel_tx.send(true);
            });
            None
        } else {
            Some(cancel_tx)
        };
        let out_dir = std::env::temp_dir();
        let result = run_download(
            &script.to_string_lossy(),
            "ffmpeg",
            "https://www.youtube.com/watch?v=test",
            &format!("{}/%(title)s.%(ext)s", out_dir.to_string_lossy()),
            &["-f".to_string(), "best".to_string()],
            &[],
            tx,
            cancel_rx,
            "id-1".to_string(),
        )
        .await;
        drop(keep_alive);
        let mut events = Vec::new();
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        (result, events)
    }

    #[tokio::test]
    async fn reports_overall_progress_and_final_path() {
        let script = fake_ytdlp(
            "ok",
            concat!(
                "echo YTDL_STREAMS 137 900 140 100\n",
                "echo [download]  50.0%% of 900B at 1.00KiB/s ETA 00:01\n",
                "echo [download] 100%% of 900B in 00:00:01 at 1.00KiB/s\n",
                "echo [download] 100.0%% of 100B at 1.00KiB/s ETA 00:00\n",
                "echo [download] 100%% of 100B in 00:00:00 at 1.00KiB/s\n",
                "echo final-output.mp4\n",
            ),
            concat!(
                "echo 'YTDL_STREAMS 137 900 140 100'\n",
                "echo '[download]  50.0% of 900B at 1.00KiB/s ETA 00:01'\n",
                "echo '[download] 100% of 900B in 00:00:01 at 1.00KiB/s'\n",
                "echo '[download] 100.0% of 100B at 1.00KiB/s ETA 00:00'\n",
                "echo '[download] 100% of 100B in 00:00:00 at 1.00KiB/s'\n",
                "echo 'final-output.mp4'\n",
            ),
        );
        let (result, events) = run(&script, None).await;
        assert_eq!(result.unwrap(), "final-output.mp4");

        let downloading: Vec<f64> = events
            .iter()
            .filter(|e| e.status == "downloading")
            .map(|e| e.progress)
            .collect();
        assert_eq!(downloading.len(), 4, "{downloading:?}");
        assert!(
            downloading.windows(2).all(|w| w[1] >= w[0]),
            "progress went backwards: {downloading:?}"
        );
        assert!((downloading[0] - 45.0).abs() < 0.01);
        assert!((downloading[1] - 90.0).abs() < 0.01, "{downloading:?}");
        assert!((downloading[3] - 100.0).abs() < 0.01);
        assert!(events.iter().any(|e| e.status == "merging"));
    }

    #[tokio::test]
    async fn failure_carries_the_yt_dlp_error_line() {
        let script = fake_ytdlp(
            "err",
            concat!(
                "echo [youtube] test: Downloading webpage\n",
                "echo ERROR: [youtube] test: Private video 1>&2\n",
                "exit /b 1\n",
            ),
            concat!(
                "echo '[youtube] test: Downloading webpage'\n",
                "echo 'ERROR: [youtube] test: Private video' >&2\n",
                "exit 1\n",
            ),
        );
        let (result, _) = run(&script, None).await;
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("Private video"), "{msg}");
        assert_eq!(classify_download_error(&msg), "auth_required");
    }

    #[tokio::test]
    async fn cancellation_stops_the_process_quickly() {
        let script = fake_ytdlp(
            "cancel",
            concat!(
                "echo [download]   1.0%% of 1MiB at 1KiB/s ETA 10:00\n",
                "ping -n 30 127.0.0.1 >nul\n",
            ),
            concat!(
                "echo '[download]   1.0% of 1MiB at 1KiB/s ETA 10:00'\n",
                "sleep 30\n",
            ),
        );
        let started = std::time::Instant::now();
        let (result, _) = run(&script, Some(std::time::Duration::from_millis(500))).await;
        assert!(matches!(result, Err(AppError::Cancelled)), "{result:?}");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "took {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn a_silent_download_is_restarted_as_a_network_error() {
        let script = fake_ytdlp(
            "stall",
            concat!(
                "echo [download]   1.0%% of 1MiB at 1KiB/s ETA 10:00\n",
                "ping -n 30 127.0.0.1 >nul\n",
            ),
            concat!(
                "echo '[download]   1.0% of 1MiB at 1KiB/s ETA 10:00'\n",
                "sleep 30\n",
            ),
        );
        STALL_TIMEOUT_MS.store(2_000, std::sync::atomic::Ordering::SeqCst);
        let started = std::time::Instant::now();
        let (result, _) = run(&script, None).await;
        STALL_TIMEOUT_MS.store(90_000, std::sync::atomic::Ordering::SeqCst);
        let Err(AppError::Download(msg)) = result else {
            panic!("expected a stall error, got {result:?}");
        };
        assert!(msg.contains("download stalled"), "{msg}");
        assert_eq!(classify_download_error(&msg), "network");
        assert!(started.elapsed() < std::time::Duration::from_secs(15), "took {:?}", started.elapsed());
    }

    #[tokio::test]
    async fn a_dropped_connection_is_retried_until_it_finishes() {
        let script = fake_ytdlp(
            "retry",
            concat!(
                "if exist \"%~dp0marker\" (\n",
                "  echo after-retry.mp4\n",
                "  exit /b 0\n",
                ")\n",
                "type nul > \"%~dp0marker\"\n",
                "echo [download]  10.0%% of 1MiB at 1KiB/s ETA 10:00\n",
                "echo ERROR: unable to download video data: [WinError 10054] An existing connection was forcibly closed 1>&2\n",
                "exit /b 1\n",
            ),
            concat!(
                "d=$(dirname \"$0\")\n",
                "if [ -f \"$d/marker\" ]; then echo after-retry.mp4; exit 0; fi\n",
                "touch \"$d/marker\"\n",
                "echo '[download]  10.0% of 1MiB at 1KiB/s ETA 10:00'\n",
                "echo 'ERROR: unable to download video data: [Errno 104] Connection reset by peer' >&2\n",
                "exit 1\n",
            ),
        );
        let mut events = Vec::new();
        let mut waits = Vec::new();
        let result = run_with_network_retries(
            || async { run(&script, None).await.0 },
            |n| {
                waits.push(n);
                async { true }
            },
            |e| {
                events.push(e);
                async {}
            },
        )
        .await;
        assert_eq!(result.unwrap(), "after-retry.mp4");
        assert_eq!(waits, vec![1]);
        assert_eq!(events, vec![RetryEvent::Waiting(1), RetryEvent::Resumed]);
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;

    fn network_error() -> AppResult<String> {
        Err(AppError::Download("ERROR: [Errno 11001] getaddrinfo failed".into()))
    }

    #[tokio::test]
    async fn gives_up_after_the_retry_limit() {
        let mut attempts = 0;
        let result = run_with_network_retries(
            || {
                attempts += 1;
                async { network_error() }
            },
            |_| async { true },
            |_| async {},
        )
        .await;
        assert!(matches!(result, Err(AppError::Download(_))));
        assert_eq!(attempts, MAX_NETWORK_RETRIES + 1);
    }

    #[tokio::test]
    async fn other_errors_are_not_retried() {
        let mut attempts = 0;
        let result = run_with_network_retries(
            || {
                attempts += 1;
                async { Err(AppError::Download("ERROR: Video unavailable. This video is private".into())) }
            },
            |_| async { true },
            |_| async {},
        )
        .await;
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }

    #[tokio::test]
    async fn pausing_while_waiting_stops_the_retries() {
        let result = run_with_network_retries(|| async { network_error() }, |_| async { false }, |_| async {}).await;
        assert!(matches!(result, Err(AppError::Cancelled)));
    }

    #[test]
    fn stalls_only_count_while_downloading() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let later = |s| t0 + Duration::from_secs(s);
        let timeout = Duration::from_secs(90);
        assert_eq!(stall_due(false, t0, None, later(500), timeout), None);
        assert_eq!(stall_due(true, t0, None, later(60), timeout), None);
        assert_eq!(stall_due(true, t0, None, later(90), timeout), Some(Duration::from_secs(90)));
        // Woke up at 20 s with no data since: restart 15 s later.
        assert_eq!(stall_due(true, t0, Some(later(20)), later(30), timeout), None);
        assert!(stall_due(true, t0, Some(later(20)), later(35), timeout).is_some());
        // Data arrived after waking: back to the normal timeout.
        assert_eq!(stall_due(true, later(25), Some(later(20)), later(40), timeout), None);
    }

    #[test]
    fn a_late_timer_means_the_computer_slept() {
        assert!(!slept(std::time::Duration::from_secs(6)));
        assert!(slept(std::time::Duration::from_secs(600)));
    }
}
