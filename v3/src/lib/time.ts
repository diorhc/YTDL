/** "1:30", "01:02:03", "90" or "90s" → seconds; null when it isn't a time. */
export function parseTime(text: string): number | null {
  const s = text.trim().replace(/s$/i, "");
  if (!s) return null;
  if (!/^\d+(:\d{1,2}){0,2}(\.\d+)?$/.test(s)) return null;
  const parts = s.split(":").map(Number);
  if (parts.slice(1).some((p) => p >= 60)) return null;
  return parts.reduce((acc, p) => acc * 60 + p, 0);
}

/** Seconds → "m:ss" or "h:mm:ss". */
export function formatTime(total: number): string {
  const t = Math.max(0, Math.round(total));
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const sec = String(t % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** yt-dlp section for a range, or undefined when it covers the whole video. */
export function sectionFor(start: number, end: number, duration?: number): string | undefined {
  if (!(end > start)) return undefined;
  const whole = duration !== undefined && start <= 0 && end >= duration;
  return whole ? undefined : `${formatTime(start)}-${formatTime(end)}`;
}
