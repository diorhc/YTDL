import { atom } from "jotai";
import type {
  DownloadItem,
  AppSettings,
  RssFeed,
  VideoInfo,
  TranscriptItem,
} from "@/lib/tauri";

// ─── Download State ─────────────────────────────────────
export const downloadsAtom = atom<DownloadItem[]>([]);
export const downloadLoadingAtom = atom(false);

// ─── Current video info (for quality selection dialog) ──
export const videoInfoAtom = atom<VideoInfo | null>(null);
export const showQualityDialogAtom = atom(false);
export const pendingUrlAtom = atom("");
/** Link received via Android "Share → YTDL", consumed by the Download page. */
export const sharedUrlAtom = atom<string | null>(null);

// ─── RSS State ──────────────────────────────────────────
export const feedsAtom = atom<RssFeed[]>([]);
export const feedsLoadingAtom = atom(false);

// ─── Settings State ─────────────────────────────────────
export const settingsAtom = atom<AppSettings>({
  downloadPath: "",
  maxConcurrentDownloads: 3,
  speedLimit: 0, // 0 = unlimited
  autoStartDownloads: true,
  theme: "system",
  language: "system",
  notifications: true,
  closeToTray: false,
  autoLaunch: false,
  defaultQuality: "best",
  qualityPreset: "best",
  defaultFormat: "mp4",
  embedThumbnail: true,
  embedMetadata: true,
  browserForCookies: "none",
  cookiesFile: "",
  configPath: "",
  ytdlpFlags: "",
  rssCheckInterval: 60,
  rssNotifications: true,
  rssAutoDownload: false,
  fileLayout: "flat",
  playlistFolders: true,
  skipDownloaded: true,
  resumeOnStart: true,
  subtitles: "off",
  subtitleLangs: "",
  subtitleAuto: true,
  sponsorblock: "off",
  sponsorblockCategories: "",
  container: "mp4",
  videoCodec: "best",
  audioFormat: "best",
  audioBitrate: 192,
  embedChapters: true,
  proxy: "",
  impersonate: false,
  concurrentFragments: 8,
  autoUpdateYtdlp: true,
  remoteEnabled: false,
});
export const settingsLoadedAtom = atom(false);

// ─── Transcription state ────────────────────────────────
export const transcriptsAtom = atom<TranscriptItem[]>([]);

// ─── Platform ───────────────────────────────────────────
export const platformAtom = atom("");
export const appVersionAtom = atom("");
