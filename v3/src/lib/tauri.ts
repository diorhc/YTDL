import { invoke } from "@tauri-apps/api/core";
import type { OfflineJob } from "@/lib/offlineTranslate";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// --- Download types ---
export interface DownloadItem {
  id: string;
  url: string;
  title: string;
  thumbnail?: string;
  status: DownloadStatus;
  progress: number;
  speed?: string;
  eta?: string;
  filePath?: string;
  fileSize?: number;
  formatId?: string;
  formatLabel?: string;
  error?: string;
  /** Category of `error`, see lib/downloadErrors.ts */
  errorCode?: string;
  priority?: number;
  source?: "single" | "playlist" | "rss";
  createdAt: string;
  updatedAt?: string;
}

export type DownloadStatus =
  | "queued"
  | "downloading"
  | "paused"
  | "completed"
  | "error"
  | "cancelled"
  | "merging"
  /** Live stream being recorded (size so far instead of a percentage). */
  | "recording"
  /** Premiere / scheduled stream that has not started yet. */
  | "waiting"
  /** Network dropped: waiting for it to come back, then continuing. */
  | "retrying";

/** One line of Settings → Diagnostics. */
export interface DiagnosticCheck {
  id: "app" | "ytdlp" | "ffmpeg" | "deno" | "cookies" | "network" | "disk";
  status: "ok" | "warn" | "fail";
  detail: string;
  hint?: string | null;
}

/** Live choice for a stream or premiere (see start_download). */
export type LiveMode = "from_start" | "now" | "wait";

export interface VideoInfo {
  id: string;
  title: string;
  thumbnail?: string;
  duration?: number;
  uploader?: string;
  url: string;
  formats: VideoFormat[];
  /** yt-dlp live_status: is_live, is_upcoming, post_live, was_live, not_live */
  liveStatus?: string | null;
  /** Scheduled start of an upcoming stream / premiere (Unix seconds). */
  releaseTimestamp?: number | null;
}

export interface VideoFormat {
  formatId: string;
  ext: string;
  resolution: string;
  filesize?: number;
  vcodec: string;
  acodec: string;
  fps?: number;
  tbr?: number;
  formatNote: string;
  width?: number;
  height?: number;
}

// --- Playlist types ---
export interface PlaylistEntry {
  id: string;
  title: string;
  url: string;
  index: number;
  thumbnail?: string;
}

export interface PlaylistInfo {
  id: string;
  title: string;
  entries: PlaylistEntry[];
  entryCount: number;
}

export interface PlaylistDownloadOptions {
  url: string;
  startIndex?: number;
  endIndex?: number;
  format?: string;
  /** Already-fetched entries; lets the backend skip re-reading the playlist. */
  entries?: PlaylistEntry[];
  /** Folder name for this playlist's files. */
  playlistTitle?: string;
  [key: string]: unknown; // Add index signature for Tauri invoke compatibility
}

// --- RSS types ---
export interface RssFeed {
  id: string;
  url: string;
  title: string;
  channelName?: string;
  channelAvatar?: string;
  lastChecked?: string;
  autoDownload: boolean;
  /** Record this channel's live streams when they start. */
  watchLive?: boolean;
  /** Stored as a JSON string by the backend; may also arrive as an array. */
  keywords: string[] | string;
  ignoreKeywords: string[];
  items: RssItem[];
}

export interface RssItem {
  id: string;
  title: string;
  url: string;
  thumbnail?: string;
  publishedAt: string;
  status: "not_queued" | "queued" | "downloaded";
  videoType?: "video" | "short" | "unknown";
}

// --- Settings types ---
export interface StreamQuality {
  height: number;
  url: string;
  formatId: string;
  fps: number;
  ext: string;
}

export interface StreamInfo {
  videoUrl: string;
  audioUrl: string;
  combinedUrl: string;
  title: string;
  thumbnail: string;
  duration: number;
  uploader: string;
  qualities: StreamQuality[];
}

