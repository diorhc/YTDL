/**
 * "Subtitles after download": downloads that should be transcribed,
 * optionally translated, and get the subtitles embedded when they finish.
 * Kept in localStorage so the plan survives an app restart mid-download.
 */
export type AutoSubsPlan = {
  /** Target language code, or "" to keep the spoken language. */
  lang: string;
  /** Draw into the picture instead of adding a track. */
  burn: boolean;
};

const KEY = "ytdl.autoSubs";

function read(): Record<string, AutoSubsPlan> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

function write(all: Record<string, AutoSubsPlan>) {
  try {
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    // Storage full or blocked: the plan just won't survive a restart.
  }
}

export function planAutoSubs(downloadId: string, plan: AutoSubsPlan) {
  write({ ...read(), [downloadId]: plan });
}

/** The plan for a download, removed from storage (each runs once). */
export function takeAutoSubs(downloadId: string): AutoSubsPlan | null {
  const all = read();
  const plan = all[downloadId];
  if (!plan) return null;
  delete all[downloadId];
  write(all);
  return plan;
}

/** Last choice in the quality dialog, offered again next time. */
const LAST = "ytdl.autoSubs.last";
export function lastAutoSubs(): AutoSubsPlan & { on: boolean } {
  try {
    const v = JSON.parse(localStorage.getItem(LAST) || "null");
    if (v && typeof v.lang === "string") return { on: !!v.on, lang: v.lang, burn: !!v.burn };
  } catch {
    // fall through
  }
  return { on: false, lang: "", burn: false };
}
export function rememberAutoSubs(v: AutoSubsPlan & { on: boolean }) {
  try {
    localStorage.setItem(LAST, JSON.stringify(v));
  } catch {
    // ignore
  }
}
