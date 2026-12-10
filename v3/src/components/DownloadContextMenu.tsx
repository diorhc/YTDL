import type { ReactNode } from "react";
import * as ContextMenu from "@radix-ui/react-context-menu";
import { useDirection } from "@radix-ui/react-direction";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { toast } from "sonner";
import {
  Copy,
  ExternalLink,
  FolderOpen,
  Globe,
  Mic,
  Pause,
  Play,
  RotateCcw,
  Smartphone,
  Trash2,
  X,
} from "lucide-react";
import { commands, type DownloadItem } from "@/lib/tauri";
import { canPause, isActiveStatus } from "@/lib/downloadStatus";
import { sendToPhoneAtom } from "@/components/SendToPhone";
import { platformAtom } from "@/store/atoms";
import { useAtomValue, useSetAtom } from "jotai";
import { cn } from "@/lib/utils";

const itemClass =
  "flex cursor-default select-none items-center gap-2.5 rounded-md px-2.5 py-1.5 text-sm outline-none data-[highlighted]:bg-accent data-[highlighted]:text-accent-foreground data-[disabled]:opacity-50";

/**
 * Right-click menu for a download row: every action in one place, including
 * ones without a visible button (copy link, open on the site).
 */
export function DownloadContextMenu({
  download,
  onPause,
  onResume,
  onCancel,
  onRetry,
  onDelete,
  children,
}: {
  download: DownloadItem;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
  onRetry: (id: string) => void;
  onDelete: (item: DownloadItem) => void;
  children: ReactNode;
}) {
  const navigate = useNavigate();
  const { t } = useTranslation();
  // context-menu bundles its own copy of react-direction, so pass it through.
  const dir = useDirection();
  const { status, filePath } = download;
  const active = isActiveStatus(status);
  const platform = useAtomValue(platformAtom);
  const desktop = platform !== "" && platform !== "android" && platform !== "ios";
  const sendToPhone = useSetAtom(sendToPhoneAtom);

  return (
    <ContextMenu.Root dir={dir}>
      <ContextMenu.Trigger asChild>{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content
          className={cn(
            "z-50 min-w-[200px] overflow-hidden rounded-card border border-border bg-popover p-1 text-popover-foreground shadow-lg",
            "data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95 data-[state=closed]:animate-out data-[state=closed]:fade-out-0",
          )}
        >
          {status === "completed" && filePath && (
            <>
              <ContextMenu.Item
                className={itemClass}
                onSelect={() =>
                  commands
                    .openPath(filePath)
                    .catch((e) => toast.error(String(e)))
                }
              >
                <ExternalLink className="h-4 w-4" />
                {t("download.openFile")}
              </ContextMenu.Item>
              <ContextMenu.Item
                className={itemClass}
                onSelect={() =>
                  commands
                    .revealPath(filePath)
                    .catch((e) => toast.error(String(e)))
                }
              >
                <FolderOpen className="h-4 w-4" />
                {t("download.showInFolder")}
              </ContextMenu.Item>
              <ContextMenu.Item
                className={itemClass}
                onSelect={() =>
                  navigate("/transcribe", { state: { transcribeFile: filePath } })
                }
              >
                <Mic className="h-4 w-4" />
                {t("download.transcribe")}
              </ContextMenu.Item>
              {desktop && (
                <ContextMenu.Item
                  className={itemClass}
                  onSelect={() => sendToPhone(download)}
                >
                  <Smartphone className="h-4 w-4" />
                  {t("remote.sendToPhone")}
                </ContextMenu.Item>
              )}
              <ContextMenu.Separator className="my-1 h-px bg-border" />
            </>
          )}
          {canPause(status) && (
            <ContextMenu.Item
              className={itemClass}
              onSelect={() => onPause(download.id)}
            >
              <Pause className="h-4 w-4" />
              {t("download.pause")}
            </ContextMenu.Item>
          )}
          {status === "paused" && (
            <ContextMenu.Item
              className={itemClass}
              onSelect={() => onResume(download.id)}
            >
              <Play className="h-4 w-4" />
              {t("download.resume")}
            </ContextMenu.Item>
          )}
          {(status === "error" || status === "cancelled") && (
            <ContextMenu.Item
              className={itemClass}
              onSelect={() => onRetry(download.id)}
            >
              <RotateCcw className="h-4 w-4" />
              {t("download.retry")}
            </ContextMenu.Item>
          )}
          <ContextMenu.Item
            className={itemClass}
            onSelect={() => {
              void navigator.clipboard
                .writeText(download.url)
                .then(() => toast.success(t("download.linkCopied")));
            }}
          >
            <Copy className="h-4 w-4" />
            {t("download.copyUrl")}
          </ContextMenu.Item>
          <ContextMenu.Item
            className={itemClass}
            onSelect={() =>
              commands
                .openExternal(download.url)
                .catch((e) => toast.error(String(e)))
            }
          >
            <Globe className="h-4 w-4" />
            {t("download.openOnSite")}
          </ContextMenu.Item>
          <ContextMenu.Separator className="my-1 h-px bg-border" />
          {(active || status === "paused") && (
            <ContextMenu.Item
              className={cn(itemClass, "text-destructive")}
              onSelect={() => onCancel(download.id)}
            >
              <X className="h-4 w-4" />
              {t("download.cancel")}
            </ContextMenu.Item>
          )}
          <ContextMenu.Item
            className={cn(itemClass, "text-destructive")}
            onSelect={() => onDelete(download)}
          >
            <Trash2 className="h-4 w-4" />
            {t("download.remove")}
          </ContextMenu.Item>
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}
