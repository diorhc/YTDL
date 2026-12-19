import { useState, useEffect, useCallback } from "react";
import { PageHeader } from "@/components/layout/PageHeader";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import {
  ExternalLink,
  Heart,
  Github,
  RefreshCw,
  Download,
  CheckCircle2,
  Loader2,
} from "lucide-react";
import { commands } from "@/lib/tauri";
import { toast } from "sonner";
import { listen } from "@tauri-apps/api/event";

const CREDITS = [
  { name: "Tauri", url: "https://tauri.app", roleKey: "framework" },
  {
    name: "yt-dlp",
    url: "https://github.com/yt-dlp/yt-dlp",
    roleKey: "downloadEngine",
  },
  { name: "FFmpeg", url: "https://ffmpeg.org", roleKey: "mediaProcessing" },
  {
    name: "whisper.cpp",
    url: "https://github.com/ggerganov/whisper.cpp",
    roleKey: "transcription",
  },
  { name: "React", url: "https://react.dev", roleKey: "uiLibrary" },
  { name: "shadcn/ui", url: "https://ui.shadcn.com", roleKey: "uiComponents" },
  { name: "Tailwind CSS", url: "https://tailwindcss.com", roleKey: "styling" },
];

type UpdateState =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "up-to-date"
  | "error";