export interface AppSettings {
  downloadPath: string;
  maxConcurrentDownloads: number;
  speedLimit: number; // MB/s, 0 = unlimited
  autoStartDownloads: boolean;
  theme: "light" | "dark" | "system";
  language: string;
  notifications: boolean;
  closeToTray: boolean;
  autoLaunch: boolean;
  defaultQuality: string;
  qualityPreset: "best" | "4k" | "1080p" | "720p" | "audio"; // Quick quality presets
  defaultFormat: string;
  embedThumbnail: boolean;
  embedMetadata: boolean;
  browserForCookies: string;
  /** Netscape cookies.txt used instead of a browser ("" = none). */
  cookiesFile: string;
  configPath: string;
  ytdlpFlags: string;
  // RSS settings
  rssCheckInterval: number;
  rssNotifications: boolean;
  rssAutoDownload: boolean;
  // Output & post-processing
  fileLayout: "flat" | "channel";
  playlistFolders: boolean;
  /** Playlists and RSS skip videos in the download archive. */
  skipDownloaded: boolean;
  /** Queue downloads interrupted by quitting the app again on launch. */
  resumeOnStart: boolean;
  /** Inside the video, or `.srt` files next to it. */
  subtitles: "off" | "embed" | "files";
  subtitleLangs: string;
  /** Also take the site's automatic captions. */
  subtitleAuto: boolean;
  sponsorblock: "off" | "mark" | "remove";
  /** Comma list of SponsorBlock categories ("" = the defaults). */
  sponsorblockCategories: string;
  // Formats
  container: "mp4" | "mkv" | "webm";
  videoCodec: "best" | "compatible" | "hdr";
  audioFormat: "best" | "mp3" | "m4a" | "opus" | "flac" | "wav";
  audioBitrate: number;
  embedChapters: boolean;
  // Network & speed
  /** http(s)/socks proxy URL ("" = none). */
  proxy: string;
  /** Connect like Chrome (curl_cffi), for sites behind Cloudflare. */
  impersonate: boolean;
  /** DASH/HLS fragments downloaded at once. */
  concurrentFragments: number;
  autoUpdateYtdlp: boolean;
  /** Desktop: accept links sent from a phone on the same network. */
  remoteEnabled: boolean;
}

// --- Transcript types ---
/** Raw transcript item as returned by the Rust backend */
export interface RawTranscriptItem {
  id?: string;
  title?: string;
  source?: string;
  status?: string;
  progress?: number;
  text?: string;
  language?: string;
  durationSecs?: number;
  createdAt?: string;
  error?: string;
  /** Timed segments exist, so SRT/VTT export is possible. */
  hasSegments?: boolean;
}

/** Normalised transcript item used throughout the UI */
export interface TranscriptItem {
  id: string;
  title: string;
  source: "url" | "file";
  status: "pending" | "processing" | "completed" | "error";
  progress: number;
  text?: string;
  language?: string;
  duration?: string;
  createdAt: string;
  error?: string;
  hasSegments: boolean;
  /** Original URL or local file path. */
  sourcePath: string;
}

export type TranscriptExportFormat = "srt" | "vtt" | "txt";

/** "Send from phone" receiver: page address and its QR code. */
export interface RemoteInfo {
  url: string | null;
  qrSvg: string | null;
  port: number;
}

