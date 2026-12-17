import { useAtom } from "jotai";
import { useCallback, useEffect, useRef } from "react";
import { commands } from "@/lib/tauri";
import { settingsAtom, settingsLoadedAtom } from "@/store/atoms";
import { useTheme } from "next-themes";
import { toast } from "sonner";
import i18n, { applyLanguage } from "@/i18n";

export function useSettings() {
  const [settings, setSettings] = useAtom(settingsAtom);
  const [loaded, setLoaded] = useAtom(settingsLoadedAtom);
  const { setTheme } = useTheme();
  const initialized = useRef(false);

  const downloadPathRef = useRef(settings.downloadPath);

  const loadSettings = useCallback(async () => {
    try {
      const raw = await commands.getSettings();
      const s = {
        downloadPath:
          raw.download_path || raw.downloadPath || downloadPathRef.current,
        maxConcurrentDownloads: parseInt(
          raw.max_concurrent_downloads || "3",
          10,
        ),
        speedLimit: parseInt(raw.speed_limit || "0", 10),
        autoStartDownloads: raw.auto_start_download !== "false",
        theme: (raw.theme || "system") as "light" | "dark" | "system",
        language: raw.language || "system",
        notifications: raw.notifications !== "false",
        closeToTray: raw.close_to_tray === "true",
        autoLaunch: raw.auto_launch === "true",
        defaultQuality: raw.default_quality || "best",
        qualityPreset: (raw.quality_preset || "best") as
          "best" | "4k" | "1080p" | "720p" | "audio",
        defaultFormat: raw.default_format || "mp4",
        embedThumbnail: raw.embed_thumbnail !== "false",
        embedMetadata: raw.embed_metadata !== "false",
        browserForCookies: raw.browser_cookies || "none",
        cookiesFile: raw.cookies_file || "",
        configPath: raw.config_file || "",
        ytdlpFlags: raw.ytdlp_flags || "",
        rssCheckInterval: parseInt(raw.rss_check_interval || "60", 10),
        rssNotifications: raw.rss_notifications !== "false",
        rssAutoDownload: raw.rss_auto_download === "true",
        fileLayout: (raw.file_layout === "channel" ? "channel" : "flat") as
          "flat" | "channel",
        playlistFolders: raw.playlist_folders !== "false",
        skipDownloaded: raw.skip_downloaded !== "false",
        resumeOnStart: raw.resume_on_start !== "false",
        subtitles: (["embed", "files"].includes(raw.subtitles)
          ? raw.subtitles
          : "off") as "off" | "embed" | "files",
        subtitleLangs: raw.subtitle_langs || "",
        subtitleAuto: raw.subtitle_auto !== "false",
        sponsorblockCategories: raw.sponsorblock_categories || "",
        container: (["mkv", "webm"].includes(raw.container)
          ? raw.container
          : "mp4") as "mp4" | "mkv" | "webm",
        videoCodec: (["compatible", "hdr"].includes(raw.video_codec)
          ? raw.video_codec
          : "best") as "best" | "compatible" | "hdr",
        audioFormat: (["mp3", "m4a", "opus", "flac", "wav"].includes(
          raw.audio_format,
        )
          ? raw.audio_format
          : "best") as "best" | "mp3" | "m4a" | "opus" | "flac" | "wav",
        audioBitrate: parseInt(raw.audio_bitrate || "192", 10) || 192,
        embedChapters: raw.embed_chapters !== "false",
        proxy: raw.proxy || "",
        impersonate: raw.impersonate === "true",
        concurrentFragments:
          parseInt(raw.concurrent_fragments || "8", 10) || 8,
        autoUpdateYtdlp: raw.auto_update_ytdlp !== "false",
        remoteEnabled: raw.remote_enabled === "true",
        sponsorblock: (["mark", "remove"].includes(raw.sponsorblock)
          ? raw.sponsorblock
          : "off") as "off" | "mark" | "remove",
      };
      setSettings(s);
      downloadPathRef.current = s.downloadPath;
      setTheme(s.theme);
      void applyLanguage(s.language);
      setLoaded(true);
    } catch (err) {
      console.error("Failed to load settings:", err);
    }
  }, [setSettings, setLoaded, setTheme]);

  useEffect(() => {
    if (initialized.current) return;
    initialized.current = true;
    loadSettings();
  }, [loadSettings]);

  const saveSetting = useCallback(
    async (key: string, value: string) => {
      try {
        await commands.saveSetting(key, value);
        // Update local state
        const keyMap: Record<string, string> = {
          theme: "theme",
          language: "language",
          download_path: "downloadPath",
          max_concurrent_downloads: "maxConcurrentDownloads",
          speed_limit: "speedLimit",
          auto_start_download: "autoStartDownloads",
          notifications: "notifications",
          close_to_tray: "closeToTray",
          auto_launch: "autoLaunch",
          default_quality: "defaultQuality",
          quality_preset: "qualityPreset",
          default_format: "defaultFormat",
          embed_thumbnail: "embedThumbnail",
          embed_metadata: "embedMetadata",
          browser_cookies: "browserForCookies",
          cookies_file: "cookiesFile",
          config_file: "configPath",
          ytdlp_flags: "ytdlpFlags",
          rss_check_interval: "rssCheckInterval",
          rss_notifications: "rssNotifications",
          rss_auto_download: "rssAutoDownload",
          file_layout: "fileLayout",
          playlist_folders: "playlistFolders",
          skip_downloaded: "skipDownloaded",
          resume_on_start: "resumeOnStart",
          subtitles: "subtitles",
          subtitle_langs: "subtitleLangs",
          subtitle_auto: "subtitleAuto",
          sponsorblock: "sponsorblock",
          sponsorblock_categories: "sponsorblockCategories",
          container: "container",
          video_codec: "videoCodec",
          audio_format: "audioFormat",
          audio_bitrate: "audioBitrate",
          embed_chapters: "embedChapters",
          proxy: "proxy",
          impersonate: "impersonate",
          concurrent_fragments: "concurrentFragments",
          auto_update_ytdlp: "autoUpdateYtdlp",
          remote_enabled: "remoteEnabled",
        };
        const attrKey = keyMap[key];
        if (attrKey) {
          // Convert raw string to the correct type expected by AppSettings
          const numericKeys = new Set([
            "maxConcurrentDownloads",
            "speedLimit",
            "rssCheckInterval",
            "audioBitrate",
            "concurrentFragments",
          ]);
          const booleanTrueKeys = new Set([
            "autoStartDownloads",
            "notifications",
            "rssNotifications",
            "embedThumbnail",
            "embedMetadata",
            "playlistFolders",
            "skipDownloaded",
            "resumeOnStart",
            "autoUpdateYtdlp",
            "subtitleAuto",
            "embedChapters",
          ]);
          const booleanFalseKeys = new Set([
            "closeToTray",
            "autoLaunch",
            "rssAutoDownload",
            "remoteEnabled",
            "impersonate",
          ]);

          let typed: string | number | boolean = value;
          if (numericKeys.has(attrKey)) {
            typed = parseInt(value, 10) || 0;
          } else if (booleanTrueKeys.has(attrKey)) {
            typed = value !== "false";
          } else if (booleanFalseKeys.has(attrKey)) {
            typed = value === "true";
          }

          setSettings((prev: typeof settings) => ({
            ...prev,
            [attrKey]: typed,
          }));
        }
      } catch (err) {
        toast.error(i18n.t("messages.saveSettingFailed", { error: String(err) }));
      }
    },
    [setSettings],
  );

  const selectDirectory = useCallback(async () => {
    try {
      const path = await commands.selectDirectory();
      if (path) {
        await saveSetting("download_path", path);
        return path;
      }
    } catch (err) {
      toast.error(i18n.t("messages.selectDirFailed", { error: String(err) }));
    }
    return null;
  }, [saveSetting]);

  return { settings, loaded, loadSettings, saveSetting, selectDirectory };
}
