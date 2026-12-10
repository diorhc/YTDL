import { useTranslation } from "react-i18next";
import { m } from "motion/react";
import { cn } from "@/lib/utils";
import type { DownloadStatus } from "@/lib/tauri";
import { isRunningStatus } from "@/lib/downloadStatus";

/** Token-based color per status (see --status-* in globals.css). */
export const STATUS_TONE: Record<
  DownloadStatus,
  { text: string; bg: string; bar: string }
> = {
  downloading: {
    text: "text-status-active",
    bg: "bg-status-active/12",
    bar: "bg-status-active",
  },
  queued: {
    text: "text-status-queued",
    bg: "bg-status-queued/12",
    bar: "bg-status-queued",
  },
  paused: {
    text: "text-status-paused",
    bg: "bg-status-paused/12",
    bar: "bg-status-paused",
  },
  completed: {
    text: "text-status-done",
    bg: "bg-status-done/12",
    bar: "bg-status-done",
  },
  error: {
    text: "text-status-error",
    bg: "bg-status-error/12",
    bar: "bg-status-error",
  },
  cancelled: {
    text: "text-status-queued",
    bg: "bg-status-queued/12",
    bar: "bg-status-queued",
  },
  merging: {
    text: "text-status-merging",
    bg: "bg-status-merging/12",
    bar: "bg-status-merging",
  },
  recording: {
    text: "text-status-error",
    bg: "bg-status-error/12",
    bar: "bg-status-error",
  },
  waiting: {
    text: "text-status-queued",
    bg: "bg-status-queued/12",
    bar: "bg-status-queued",
  },
  retrying: {
    text: "text-status-paused",
    bg: "bg-status-paused/12",
    bar: "bg-status-paused",
  },
};

const LABEL_KEY: Record<DownloadStatus, string> = {
  downloading: "download.downloading",
  queued: "download.queued",
  paused: "download.paused",
  completed: "download.completed",
  error: "download.error",
  cancelled: "download.cancelled",
  merging: "download.merging",
  recording: "download.recording",
  waiting: "download.waitingPremiere",
  retrying: "download.waitingNetwork",
};

export function StatusBadge({
  status,
  className,
}: {
  status: DownloadStatus;
  className?: string;
}) {
  const { t } = useTranslation();
  const tone = STATUS_TONE[status] ?? STATUS_TONE.queued;
  const live = isRunningStatus(status);
  return (
    // Keyed by status: each change (queued → downloading → done) re-enters
    // with a short settle, so the row visibly acknowledges the new state.
    <m.span
      key={status}
      initial={{ opacity: 0, scale: 0.92 }}
      animate={{ opacity: 1, scale: 1 }}
      transition={{ duration: 0.2, ease: [0.23, 1, 0.32, 1] }}
      className={cn(
        "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-2 py-0.5 text-[11px] font-medium",
        tone.text,
        tone.bg,
        className,
      )}
    >
      {/* Small dot instead of color alone, so status isn't conveyed by hue only */}
      <span
        aria-hidden
        className={cn(
          "h-1.5 w-1.5 shrink-0 rounded-full",
          tone.bar,
          live && "animate-pulse motion-reduce:animate-none",
        )}
      />
      {LABEL_KEY[status] ? t(LABEL_KEY[status]) : status}
    </m.span>
  );
}