export function AboutPage() {
  const { t } = useTranslation();
  const [version, setVersion] = useState("3.3.1");
  const [updateState, setUpdateState] = useState<UpdateState>("idle");
  const [updateVersion, setUpdateVersion] = useState<string>("");
  const [downloadProgress, setDownloadProgress] = useState(0);
  const [platform, setPlatform] = useState("");

  useEffect(() => {
    commands
      .getAppVersion()
      .then(setVersion)
      .catch(() => {});
    commands
      .getPlatform()
      .then(setPlatform)
      .catch(() => {});
  }, []);

  const isAndroid = platform === "android";

  const handleOpenUrl = async (url: string) => {
    try {
      await commands.openExternal(url);
    } catch {
      window.open(url, "_blank");
    }
  };

  const handleCheckUpdate = useCallback(async () => {
    setUpdateState("checking");
    try {
      // Tauri's updater has no Android support: the app has its own there
      const update = isAndroid
        ? await commands.checkAndroidUpdate()
        : await (await import("@tauri-apps/plugin-updater")).check();

      if (update) {
        setUpdateVersion(update.version);
        setUpdateState("available");
      } else {
        setUpdateState("up-to-date");
        toast.success(t("about.upToDate"));
      }
    } catch (err) {
      // Say so instead of quietly opening the browser: a silent fallback
      // hid that in-app updates never worked.
      console.error("Update check failed:", err);
      setUpdateState("error");
    }
  }, [isAndroid, t]);

  const handleDownloadAndInstall = useCallback(async () => {
    setUpdateState("downloading");
    setDownloadProgress(0);
    if (isAndroid) {
      const unlisten = await listen<number>("app-update-progress", (event) =>
        setDownloadProgress(event.payload),
      );
      try {
        // The downloaded file is kept, so a second tap only opens the installer
        await commands.installAndroidUpdate();
        setUpdateState("ready");
      } catch (err) {
        console.error("Update failed:", err);
        setUpdateState("error");
        toast.error(String(err));
      } finally {
        unlisten();
      }
      return;
    }
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const update = await check();
      if (!update) return;

      let totalLength = 0;
      let downloaded = 0;

      await update.downloadAndInstall((event) => {
        if (event.event === "Started" && event.data.contentLength) {
          totalLength = event.data.contentLength;
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          if (totalLength > 0) {
            setDownloadProgress(Math.round((downloaded / totalLength) * 100));
          }
        } else if (event.event === "Finished") {
          setDownloadProgress(100);
        }
      });

      setUpdateState("ready");
      toast.success(t("about.updateReady"));
    } catch (err) {
      console.error("Update download failed:", err);
      setUpdateState("error");
      toast.error(String(err));
    }
  }, [isAndroid, t]);

  const handleRestart = useCallback(async () => {
    try {
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch {
      toast.error(t("messages.restartFailed"));
    }
  }, [t]);

  const renderUpdateSection = () => {
    switch (updateState) {
      case "checking":
        return (
          <div className="flex items-center gap-2">
            <Loader2 className="w-4 h-4 animate-spin text-primary" />
            <span className="text-xs text-muted-foreground">
              {t("about.checkUpdate")}...
            </span>
          </div>
        );

      case "available":
        return (
          <div className="space-y-3">
            <p className="text-sm font-medium text-primary">
              {t("about.updateAvailable")}: v{updateVersion}
            </p>
            <Button size="sm" onClick={handleDownloadAndInstall}>
              <Download className="w-4 h-4 me-1.5" />
              {t("about.updateDownload")}
            </Button>
          </div>
        );

      case "downloading":
        return (
          <div className="space-y-2 w-full">
            <div className="flex items-center gap-2">
              <Loader2 className="w-4 h-4 animate-spin text-primary" />
              <span className="text-xs text-muted-foreground">
                {t("about.updateDownload")}... {downloadProgress}%
              </span>
            </div>
            <Progress value={downloadProgress} className="h-2" />
          </div>
        );

      case "ready":
        if (isAndroid) {
          return (
            <div className="space-y-3">
              <p className="text-xs leading-relaxed text-muted-foreground">
                {t("about.updateInstallHint")}
              </p>
              <Button size="sm" onClick={handleDownloadAndInstall}>
                <Download className="w-4 h-4 me-1.5" />
                {t("about.updateInstall")}
              </Button>
            </div>
          );
        }
        return (
          <div className="space-y-2">
            <div className="flex items-center gap-2">
              <CheckCircle2 className="w-4 h-4 text-green-500" />
              <span className="text-sm font-medium text-green-500">
                {t("about.updateReady")}
              </span>
            </div>
            <Button size="sm" onClick={handleRestart}>
              <RefreshCw className="w-4 h-4 me-1.5" />
              {t("about.updateReady")}
            </Button>
          </div>
        );

      case "up-to-date":
        return (
          <div className="flex items-center justify-between w-full">
            <div className="flex items-center gap-2">
              <CheckCircle2 className="w-4 h-4 text-green-500" />
              <span className="text-xs text-muted-foreground">
                {t("about.upToDate")}
              </span>
            </div>
            <Button variant="outline" size="sm" onClick={handleCheckUpdate}>
              <RefreshCw className="w-4 h-4 me-1.5" />
              {t("about.checkUpdate")}
            </Button>
          </div>
        );

      case "error":
        return (
          <div className="space-y-2">
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t("about.updateCheckFailed")}
            </p>
            <div className="flex flex-wrap gap-2">
              <Button variant="outline" size="sm" onClick={handleCheckUpdate}>
                <RefreshCw className="w-4 h-4 me-1.5" />
                {t("about.checkUpdate")}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => handleOpenUrl("https://github.com/diorhc/YTDL/releases/latest")}
              >
                <ExternalLink className="w-4 h-4 me-1.5" />
                {t("about.openReleases")}
              </Button>
            </div>
          </div>
        );

      default:
        return (
          <Button variant="outline" size="sm" onClick={handleCheckUpdate}>
            <RefreshCw className="w-4 h-4 me-1.5" />
            {t("about.checkUpdate")}
          </Button>
        );
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader title={t("about.title")} description={t("about.subtitle")} />
      <div className="min-h-0 flex-1 overflow-y-auto px-4 pb-6 sm:px-6">
        <div className="w-full max-w-2xl space-y-4">
          {/* Version and updates */}
          <section className="surface flex flex-col gap-3 p-4 sm:p-5">
            <p className="num text-sm font-medium">
              {t("about.currentVersion")}:{" "}
              <span className="text-muted-foreground">{version}</span>
            </p>
            {renderUpdateSection()}
          </section>

          {/* Credits: the whole row opens the project page */}
          <section className="surface overflow-hidden">
            <h2 className="px-4 pb-2 pt-4 text-sm font-semibold sm:px-5">
              {t("about.credits.title")}
            </h2>
            <ul className="divide-y divide-border">
              {CREDITS.map((c) => (
                <li key={c.name}>
                  <button
                    type="button"
                    onClick={() => handleOpenUrl(c.url)}
                    className="group flex w-full items-center justify-between gap-3 px-4 py-3 text-start transition-colors hover:bg-accent/60 active:bg-accent sm:px-5"
                  >
                    <span className="min-w-0">
                      <span className="block text-sm font-medium">
                        {c.name}
                      </span>
                      <span className="block text-xs text-muted-foreground">
                        {t(`about.credits.${c.roleKey}`)}
                      </span>
                    </span>
                    <ExternalLink className="h-4 w-4 shrink-0 text-muted-foreground transition-colors group-hover:text-foreground" />
                  </button>
                </li>
              ))}
            </ul>
          </section>

          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              className="rounded-full"
              onClick={() => handleOpenUrl("https://github.com/diorhc/YTDL")}
            >
              <Github />
              GitHub
            </Button>
            <Button
              variant="outline"
              className="rounded-full"
              onClick={() =>
                handleOpenUrl("https://github.com/sponsors/diorhc")
              }
            >
              <Heart />
              {t("about.sponsor")}
            </Button>
          </div>

          <p className="text-xs text-muted-foreground">
            {platform === "android" ? t("about.licenseAndroid") : t("about.license")}
          </p>
        </div>
      </div>
    </div>
  );
}
