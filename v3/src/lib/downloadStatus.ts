import type { DownloadStatus } from "@/lib/tauri";

/**
 * Statuses of a download that holds (or waits for) a slot in the queue:
 * counted as "active", can be paused or cancelled.
 */
const ACTIVE: ReadonlySet<DownloadStatus> = new Set<DownloadStatus>([
  "queued",
  "downloading",
  "merging",
  "recording",
  "waiting",
  "retrying",
]);

/** Statuses with a yt-dlp process at work: the row shows its progress line. */
const RUNNING: ReadonlySet<DownloadStatus> = new Set<DownloadStatus>([
  "downloading",
  "merging",
  "recording",
  "waiting",
  "retrying",
]);

export const isActiveStatus = (status: DownloadStatus): boolean =>
  ACTIVE.has(status);

export const isRunningStatus = (status: DownloadStatus): boolean =>
  RUNNING.has(status);

/** Pausable: the partial file is kept (--continue) and resumed later. */
export const canPause = (status: DownloadStatus): boolean =>
  status === "downloading" ||
  status === "recording" ||
  status === "waiting" ||
  status === "retrying";

/** No percentage to show: a live recording, a premiere not started yet, or
 * a pause while the network is down. */
export const isIndeterminateStatus = (status: DownloadStatus): boolean =>
  status === "recording" || status === "waiting" || status === "retrying";
