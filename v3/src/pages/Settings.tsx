import { useTranslation } from "react-i18next";
import { PageHeader } from "@/components/layout/PageHeader";
import { useAtomValue } from "jotai";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { DiagnosticsCard } from "@/components/DiagnosticsCard";
import { useLocation } from "react-router-dom";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  FolderOpen,
  Moon,
  Sun,
  Monitor,
  Bug,
  Lightbulb,
  Languages,
  ChevronDown,
} from "lucide-react";
import { applyLanguage } from "@/i18n";
import {
  LANGUAGES,
  SYSTEM_LANGUAGE,
  resolveSystemLanguage,
} from "@/lib/languages";
import { useSettings } from "@/hooks/useSettings";
import { useTheme } from "next-themes";
import { commands } from "@/lib/tauri";
import { toast } from "sonner";
import { platformAtom } from "@/store/atoms";
import { BROWSER_NAMES, SignInPicker, saveSignIn } from "@/components/SignInPicker";
import { RemoteSendSetting } from "@/components/RemoteSend";
import { cn } from "@/lib/utils";
import { useEffect, useState } from "react";

export function SettingsPage() {
  const { t } = useTranslation();
  const { theme, setTheme } = useTheme();
  const { settings, saveSetting, selectDirectory } = useSettings();
  const platform = useAtomValue(platformAtom);
  // Other screens can deep-link to a tab: navigate("/settings", { state: { tab: "advanced" } })
  const location = useLocation();
  const requestedTab = (location.state as { tab?: string } | null)?.tab;
  const initialTab =
    requestedTab &&
    ["general", "downloads", "rss", "advanced"].includes(requestedTab)
      ? requestedTab
      : "general";

  const handleThemeChange = (th: string) => {
    setTheme(th);
    saveSetting("theme", th);
  };

  const handleLanguageChange = (lang: string) => {
    void applyLanguage(lang);
    saveSetting("language", lang);
  };
  const systemLanguageName =
    LANGUAGES.find((l) => l.code === resolveSystemLanguage())?.name ??
    "English";

  const openFeedback = async (type: "bug" | "feature") => {
    const url =
      type === "bug"
        ? "https://github.com/diorhc/YouTube-Downloader/issues/new?labels=bug&title=%5BBug%5D%20"
        : "https://github.com/diorhc/YouTube-Downloader/issues/new?labels=enhancement&title=%5BFeature%5D%20";

    try {
      await commands.openExternal(url);
    } catch (err) {
      toast.error(t("settings.feedbackFailed", { error: String(err) }));
    }
  };

  return (
    <div className="flex flex-col h-full bg-background/50">
      <PageHeader title={t("settings.title")} />

      <Tabs
        defaultValue={initialTab}
        className="flex-1 flex flex-col min-h-0 px-4 sm:px-6"
      >
        <TabsList className="mb-6 grid h-10 w-full shrink-0 grid-cols-4 items-center rounded-full bg-muted/50 p-1 sm:inline-flex sm:w-auto">
          <TabsTrigger
            value="general"
            className="min-w-0 rounded-full px-2 py-1.5 text-xs font-medium transition-all data-[state=active]:text-foreground sm:px-4 sm:text-sm"
          >
            {t("settings.general")}
          </TabsTrigger>
          <TabsTrigger
            value="downloads"
            className="min-w-0 rounded-full px-2 py-1.5 text-xs font-medium transition-all data-[state=active]:text-foreground sm:px-4 sm:text-sm"
          >
            {t("settings.downloads")}
          </TabsTrigger>
          <TabsTrigger
            value="rss"
            className="min-w-0 rounded-full px-2 py-1.5 text-xs font-medium transition-all data-[state=active]:text-foreground sm:px-4 sm:text-sm"
          >
            RSS
          </TabsTrigger>
          <TabsTrigger
            value="advanced"
            className="min-w-0 rounded-full px-2 py-1.5 text-xs font-medium transition-all data-[state=active]:text-foreground sm:px-4 sm:text-sm"
          >
            {t("settings.advanced")}
          </TabsTrigger>
        </TabsList>

        <ScrollArea className="flex-1 min-h-0 pb-6">
          {/* General Tab */}
          <TabsContent
            value="general"
            className="space-y-4 m-0 data-[state=active]:animate-in data-[state=active]:fade-in-50"
          >
            <div className="surface overflow-hidden">
              <div className="flex flex-col divide-y divide-border">
                {/* Theme */}
                <SettingItem
                  title={t("settings.theme")}
                  description={t("settings.themeDesc")}
                >
                  <div className="flex flex-wrap gap-2">
                    {(["light", "dark", "system"] as const).map((th) => (
                      <Button
                        key={th}
                        variant={theme === th ? "default" : "outline"}
                        size="sm"
                        className="rounded-full"
                        onClick={() => handleThemeChange(th)}
                      >
                        {th === "light" && <Sun className="w-4 h-4 me-1.5" />}
                        {th === "dark" && <Moon className="w-4 h-4 me-1.5" />}
                        {th === "system" && (
                          <Monitor className="w-4 h-4 me-1.5" />
                        )}
                        {t(`settings.${th}`)}
                      </Button>
                    ))}
                  </div>
                </SettingItem>

                {/* Language */}
                <SettingItem
                  title={t("settings.language")}
                  description={t("settings.languageDesc")}
                >
                  {/* Native select: a proper picker on Android, keyboard
                      type-ahead on desktop, scales to any number of languages. */}
                  <div className="relative w-full md:w-64">
                    <Languages className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
                    <select
                      value={settings.language || SYSTEM_LANGUAGE}
                      onChange={(e) => handleLanguageChange(e.target.value)}
                      aria-label={t("settings.language")}
                      className="h-10 w-full cursor-pointer appearance-none rounded-full border border-input bg-background/50 pe-9 ps-9 text-sm shadow-sm transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <option value={SYSTEM_LANGUAGE}>
                        {t("settings.systemLanguage", {
                          language: systemLanguageName,
                        })}
                      </option>
                      {LANGUAGES.map((lang) => (
                        <option
                          key={lang.code}
                          value={lang.code}
                          lang={lang.code}
                        >
                          {lang.name}
                        </option>
                      ))}
                    </select>
                    <ChevronDown className="pointer-events-none absolute end-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
                  </div>
                </SettingItem>

                {/* Notifications */}
                <SettingItem
                  title={t("settings.notifications")}
                  description={t("settings.notificationsDesc")}
                >
                  <Switch
                    checked={settings.notifications}
                    onCheckedChange={(checked) =>
                      saveSetting("notifications", String(checked))
                    }
                  />
                </SettingItem>

                {/* Close to tray — desktop only */}
                {platform !== "android" && (
                  <>
                    {/* Close to tray (tray icon keeps downloads running) */}
                    <SettingItem
                      title={t("settings.closeToTray")}
                      description={t("settings.closeToTrayDesc")}
                    >
                      <Switch
                        checked={settings.closeToTray}
                        onCheckedChange={(checked) =>
                          saveSetting("close_to_tray", String(checked))
                        }
                      />
                    </SettingItem>

                    {/* Auto launch */}
                    <SettingItem
                      title={t("settings.autoLaunch")}
                      description={t("settings.autoLaunchDesc")}
                    >
                      <Switch
                        checked={settings.autoLaunch}
                        onCheckedChange={(checked) =>
                          saveSetting("auto_launch", String(checked))
                        }
                      />
                    </SettingItem>
                  </>
                )}

                {/* Feedback */}
                <SettingItem
                  title={t("settings.feedback")}
                  description={t("settings.feedbackDesc")}
                >
                  <div className="flex flex-wrap gap-2">
                    <Button
                      variant="outline"
                      size="sm"
                      className="rounded-full h-9 bg-background/50 shadow-sm"
                      onClick={() => void openFeedback("bug")}
                    >
                      <Bug className="w-4 h-4 me-1.5" />
                      {t("settings.reportBug")}
                    </Button>
                    <Button
                      variant="outline"
                      size="sm"
                      className="rounded-full h-9 bg-background/50 shadow-sm"
                      onClick={() => void openFeedback("feature")}
                    >
                      <Lightbulb className="w-4 h-4 me-1.5" />
                      {t("settings.requestFeature")}
                    </Button>
                  </div>
                </SettingItem>
              </div>
            </div>

            {/* Send links from a phone on the same network (desktop only) */}
            {platform !== "android" && platform !== "ios" && platform !== "" && (
              <div className="surface overflow-hidden">
                <RemoteSendSetting
                  enabled={settings.remoteEnabled}
                  onToggle={(on) => saveSetting("remote_enabled", String(on))}
                />
              </div>
            )}
          </TabsContent>

          {/* Downloads Tab */}
          <TabsContent
            value="downloads"
            className="space-y-4 m-0 data-[state=active]:animate-in data-[state=active]:fade-in-50"
          >
            <div className="surface overflow-hidden">
              <div className="flex flex-col divide-y divide-border">
                {/* Download path */}
                <SettingItem
                  title={t("settings.downloadPath")}
                  description={t("settings.downloadPathDesc")}
                >
                  <div className="flex flex-col gap-2 w-full sm:max-w-md">
                    <div className="flex flex-col sm:flex-row gap-2 items-end sm:items-center">
                      <Input
                        value={settings.downloadPath}
                        readOnly={platform !== "android"}
                        className="flex-1 w-full bg-background/50 rounded-full"
                        onChange={(e) => {
                          if (platform === "android") {
                            saveSetting("download_path", e.target.value);
                          }
                        }}
                      />
                      {platform !== "android" && (
                        <Button
                          variant="outline"
                          onClick={selectDirectory}
                          className="shrink-0 w-full sm:w-auto bg-background/50 rounded-full"
                        >
                          <FolderOpen className="w-4 h-4 me-1.5" />
                          {t("settings.selectPath")}
                        </Button>
                      )}
                    </div>
                    {platform === "android" && (
                      <div className="flex gap-1.5 flex-wrap">
                        {[
                          "/sdcard/Download/YTDL",
                          "/sdcard/Movies/YTDL",
                          "/sdcard/Music/YTDL",
                        ].map((p) => (
                          <Button
                            key={p}
                            variant={
                              settings.downloadPath === p
                                ? "default"
                                : "outline"
                            }
                            size="sm"
                            className={`rounded-full h-7 text-xs shadow-sm ${settings.downloadPath !== p ? "bg-background/50" : ""}`}
                            onClick={() => saveSetting("download_path", p)}
                          >
                            {p.replace("/sdcard/", "")}
                          </Button>
                        ))}
                      </div>
                    )}
                  </div>
                </SettingItem>

                {/* Default quality */}
                <SettingItem
                  title={t("settings.defaultQuality")}
                  description={t("settings.defaultQualityDesc")}
                >
                  <div className="flex gap-2 flex-wrap">
                    {[
                      { value: "best", label: t("settings.presetBest") },
                      { value: "2160p", label: t("settings.preset4k") },
                      { value: "1440p", label: "1440p" },
                      { value: "1080p", label: t("settings.preset1080p") },
                      { value: "720p", label: t("settings.preset720p") },
                      { value: "480p", label: "480p" },
                      { value: "audio", label: t("settings.presetAudio") },
                    ].map((q) => (
                      <Button
                        key={q.value}
                        variant={
                          settings.defaultQuality === q.value
                            ? "default"
                            : "outline"
                        }
                        size="sm"
                        aria-pressed={settings.defaultQuality === q.value}
                        className={`rounded-full h-9 shadow-sm ${settings.defaultQuality !== q.value ? "bg-background/50" : ""}`}
                        onClick={() => saveSetting("default_quality", q.value)}
                      >
                        {q.label}
                      </Button>
                    ))}
                  </div>
                </SettingItem>

                {/* Container, codec, audio format */}
                <SettingItem
                  title={t("settings.container")}
                  description={t("settings.containerDesc")}
                >
                  <ChoiceGroup
                    value={settings.container}
                    onChange={(v) => saveSetting("container", v)}
                    options={[
                      { value: "mp4", label: "MP4" },
                      { value: "mkv", label: "MKV" },
                      { value: "webm", label: "WebM" },
                    ]}
                  />
                </SettingItem>

                <SettingItem
                  title={t("settings.videoCodec")}
                  description={t("settings.videoCodecDesc")}
                >
                  <ChoiceGroup
                    value={settings.videoCodec}
                    onChange={(v) => saveSetting("video_codec", v)}
                    options={[
                      { value: "best", label: t("settings.codecBest") },
                      {
                        value: "compatible",
                        label: t("settings.codecCompatible"),
                      },
                      { value: "hdr", label: "HDR" },
                    ]}
                  />
                </SettingItem>

                <SettingItem
                  title={t("settings.audioFormat")}
                  description={t("settings.audioFormatDesc")}
                >
                  <div className="flex flex-col items-end gap-2">
                    <ChoiceGroup
                      value={settings.audioFormat}
                      onChange={(v) => saveSetting("audio_format", v)}
                      options={[
                        { value: "best", label: t("settings.audioOriginal") },
                        { value: "mp3", label: "MP3" },
                        { value: "m4a", label: "M4A" },
                        { value: "opus", label: "Opus" },
                        { value: "flac", label: "FLAC" },
                        { value: "wav", label: "WAV" },
                      ]}
                    />
                    {["mp3", "m4a", "opus"].includes(settings.audioFormat) && (
                      <ChoiceGroup
                        value={String(settings.audioBitrate)}
                        onChange={(v) => saveSetting("audio_bitrate", v)}
                        options={["128", "192", "256", "320"].map((b) => ({
                          value: b,
                          label: `${b} kbps`,
                        }))}
                      />
                    )}
                  </div>
                </SettingItem>

                {/* Concurrent downloads & speed limit — desktop only (Termux manages its own) */}
                {platform !== "android" && (
                  <>
                    <SettingItem
                      title={t("settings.concurrentDownloads")}
                      description={t("settings.concurrentDownloadsDesc")}
                    >
                      <div className="flex gap-2 flex-wrap">
                        {[1, 2, 3, 5, 10].map((n) => (
                          <Button
                            key={n}
                            variant={
                              settings.maxConcurrentDownloads === n
                                ? "default"
                                : "outline"
                            }
                            size="sm"
                            className={`rounded-full h-9 shadow-sm ${settings.maxConcurrentDownloads !== n ? "bg-background/50" : ""}`}
                            onClick={() =>
                              saveSetting("max_concurrent_downloads", String(n))
                            }
                          >
                            {n}
                          </Button>
                        ))}
                      </div>
                    </SettingItem>

                    <SettingItem
                      title={t("settings.speedLimit")}
                      description={t("settings.speedLimitDesc")}
                    >
                      <div className="flex gap-2 flex-wrap">
                        {[
                          { value: 0, label: t("settings.unlimited") },
                          { value: 1, label: "1 MB/s" },
                          { value: 2, label: "2 MB/s" },
                          { value: 5, label: "5 MB/s" },
                          { value: 10, label: "10 MB/s" },
                        ].map((opt) => (
                          <Button
                            key={opt.value}
                            variant={
                              settings.speedLimit === opt.value
                                ? "default"
                                : "outline"
                            }
                            size="sm"
                            className={`rounded-full h-9 shadow-sm ${settings.speedLimit !== opt.value ? "bg-background/50" : ""}`}
                            onClick={() =>
                              saveSetting("speed_limit", String(opt.value))
                            }
                          >
                            {opt.label}
                          </Button>
                        ))}
                      </div>
                    </SettingItem>

                    <SettingItem
                      title={t("settings.fragments")}
                      description={t("settings.fragmentsDesc")}
                    >
                      <ChoiceGroup
                        value={String(settings.concurrentFragments)}
                        onChange={(v) => saveSetting("concurrent_fragments", v)}
                        options={["1", "4", "8", "16"].map((n) => ({
                          value: n,
                          label: n,
                        }))}
                      />
                    </SettingItem>

                    <SettingItem
                      title={t("settings.impersonate")}
                      description={t("settings.impersonateDesc")}
                    >
                      <Switch
                        checked={settings.impersonate}
                        onCheckedChange={(checked) =>
                          saveSetting("impersonate", String(checked))
                        }
                      />
                    </SettingItem>
                  </>
                )}

                <SettingItem
                  title={t("settings.proxy")}
                  description={t("settings.proxyDesc")}
                >
                  <Input
                    key={settings.proxy}
                    defaultValue={settings.proxy}
                    placeholder="socks5://127.0.0.1:1080"
                    aria-label={t("settings.proxy")}
                    onBlur={(e) => {
                      const v = e.target.value.trim();
                      if (v && !isProxyUrl(v)) {
                        toast.error(t("settings.proxyInvalid"));
                        return;
                      }
                      if (v !== settings.proxy) saveSetting("proxy", v);
                    }}
                    className="h-9 w-full md:w-64 rounded-full bg-background/50 text-xs"
                  />
                </SettingItem>

                {/* Auto start */}
                <SettingItem
                  title={t("settings.autoStart")}
                  description={t("settings.autoStartDesc")}
                >
                  <Switch
                    checked={settings.autoStartDownloads}
                    onCheckedChange={(checked) =>
                      saveSetting("auto_start_download", String(checked))
                    }
                  />
                </SettingItem>

                {/* Embed thumbnail */}
                <SettingItem
                  title={t("settings.embedThumbnail")}
                  description={t("settings.embedThumbnailDesc")}
                >
                  <Switch
                    checked={settings.embedThumbnail}
                    onCheckedChange={(checked) =>
                      saveSetting("embed_thumbnail", String(checked))
                    }
                  />
                </SettingItem>

                {/* Embed metadata */}
                <SettingItem
                  title={t("settings.embedMetadata")}
                  description={t("settings.embedMetadataDesc")}
                >
                  <Switch
                    checked={settings.embedMetadata}
                    onCheckedChange={(checked) =>
                      saveSetting("embed_metadata", String(checked))
                    }
                  />
                </SettingItem>

                {/* Chapters */}
                <SettingItem
                  title={t("settings.embedChapters")}
                  description={t("settings.embedChaptersDesc")}
                >
                  <Switch
                    checked={settings.embedChapters}
                    onCheckedChange={(checked) =>
                      saveSetting("embed_chapters", String(checked))
                    }
                  />
                </SettingItem>

                {/* Folder layout */}
                <SettingItem
                  title={t("settings.fileLayout")}
                  description={t("settings.fileLayoutDesc")}
                >
                  <ChoiceGroup
                    value={settings.fileLayout}
                    onChange={(v) => saveSetting("file_layout", v)}
                    options={[
                      { value: "flat", label: t("settings.layoutFlat") },
                      { value: "channel", label: t("settings.layoutChannel") },
                    ]}
                  />
                </SettingItem>

                <SettingItem
                  title={t("settings.playlistFolders")}
                  description={t("settings.playlistFoldersDesc")}
                >
                  <Switch
                    checked={settings.playlistFolders}
                    onCheckedChange={(checked) =>
                      saveSetting("playlist_folders", String(checked))
                    }
                  />
                </SettingItem>

                <SettingItem
                  title={t("settings.skipDownloaded")}
                  description={t("settings.skipDownloadedDesc")}
                >
                  <div className="flex flex-col items-end gap-2">
                    <Switch
                      checked={settings.skipDownloaded}
                      onCheckedChange={(checked) =>
                        saveSetting("skip_downloaded", String(checked))
                      }
                    />
                    <ArchiveClearButton />
                  </div>
                </SettingItem>

                <SettingItem
                  title={t("settings.resumeOnStart")}
                  description={t("settings.resumeOnStartDesc")}
                >
                  <Switch
                    checked={settings.resumeOnStart}
                    onCheckedChange={(checked) =>
                      saveSetting("resume_on_start", String(checked))
                    }
                  />
                </SettingItem>

                {/* Subtitles */}
                <SettingItem
                  title={t("settings.subtitles")}
                  description={t("settings.subtitlesDesc")}
                >
                  <div className="flex flex-col items-end gap-2">
                    <ChoiceGroup
                      value={settings.subtitles}
                      onChange={(v) => saveSetting("subtitles", v)}
                      options={[
                        { value: "off", label: t("settings.off") },
                        { value: "embed", label: t("settings.subtitlesEmbed") },
                        { value: "files", label: t("settings.subtitlesFiles") },
                      ]}
                    />
                    {settings.subtitles !== "off" && (
                      <label className="flex items-center gap-2 text-xs text-muted-foreground">
                        {t("settings.subtitleAuto")}
                        <Switch
                          checked={settings.subtitleAuto}
                          onCheckedChange={(checked) =>
                            saveSetting("subtitle_auto", String(checked))
                          }
                        />
                      </label>
                    )}
                    {settings.subtitles !== "off" && (
                      <Input
                        defaultValue={settings.subtitleLangs}
                        placeholder="en.*,ru.*"
                        aria-label={t("settings.subtitleLangs")}
                        onBlur={(e) =>
                          saveSetting("subtitle_langs", e.target.value.trim())
                        }
                        className="h-8 w-44 rounded-full bg-background/50 text-xs"
                      />
                    )}
                  </div>
                </SettingItem>

                {/* SponsorBlock */}
                <SettingItem
                  title={t("settings.sponsorblock")}
                  description={t("settings.sponsorblockDesc")}
                >
                  <div className="flex flex-col items-end gap-2">
                    <ChoiceGroup
                      value={settings.sponsorblock}
                      onChange={(v) => saveSetting("sponsorblock", v)}
                      options={[
                        { value: "off", label: t("settings.off") },
                        { value: "mark", label: t("settings.sponsorMark") },
                        { value: "remove", label: t("settings.sponsorRemove") },
                      ]}
                    />
                    {settings.sponsorblock !== "off" && (
                      <SponsorCategories
                        mode={settings.sponsorblock}
                        value={settings.sponsorblockCategories}
                        onChange={(v) => saveSetting("sponsorblock_categories", v)}
                      />
                    )}
                  </div>
                </SettingItem>
              </div>
            </div>
          </TabsContent>

          {/* RSS Tab */}
          <TabsContent
            value="rss"
            className="space-y-4 m-0 data-[state=active]:animate-in data-[state=active]:fade-in-50"
          >
            <div className="surface overflow-hidden">
              <div className="flex flex-col divide-y divide-border">
                {/* RSS Check Interval */}
                <SettingItem
                  title={t("settings.rssCheckInterval")}
                  description={t("settings.rssCheckIntervalDesc")}
                >
                  <div className="flex gap-2 flex-wrap">
                    {[
                      { value: 0, label: t("settings.off") },
                      { value: 15, label: "15 min" },
                      { value: 30, label: "30 min" },
                      { value: 60, label: "1 hour" },
                      { value: 120, label: "2 hours" },
                      { value: 360, label: "6 hours" },
                    ].map((opt) => (
                      <Button
                        key={opt.value}
                        variant={
                          settings.rssCheckInterval === opt.value
                            ? "default"
                            : "outline"
                        }
                        size="sm"
                        className={`rounded-full h-9 shadow-sm ${settings.rssCheckInterval !== opt.value ? "bg-background/50" : ""}`}
                        onClick={() =>
                          saveSetting("rss_check_interval", String(opt.value))
                        }
                      >
                        {opt.label}
                      </Button>
                    ))}
                  </div>
                </SettingItem>

                {/* RSS Notifications */}
                <SettingItem
                  title={t("settings.rssNewVideoNotifications")}
                  description={t("settings.rssNewVideoNotificationsDesc")}
                >
                  <Switch
                    checked={settings.rssNotifications ?? true}
                    onCheckedChange={(checked) =>
                      saveSetting("rss_notifications", String(checked))
                    }
                  />
                </SettingItem>

                {/* Auto-download */}
                <SettingItem
                  title={t("settings.rssAutoDownload")}
                  description={t("settings.rssAutoDownloadDesc")}
                >
                  <Switch
                    checked={settings.rssAutoDownload ?? false}
                    onCheckedChange={(checked) =>
                      saveSetting("rss_auto_download", String(checked))
                    }
                  />
                </SettingItem>
              </div>
            </div>
          </TabsContent>

          {/* Advanced Tab */}
          <TabsContent
            value="advanced"
            className="space-y-4 m-0 data-[state=active]:animate-in data-[state=active]:fade-in-50"
          >
            <div className="surface overflow-hidden">
              <div className="flex flex-col divide-y divide-border">
                {/* Background yt-dlp updates */}
                <SettingItem
                  title={t("settings.autoUpdateYtdlp")}
                  description={t("settings.autoUpdateYtdlpDesc")}
                >
                  <Switch
                    checked={settings.autoUpdateYtdlp}
                    onCheckedChange={(checked) =>
                      saveSetting("auto_update_ytdlp", String(checked))
                    }
                  />
                </SettingItem>

                {/* Sign-in: browser cookies or cookies.txt — desktop only
                    (Android has no browser profiles to read) */}
                {platform !== "android" && (
                  <SettingItem
                    title={t("signIn.title")}
                    description={t("signIn.desc")}
                  >
                    <div className="flex flex-col items-start gap-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <button
                          type="button"
                          aria-pressed={
                            !settings.cookiesFile &&
                            settings.browserForCookies === "none"
                          }
                          onClick={() => {
                            void saveSetting("cookies_file", "");
                            void saveSetting("browser_cookies", "none");
                          }}
                          className={cn(
                            "inline-flex h-8 items-center rounded-full border px-3.5 text-sm font-medium transition-[background-color,border-color,color,transform] duration-150 ease-out active:scale-95 motion-reduce:active:scale-100",
                            !settings.cookiesFile &&
                              settings.browserForCookies === "none"
                              ? "border-primary bg-primary text-primary-foreground"
                              : "border-border/60 bg-background/60 hover:bg-background",
                          )}
                        >
                          {t("signIn.off")}
                        </button>
                        <SignInPicker
                          size="md"
                          current={
                            settings.cookiesFile
                              ? undefined
                              : settings.browserForCookies
                          }
                          onPick={async (choice) => {
                            await saveSignIn(choice, saveSetting);
                            toast.success(
                              choice.kind === "browser"
                                ? t("signIn.usingBrowser", {
                                    browser:
                                      BROWSER_NAMES[choice.browser] ??
                                      choice.browser,
                                  })
                                : t("signIn.usingFile", { count: choice.count }),
                            );
                          }}
                        />
                      </div>
                      {settings.cookiesFile && (
                        <div className="flex max-w-full items-center gap-2 rounded-full bg-primary/10 py-1 pe-1 ps-3 text-xs text-primary">
                          <span dir="ltr" className="truncate" title={settings.cookiesFile}>
                            {settings.cookiesFile.split(/[\\/]/).pop()}
                          </span>
                          <button
                            type="button"
                            onClick={() => void saveSetting("cookies_file", "")}
                            className="rounded-full px-2 py-0.5 font-medium hover:bg-primary/15"
                          >
                            {t("signIn.removeFile")}
                          </button>
                        </div>
                      )}
                      <p className="text-xs text-muted-foreground">
                        {t("signIn.hint")}
                      </p>
                    </div>
                  </SettingItem>
                )}

                {/* yt-dlp flags */}
                <SettingItem
                  title={t("settings.ytdlpFlags")}
                  description={t("settings.ytdlpFlagsDesc")}
                >
                  <Input
                    dir="ltr"
                    placeholder={t("settings.ytdlpFlagsPlaceholder")}
                    className="max-w-md rounded-full"
                    defaultValue={settings.ytdlpFlags}
                    onBlur={(e) => saveSetting("ytdlp_flags", e.target.value)}
                  />
                </SettingItem>

                {/* Config file — desktop only */}
                {platform !== "android" && (
                  <SettingItem
                    title={t("settings.configFile")}
                    description={t("settings.configFileDesc")}
                  >
                    <div className="flex gap-2 flex-col sm:flex-row w-full sm:max-w-md items-end sm:items-center">
                      <Input
                        value={settings.configPath}
                        readOnly
                        className="flex-1 w-full bg-background/50"
                      />
                      <Button
                        variant="secondary"
                        onClick={() => saveSetting("config_file", "")}
                        className="w-full sm:w-auto"
                      >
                        {t("settings.clearConfig")}
                      </Button>
                    </div>
                  </SettingItem>
                )}
              </div>
            </div>

            <div className="surface overflow-hidden">
              <DiagnosticsCard />
            </div>
          </TabsContent>
        </ScrollArea>
      </Tabs>
    </div>
  );
}

