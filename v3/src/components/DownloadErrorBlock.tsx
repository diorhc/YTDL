import { useState } from "react";
import { useAtom, useAtomValue } from "jotai";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { Loader2, Wrench } from "lucide-react";
import { toast } from "sonner";
import { commands, type DownloadItem } from "@/lib/tauri";
import { getErrorHint, type DownloadErrorAction } from "@/lib/downloadErrors";
import { platformAtom, settingsAtom } from "@/store/atoms";
import {
  BROWSER_NAMES,
  SignInPicker,
  saveSignIn,
  type SignInChoice,
} from "@/components/SignInPicker";

/**
 * Shows a failed download's reason in plain words plus one action that can
 * actually fix it (update yt-dlp, set up cookies, install ffmpeg, …).
 * The raw yt-dlp message stays available below for bug reports.
 */
export function DownloadErrorBlock({ download }: { download: DownloadItem }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [settings, setSettings] = useAtom(settingsAtom);
  const platform = useAtomValue(platformAtom);
  const hint = getErrorHint(download.errorCode);
  const currentBrowser =
    settings.cookiesFile ? undefined : settings.browserForCookies;
  const hintText = t(hint.messageKey, {
    browser: BROWSER_NAMES[currentBrowser ?? ""] ?? currentBrowser ?? "",
  });
  // Desktop picks a browser right here; Android has no browser cookies to
  // read, so it keeps the button that opens Settings.
  const inlineSignIn =
    hint.action === "sign_in" && platform !== "" && platform !== "android";

  const signInThenRetry = async (choice: SignInChoice) => {
    setBusy(true);
    try {
      await saveSignIn(choice);
      setSettings((s) =>
        choice.kind === "browser"
          ? { ...s, browserForCookies: choice.browser, cookiesFile: "" }
          : { ...s, cookiesFile: choice.path },
      );
      toast.success(
        choice.kind === "browser"
          ? t("signIn.usingBrowser", { browser: BROWSER_NAMES[choice.browser] ?? choice.browser })
          : t("signIn.usingFile", { count: choice.count }),
      );
      await commands.retryDownload(download.id);
    } catch (err) {
      toast.error(t("downloadErrors.fixFailed", { error: String(err) }));
    } finally {
      setBusy(false);
    }
  };

  const fixThenRetry = async (fix: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fix();
      toast.success(t("downloadErrors.fixed"));
      await commands.retryDownload(download.id);
    } catch (err) {
      toast.error(t("downloadErrors.fixFailed", { error: String(err) }));
    } finally {
      setBusy(false);
    }
  };

  const runAction = (action: DownloadErrorAction) => {
    switch (action) {
      case "open_cookies_settings":
      case "sign_in":
        navigate("/settings", { state: { tab: "advanced" } });
        break;
      case "retry_same":
        void fixThenRetry(async () => {});
        break;
      case "open_download_settings":
        navigate("/settings", { state: { tab: "downloads" } });
        break;
      case "update_ytdlp":
        void fixThenRetry(() => commands.updateYtdlp());
        break;
      case "install_ytdlp":
        void fixThenRetry(() => commands.installYtdlp());
        break;
      case "install_ffmpeg":
        void fixThenRetry(() => commands.installFfmpeg());
        break;
      case "retry":
        void retryInBest(download.id, setBusy, t);
        break;
    }
  };

  return (
    <div className="mt-1 flex flex-col gap-1.5 self-stretch">
      {hintText && (
        <div className="flex flex-wrap items-center gap-2">
          <p className="text-xs font-medium text-foreground/90">{hintText}</p>
          {hint.action && hint.actionKey && !inlineSignIn && (
            <button
              type="button"
              disabled={busy}
              onClick={() => runAction(hint.action!)}
              className="inline-flex items-center gap-1 rounded-full border border-border/60 bg-background/60 px-2.5 py-0.5 text-[11px] font-medium transition-[background-color,transform] duration-150 ease-out hover:bg-background active:scale-95 disabled:opacity-60 motion-reduce:active:scale-100"
            >
              {busy ? (
                <Loader2 className="h-3 w-3 animate-spin" />
              ) : (
                <Wrench className="h-3 w-3" />
              )}
              {busy ? t("downloadErrors.working") : t(hint.actionKey)}
            </button>
          )}
        </div>
      )}
      {inlineSignIn && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="text-[11px] text-muted-foreground">
            {t("downloadErrors.signInWith")}
          </span>
          <SignInPicker
            busy={busy}
            current={currentBrowser}
            exclude={
              download.errorCode === "cookies_unreadable" ? currentBrowser : undefined
            }
            onPick={signInThenRetry}
          />
        </div>
      )}
      <p
        className="self-start rounded bg-destructive/10 px-2 py-1 text-[11px] font-medium text-destructive line-clamp-2 break-words"
        title={download.error}
      >
        {download.error}
      </p>
    </div>
  );
}

async function retryInBest(
  id: string,
  setBusy: (v: boolean) => void,
  t: (k: string, o?: Record<string, unknown>) => string,
) {
  setBusy(true);
  try {
    await commands.retryDownload(id, "best");
  } catch (err) {
    toast.error(t("downloadErrors.fixFailed", { error: String(err) }));
  } finally {
    setBusy(false);
  }
}
