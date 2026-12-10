import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { useAtomValue, useSetAtom } from "jotai";
import { listen } from "@tauri-apps/api/event";
import { Copy, RefreshCw, Smartphone } from "lucide-react";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { commands, type RemoteInfo } from "@/lib/tauri";
import { platformAtom, settingsAtom, sharedUrlAtom } from "@/store/atoms";

const isDesktop = (p: string) => p !== "" && p !== "android" && p !== "ios";

/** Phone page text in the app's current language. */
export function usePageStrings() {
  const { t, i18n } = useTranslation();
  return useCallback(
    () => ({
      title: t("remote.pageTitle"),
      hint: t("remote.pageHint"),
      placeholder: "https://…",
      send: t("remote.pageSend"),
      sent: t("remote.pageSent"),
      failed: t("remote.pageFailed"),
      offline: t("remote.pageOffline"),
      files: t("remote.pageFiles"),
      noFiles: t("remote.pageNoFiles"),
      uploadTitle: t("remote.pageUploadTitle"),
      uploadChoose: t("remote.pageUploadChoose"),
      uploaded: t("remote.pageUploaded"),
      uploadFailed: t("remote.pageUploadFailed"),
      uploadTooBig: t("remote.pageUploadTooBig"),
    }),
    // i18n.language: re-run when the language changes
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [t, i18n.language],
  );
}

/**
 * Keeps the receiver running while "Send from phone" is on and turns a
 * received link into a prefilled Download page. Renders nothing.
 */
export function RemoteLinkReceiver() {
  const { t } = useTranslation();
  const platform = useAtomValue(platformAtom);
  const enabled = useAtomValue(settingsAtom).remoteEnabled;
  const setSharedUrl = useSetAtom(sharedUrlAtom);
  const navigate = useNavigate();
  const strings = usePageStrings();

  useEffect(() => {
    if (!isDesktop(platform) || !enabled) return;
    commands.remoteStart(strings()).catch((e) => console.warn("[remote]", e));
  }, [platform, enabled, strings]);

  useEffect(() => {
    if (!isDesktop(platform)) return;
    const off = listen<{ url: string }>("remote-link", (e) => {
      setSharedUrl(e.payload.url);
      navigate("/download");
      toast.success(t("remote.received"));
    });
    const offFile = listen<{ name: string; path: string }>("remote-file", (e) => {
      toast.success(t("remote.fileReceived", { name: e.payload.name }), {
        duration: 10000,
        action: {
          label: t("transcribe.showInFolder"),
          onClick: () => void commands.revealPath(e.payload.path).catch(() => {}),
        },
      });
    });
    return () => {
      void off.then((f) => f());
      void offFile.then((f) => f());
    };
  }, [platform, setSharedUrl, navigate, t]);

  return null;
}

/** Settings card: switch, QR code to scan, link, and "new link". */
export function RemoteSendSetting({
  enabled,
  onToggle,
}: {
  enabled: boolean;
  onToggle: (on: boolean) => Promise<void> | void;
}) {
  const { t } = useTranslation();
  const strings = usePageStrings();
  const [info, setInfo] = useState<RemoteInfo | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!enabled) {
      setInfo(null);
      return;
    }
    let alive = true;
    commands
      .remoteStart(strings())
      .then((i) => alive && setInfo(i))
      .catch((e) => toast.error(String(e)));
    return () => {
      alive = false;
    };
  }, [enabled, strings]);

  const toggle = async (on: boolean) => {
    setBusy(true);
    try {
      if (!on) await commands.remoteStop();
      await onToggle(on);
    } finally {
      setBusy(false);
    }
  };

  const [ttl, setTtl] = useState("0");
  useEffect(() => {
    commands
      .getSettings()
      .then((s) => setTtl(s.remote_link_ttl || "0"))
      .catch(() => {});
  }, []);
  const changeTtl = async (value: string) => {
    setTtl(value);
    await commands.saveSetting("remote_link_ttl", value);
    // A new secret starts the new lifetime now.
    if (enabled) await reset();
  };

  const reset = async () => {
    setBusy(true);
    try {
      setInfo(await commands.remoteReset());
      toast.success(t("remote.resetDone"));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-4 p-4 sm:p-5">
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 gap-3">
          <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-primary/10 text-primary">
            <Smartphone className="h-4 w-4" />
          </div>
          <div className="min-w-0 space-y-1">
            <p className="text-sm font-semibold">{t("remote.title")}</p>
            <p className="text-xs leading-relaxed text-muted-foreground">
              {t("remote.desc")}
            </p>
          </div>
        </div>
        <Switch
          checked={enabled}
          disabled={busy}
          onCheckedChange={(v) => void toggle(v)}
          aria-label={t("remote.title")}
        />
      </div>

      {enabled && info && (
        <div className="flex flex-col items-center gap-4 rounded-card border border-border/70 bg-background/50 p-4 sm:flex-row sm:items-start">
          {info.qrSvg ? (
            <div
              className="h-40 w-40 shrink-0 overflow-hidden rounded-xl bg-white p-1 [&>svg]:h-full [&>svg]:w-full"
              // SVG produced by our own backend from the page address
              dangerouslySetInnerHTML={{ __html: info.qrSvg }}
              role="img"
              aria-label={t("remote.scan")}
            />
          ) : null}
          <div className="flex min-w-0 flex-1 flex-col gap-2 text-center sm:text-start">
            {info.url ? (
              <>
                <p className="text-sm font-medium">{t("remote.scan")}</p>
                <p className="text-xs leading-relaxed text-muted-foreground">
                  {t("remote.sameWifi")}
                </p>
                <div className="flex items-center gap-1 rounded-full bg-muted/60 py-1 pe-1 ps-3">
                  <span dir="ltr" className="min-w-0 flex-1 truncate text-start text-xs">
                    {info.url}
                  </span>
                  <Button
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7 rounded-full"
                    aria-label={t("remote.copyLink")}
                    onClick={() =>
                      void navigator.clipboard
                        .writeText(info.url!)
                        .then(() => toast.success(t("remote.linkCopied")))
                    }
                  >
                    <Copy className="h-3.5 w-3.5" />
                  </Button>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => void reset()}
                  className="h-8 self-center rounded-full sm:self-start"
                >
                  <RefreshCw className="me-1.5 h-3.5 w-3.5" />
                  {t("remote.reset")}
                </Button>
                <label className="flex items-center justify-center gap-2 text-xs text-muted-foreground sm:justify-start">
                  {t("remote.linkLifetime")}
                  <select
                    value={ttl}
                    disabled={busy}
                    onChange={(e) => void changeTtl(e.target.value)}
                    className="h-7 rounded-full border border-border bg-background px-2.5 text-xs text-foreground"
                  >
                    <option value="0">{t("remote.lifetimeForever")}</option>
                    <option value="24">{t("remote.lifetimeDay")}</option>
                    <option value="1">{t("remote.lifetimeHour")}</option>
                  </select>
                </label>
              </>
            ) : (
              <p className="text-sm text-muted-foreground">{t("remote.noNetwork")}</p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