function SettingItem({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-col justify-between gap-3 p-4 sm:p-5 md:flex-row md:items-center md:gap-6">
      <div className="min-w-0 space-y-1 md:min-w-[180px] md:flex-1">
        <p className="text-sm font-semibold">{title}</p>
        {description && (
          <p className="text-xs text-muted-foreground leading-relaxed">
            {description}
          </p>
        )}
      </div>
      {/* Controls wrap instead of running off the edge (long option rows, RU text) */}
      <div className="w-full min-w-0 md:flex md:w-auto md:max-w-[62%] md:justify-end md:text-end md:[&>div]:justify-end">
        {children}
      </div>
    </div>
  );
}

/** Segmented choice (one of a few options), styled like the other pickers. */
function ChoiceGroup<T extends string>({
  value,
  options,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="flex flex-wrap gap-2" role="radiogroup">
      {options.map((o) => (
        <Button
          key={o.value}
          role="radio"
          aria-checked={value === o.value}
          variant={value === o.value ? "default" : "outline"}
          size="sm"
          className={`rounded-full h-9 shadow-sm ${value !== o.value ? "bg-background/50" : ""}`}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </Button>
      ))}
    </div>
  );
}

/** Same rule as the backend: http(s)/socks URL with a host. */
function isProxyUrl(value: string): boolean {
  try {
    const u = new URL(value);
    return (
      ["http:", "https:", "socks4:", "socks4a:", "socks5:", "socks5h:"].includes(
        u.protocol,
      ) && u.hostname !== ""
    );
  } catch {
    return false;
  }
}

