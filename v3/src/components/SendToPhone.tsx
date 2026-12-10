import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { atom, useAtom, useAtomValue } from "jotai";
import { Copy, Loader2, Smartphone } from "lucide-react";
import { toast } from "sonner";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { usePageStrings } from "@/components/RemoteSend";
import { commands, type DownloadItem } from "@/lib/tauri";
import { settingsAtom } from "@/store/atoms";

/** The download whose file is being sent to a phone (null: dialog closed). */
export const sendToPhoneAtom = atom<DownloadItem | null>(null);

type Link = { url?: string | null; qrSvg?: string | null; started: boolean };

/**
 * "Send to phone": a QR code the phone scans to download a finished file
 * straight from this computer over Wi-Fi. Mounted once (desktop only).
 */
export function SendToPhoneDialog() {
  const { t } = useTranslation();
  const [item, setItem] = useAtom(sendToPhoneAtom);
  const remoteEnabled = useAtomValue(settingsAtom).remoteEnabled;
  const strings = usePageStrings();
  const [link, setLink] = useState<Link | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Whether this dialog started the receiver (stop it again on close).
  const startedHere = useRef(false);

  useEffect(() => {
    if (!item) return;
    let cancelled = false;
    setLink(null);
    setError(null);
    commands
      .remoteFileLink(item.id, strings())
      .then((l) => {
        if (cancelled) return;
        startedHere.current = startedHere.current || l.started;
        setLink(l);
      })
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, [item, strings]);

  const close = () => {
    setItem(null);
    if (startedHere.current && !remoteEnabled) {
      void commands.remoteStop().catch(() => {});
    }
    startedHere.current = false;
  };

  return (
    <Dialog open={!!item} onOpenChange={(o) => !o && close()}>
      <DialogContent className="w-[calc(100%-2rem)] max-w-sm rounded-surface">
        <DialogTitle className="flex items-center gap-2 text-base">
          <Smartphone className="h-4 w-4 text-primary" aria-hidden />
          {t("remote.sendToPhone")}
        </DialogTitle>
        <DialogDescription className="line-clamp-2 text-xs">
          {item?.title}
        </DialogDescription>

        <div className="flex flex-col items-center gap-3 pt-1 text-center">
          {error ? (
            <p className="text-sm text-destructive">
              {error === "file_missing"
                ? t("remote.fileMissing")
                : t("remote.shareFailed", { error })}
            </p>
          ) : !link ? (
            <Loader2 className="my-16 h-6 w-6 animate-spin text-muted-foreground" />
          ) : link.qrSvg && link.url ? (
            <>
              <div
                className="h-52 w-52 overflow-hidden rounded-xl bg-white p-1 [&>svg]:h-full [&>svg]:w-full"
                // SVG produced by our own backend from the file address
                dangerouslySetInnerHTML={{ __html: link.qrSvg }}
                role="img"
                aria-label={t("remote.scanToDownload")}
              />
              <p className="text-sm font-medium">{t("remote.scanToDownload")}</p>
              <p className="text-xs leading-relaxed text-muted-foreground">
                {t("remote.sameWifiTicket")}
              </p>
              <div className="flex w-full items-center gap-1 rounded-full bg-muted/60 py-1 pe-1 ps-3">
                <span dir="ltr" className="min-w-0 flex-1 truncate text-start text-xs">
                  {link.url}
                </span>
                <Button
                  variant="ghost"
                  size="icon"
                  className="h-7 w-7 rounded-full"
                  aria-label={t("remote.copyLink")}
                  onClick={() =>
                    void navigator.clipboard
                      .writeText(link.url ?? "")
                      .then(() => toast.success(t("download.linkCopied")))
                  }
                >
                  <Copy className="h-3.5 w-3.5" />
                </Button>
              </div>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">{t("remote.noNetwork")}</p>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
