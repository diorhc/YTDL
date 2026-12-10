/**
 * Error categories produced by the backend (`classify_download_error` in
 * download.rs). Kept as a string union so unknown future codes degrade to
 * "unknown" instead of breaking the UI.
 */
export type DownloadErrorCode =
  | "ytdlp_missing"
  | "ffmpeg_missing"
  | "disk"
  | "rate_limited"
  | "auth_required"
  | "cookies_locked"
  | "cookies_unreadable"
  | "geo_blocked"
  | "format_unavailable"
  | "unsupported_url"
  | "extractor_outdated"
  | "unavailable"
  | "network"
  | "unknown";

/** What the user can do about an error, rendered as a button next to the hint. */
export type DownloadErrorAction =
  | "open_cookies_settings"
  /** Pick a browser (or cookies.txt) right in the error, then retry. */
  | "sign_in"
  /** Retry with the same options (after the user closed the browser). */
  | "retry_same"
  | "open_download_settings"
  | "update_ytdlp"
  | "install_ytdlp"
  | "install_ffmpeg"
  | "retry";

export interface DownloadErrorHint {
  /** i18n key under `downloadErrors.*` */
  messageKey: string;
  action?: DownloadErrorAction;
  /** i18n key for the action button */
  actionKey?: string;
}

const HINTS: Record<DownloadErrorCode, DownloadErrorHint> = {
  ytdlp_missing: {
    messageKey: "downloadErrors.ytdlpMissing",
    action: "install_ytdlp",
    actionKey: "downloadErrors.installYtdlp",
  },
  ffmpeg_missing: {
    messageKey: "downloadErrors.ffmpegMissing",
    action: "install_ffmpeg",
    actionKey: "downloadErrors.installFfmpeg",
  },
  disk: {
    messageKey: "downloadErrors.disk",
    action: "open_download_settings",
    actionKey: "downloadErrors.changeFolder",
  },
  rate_limited: {
    messageKey: "downloadErrors.rateLimited",
    action: "sign_in",
    actionKey: "downloadErrors.signInWith",
  },
  auth_required: {
    messageKey: "downloadErrors.authRequired",
    action: "sign_in",
    actionKey: "downloadErrors.signInWith",
  },
  cookies_locked: {
    messageKey: "downloadErrors.cookiesLocked",
    action: "retry_same",
    actionKey: "downloadErrors.retry",
  },
  cookies_unreadable: {
    messageKey: "downloadErrors.cookiesUnreadable",
    action: "sign_in",
    actionKey: "downloadErrors.signInWith",
  },
  geo_blocked: { messageKey: "downloadErrors.geoBlocked" },
  format_unavailable: {
    messageKey: "downloadErrors.formatUnavailable",
    action: "retry",
    actionKey: "downloadErrors.retryBest",
  },
  unsupported_url: { messageKey: "downloadErrors.unsupportedUrl" },
  extractor_outdated: {
    messageKey: "downloadErrors.extractorOutdated",
    action: "update_ytdlp",
    actionKey: "downloadErrors.updateYtdlp",
  },
  unavailable: { messageKey: "downloadErrors.unavailable" },
  network: { messageKey: "downloadErrors.network" },
  unknown: { messageKey: "downloadErrors.unknown" },
};

export function normalizeErrorCode(code?: string | null): DownloadErrorCode {
  return code && code in HINTS ? (code as DownloadErrorCode) : "unknown";
}

export function getErrorHint(code?: string | null): DownloadErrorHint {
  return HINTS[normalizeErrorCode(code)];
}