const SPONSOR_CATEGORIES = [
  "sponsor",
  "selfpromo",
  "interaction",
  "intro",
  "outro",
  "preview",
  "hook",
  "filler",
  "music_offtopic",
] as const;
/** What the backend uses for "cut out" when nothing is picked ("mark" takes all). */
const SPONSOR_REMOVE_DEFAULT = ["sponsor", "selfpromo", "interaction"];

/** Toggle chips for the SponsorBlock categories. */
function SponsorCategories({
  mode,
  value,
  onChange,
}: {
  mode: "off" | "mark" | "remove";
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation();
  const picked = value
    ? value.split(",").filter(Boolean)
    : mode === "mark"
      ? [...SPONSOR_CATEGORIES]
      : [...SPONSOR_REMOVE_DEFAULT];
  const toggle = (c: string) => {
    const next = picked.includes(c)
      ? picked.filter((x) => x !== c)
      : [...picked, c];
    // Keep at least one: an empty list would mean "the defaults" again
    if (next.length) onChange(next.join(","));
  };
  return (
    <div className="flex flex-wrap gap-1.5 md:justify-end">
      {SPONSOR_CATEGORIES.map((c) => (
        <Button
          key={c}
          variant={picked.includes(c) ? "default" : "outline"}
          size="sm"
          aria-pressed={picked.includes(c)}
          className={`rounded-full h-7 text-xs shadow-sm ${picked.includes(c) ? "" : "bg-background/50"}`}
          onClick={() => toggle(c)}
        >
          {t(`settings.sponsorCat.${c}`)}
        </Button>
      ))}
    </div>
  );
}

/** "Forget N videos": clears the download archive so they download again. */
function ArchiveClearButton() {
  const { t } = useTranslation();
  const [count, setCount] = useState<number | null>(null);
  useEffect(() => {
    commands.archiveCount().then(setCount).catch(() => setCount(null));
  }, []);
  if (!count) return null;
  return (
    <Button
      variant="ghost"
      size="sm"
      className="h-7 rounded-full px-2.5 text-xs text-muted-foreground"
      onClick={() =>
        void commands
          .archiveClear()
          .then(() => {
            setCount(0);
            toast.success(t("settings.archiveCleared"));
          })
          .catch((e) => toast.error(String(e)))
      }
    >
      {t("settings.archiveClear", { count })}
    </Button>
  );
}