// --- Tauri commands ---
export const commands = {
  // Download commands
  startDownload: (
    url: string,
    formatId?: string,
    formatLabel?: string,
    meta?: {
      title?: string;
      thumbnail?: string;
      section?: string;
      live?: LiveMode;
      liveChat?: boolean;
      splitMinutes?: number;
    },
  ) =>
    invoke<string>("start_download", {
      url,
      formatId,
      formatLabel,
      title: meta?.title,
      thumbnail: meta?.thumbnail,
      section: meta?.section,
      live: meta?.live,
      liveChat: meta?.liveChat,
      splitMinutes: meta?.splitMinutes || undefined,
    }),
  setFeedWatchLive: (id: string, on: boolean) =>
    invoke<void>("set_feed_watch_live", { id, on }),
  runDiagnostics: () =>
    invoke<{ checks: DiagnosticCheck[]; report: string }>("run_diagnostics"),
  saveDiagnosticsReport: (path: string, report: string) =>
    invoke<void>("save_diagnostics_report", { path, report }),
  pauseDownload: (id: string) => invoke<void>("pause_download", { id }),
  resumeDownload: (id: string) => invoke<void>("resume_download", { id }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  /** Retry a failed download, optionally switching to another format. */
  retryDownload: (id: string, formatId?: string) =>
    invoke<void>("retry_download", { id, formatId }),
  /** Resolves to `true` when a file was removed from disk. */
  deleteDownload: (id: string, deleteFile: boolean) =>
    invoke<boolean>("delete_download", { id, deleteFile }),
  getDownloads: () => invoke<DownloadItem[]>("get_downloads"),
  getVideoInfo: (url: string) => invoke<VideoInfo>("get_video_info", { url }),
  getPlaylistInfo: (url: string) =>
    invoke<PlaylistInfo>("get_playlist_info", { url }),
  startPlaylistDownload: (options: PlaylistDownloadOptions) =>
    invoke<string[]>("start_playlist_download", options),

  // Batch download operations
  pauseAllDownloads: () => invoke<number>("pause_all_downloads"),
  resumeAllDownloads: () => invoke<number>("resume_all_downloads"),
  cancelAllDownloads: () => invoke<number>("cancel_all_downloads"),
  exportDownloads: (format: "json" | "csv") =>
    invoke<string>("export_downloads", { format }),

  // Settings commands
  getSettings: () => invoke<Record<string, string>>("get_settings"),
  saveSetting: (key: string, value: string) =>
    invoke<void>("save_setting", { key, value }),
  selectDirectory: () => invoke<string | null>("select_directory"),

  // RSS commands
  getFeeds: () => invoke<RssFeed[]>("get_feeds"),
  addFeed: (url: string) => invoke<string>("add_feed", { url }),
  removeFeed: (id: string) => invoke<void>("remove_feed", { id }),
  checkFeed: (id: string) => invoke<RssItem[]>("check_feed", { id }),
  checkAllRssFeeds: () => invoke<number>("check_all_rss_feeds"),
  markFeedItemWatched: (itemId: string, watched: boolean) =>
    invoke<void>("mark_feed_item_watched", { itemId, watched }),
  updateFeedSettings: (
    feedId: string,
    keywords: string,
    autoDownload: boolean,
  ) => invoke<void>("update_feed_settings", { feedId, keywords, autoDownload }),

  // RSS Scheduler commands
  setRssCheckInterval: (minutes: number) =>
    invoke<void>("set_rss_check_interval", { minutes }),
  getRssCheckInterval: () => invoke<number>("get_rss_check_interval"),

  // Stream proxy (custom player)
  getStreamUrl: (url: string) => invoke<StreamInfo>("get_stream_url", { url }),

  // Transcription commands
  startTranscription: (source: string, modelSize?: string) =>
    invoke<string>("start_transcription", { source, modelSize }),
  getTranscripts: () => invoke<RawTranscriptItem[]>("get_transcripts"),
  exportTranscript: (id: string, format: TranscriptExportFormat, path: string) =>
    invoke<void>("export_transcript", { id, format, path }),
  /** Writes video.srt next to a transcribed local file; returns its path. */
  saveSubtitlesNextToSource: (id: string) =>
    invoke<string>("save_subtitles_next_to_source", { id }),
  deleteTranscript: (id: string) => invoke<void>("delete_transcript", { id }),
  checkOpenaiTranscriptionApi: (apiKey: string, model: string) =>
    invoke<{ ok: boolean; model: string }>("check_openai_transcription_api", {
      apiKey,
      model,
    }),
  installLocalTranscription: (modelId: string) =>
    invoke<{
      ok: boolean;
      modelId: string;
      whisperCppPath: string;
      whisperModelPath: string;
    }>("install_local_transcription", { modelId }),

  // Sign-in (cookies)
  /** Browsers with a profile on this computer, best choice first. */
  detectBrowsers: () => invoke<string[]>("detect_browsers"),
  /** Translate a transcript (OpenAI); returns the new copy, progress via events. */
  translateTranscript: (id: string, language: string, code: string) =>
    invoke<{ id: string; title: string; source: string; offline?: OfflineJob }>(
      "translate_transcript",
      { id, language, code },
    ),
  offlineTranslationProgress: (id: string, progress: number) =>
    invoke<void>("offline_translation_progress", { id, progress }),
  finishOfflineTranslation: (
    id: string,
    sourceId: string,
    code: string,
    result: { lines?: string[]; error?: string },
  ) =>
    invoke<void>("finish_offline_translation", {
      id,
      sourceId,
      code,
      lines: result.lines ?? null,
      error: result.error ?? null,
    }),
  /** Languages with offline (Bergamot) models. */
  offlineTranslationLanguages: () => invoke<string[]>("offline_translation_languages"),
  offlineModelsSize: () => invoke<number>("offline_models_size"),
  clearOfflineModels: () => invoke<void>("clear_offline_models"),
  /** Videos the download archive remembers. */
  archiveCount: () => invoke<number>("archive_count"),
  archiveClear: () => invoke<void>("archive_clear"),
  /** Cookie count in a cookies.txt; rejects with not_netscape / empty / not_found. */
  validateCookiesFile: (path: string) =>
    invoke<number>("validate_cookies_file", { path }),

  // Send from phone (desktop)
  remoteStart: (strings: Record<string, string>) =>
    invoke<RemoteInfo>("remote_start", { strings }),
  remoteStop: () => invoke<void>("remote_stop"),
  /** QR + address that downloads a finished file on the phone. */
  remoteFileLink: (id: string, strings: Record<string, string>) =>
    invoke<{ url?: string | null; qrSvg?: string | null; started: boolean }>(
      "remote_file_link",
      { id, strings },
    ),
  /** New secret link; phones that scanned the old code stop working. */
  remoteReset: () => invoke<RemoteInfo>("remote_reset"),

  // App commands
  getPlatform: () => invoke<string>("get_platform"),
  /** Cover image bytes of a site the page may not load images from. */
  getThumbnail: (url: string) => invoke<ArrayBuffer>("get_thumbnail", { url }),
  /** Android only: a newer version for this device, or null. */
  checkAndroidUpdate: () =>
    invoke<{ version: string; size: number } | null>("check_android_update"),
  /** Android only: downloads the APK if needed and opens the installer. */
  installAndroidUpdate: () =>
    invoke<"installing" | "permission">("install_android_update"),
  /** Android: link shared to YTDL from another app (consumed once). */
  takeSharedUrl: () => invoke<string | null>("take_shared_url"),
  getAppVersion: () => invoke<string>("get_app_version"),
  getBinaryInfo: () => invoke<Record<string, unknown>>("get_binary_info"),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
  /** `true` = file opened, `false` = file missing, its folder was opened. */
  openPath: (path: string) => invoke<boolean>("open_path", { path }),
  /** Opens the file manager with the file selected. */
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  /** Adds transcript subtitles to a video as a track; returns the new file. */
  /** Adds subtitles as a track, or draws them into the picture (`burn`). */
  embedTranscript: (id: string, video: string, burn = false) =>
    invoke<string>("embed_transcript", { id, video, burn }),
  checkYtdlp: () => invoke<boolean>("check_ytdlp"),
  checkFfmpeg: () => invoke<boolean>("check_ffmpeg"),
  installYtdlp: () => invoke<void>("install_ytdlp"),
  installFfmpeg: () => invoke<void>("install_ffmpeg"),
  /** Deno version string, or null when no JS runtime is available. */
  checkDeno: () => invoke<string | null>("check_deno"),
  /** Installs Deno (verified SHA-256) into the tools folder; returns its version. */
  installDeno: () => invoke<string>("install_deno"),
  getYtdlpVersion: () => invoke<string>("get_ytdlp_version"),
  getYtdlpLatestVersion: () => invoke<string>("get_ytdlp_latest_version"),
  updateYtdlp: () => invoke<void>("update_ytdlp"),
  getFfmpegVersion: () => invoke<string>("get_ffmpeg_version"),
  checkFfmpegUpdate: () => invoke<boolean>("check_ffmpeg_update"),
  updateFfmpeg: () => invoke<void>("update_ffmpeg"),

  // Priority commands
  setDownloadPriority: (downloadId: string, priority: number) =>
    invoke<void>("set_download_priority", { downloadId, priority }),

  // Android / Termux commands
  getAndroidInfo: () =>
    invoke<{
      platform: string;
      termuxInstalled: boolean;
      termuxHasPermission: boolean;
      hasStoragePermission: boolean;
      nativeLibDir: string;
      bundledYtdlpWorks: boolean;
      bundledFfmpegWorks: boolean;
    }>("get_android_info"),
  openTermux: () => invoke<void>("open_termux"),
  openTermuxInstallPage: () => invoke<void>("open_termux_install_page"),
  launchTermuxSetup: () => invoke<boolean>("launch_termux_setup"),
  termuxDownload: (url: string, formatId?: string) =>
    invoke<string>("termux_download", { url, formatId }),
  requestStoragePermission: () => invoke<boolean>("request_storage_permission"),
  probeYtdlp: () =>
    invoke<{
      strategy: string;
      path: string;
      version?: string;
      works: boolean;
      error?: string;
    }>("probe_ytdlp"),
};

// --- Events ---
export interface DownloadProgressEvent {
  id: string;
  progress: number;
  speed?: string;
  eta?: string;
  status?: string;
}

export interface DownloadCompleteEvent {
  id: string;
  outputPath: string;
  fileSize?: number;
}

export interface DownloadUpdatedEvent {
  id: string;
  title?: string;
  thumbnail?: string;
}

export interface DownloadErrorEvent {
  id: string;
  error: string;
  code?: string;
}

export interface RssUpdatedEvent {
  newItems?: number;
  count?: number;
}

export interface RssSyncProgressEvent {
  feedId: string;
  phase: "fetching" | "importing" | "completed" | "error";
  processed: number;
  total: number;
  progress: number;
  message?: string;
}

export const events = {
  onDownloadProgress: (
    callback: (event: DownloadProgressEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<DownloadProgressEvent>("download-progress", (e) =>
      callback(e.payload),
    ),
  onDownloadComplete: (
    callback: (event: DownloadCompleteEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<DownloadCompleteEvent>("download-complete", (e) =>
      callback(e.payload),
    ),
  onDownloadError: (
    callback: (event: DownloadErrorEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<DownloadErrorEvent>("download-error", (e) => callback(e.payload)),
  onDownloadStatusChange: (
    callback: (event: { id: string; status: DownloadStatus }) => void,
  ): Promise<UnlistenFn> =>
    listen("download-status", (e) =>
      callback(e.payload as { id: string; status: DownloadStatus }),
    ),
  onDownloadUpdated: (
    callback: (event: DownloadUpdatedEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<DownloadUpdatedEvent>("download-updated", (e) =>
      callback(e.payload),
    ),
  onEmbedProgress: (
    callback: (event: { id: string; progress: number }) => void,
  ): Promise<UnlistenFn> =>
    listen<{ id: string; progress: number }>("embed-progress", (e) => callback(e.payload)),
  onDownloadRemoved: (
    callback: (event: { id: string }) => void,
  ): Promise<UnlistenFn> =>
    listen<{ id: string }>("download-removed", (e) => callback(e.payload)),
  onRssUpdated: (
    callback: (event: RssUpdatedEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<RssUpdatedEvent>("rss-updated", (e) => callback(e.payload)),
  onRssSyncProgress: (
    callback: (event: RssSyncProgressEvent) => void,
  ): Promise<UnlistenFn> =>
    listen<RssSyncProgressEvent>("rss-sync-progress", (e) =>
      callback(e.payload),
    ),
};
