/** Date buckets for the download history, newest first. */
export type HistoryGroup = "today" | "yesterday" | "week" | "month" | "older";

/** SQLite `datetime('now')` gives "YYYY-MM-DD HH:MM:SS" in UTC without a zone. */
export function parseDbDate(value: string): Date {
  const v = value.includes("T") ? value : value.replace(" ", "T");
  return new Date(/[zZ]|[+-]\d\d:?\d\d$/.test(v) ? v : `${v}Z`);
}

export function historyGroup(created: string, now = new Date()): HistoryGroup {
  const d = parseDbDate(created);
  if (Number.isNaN(d.getTime())) return "older";
  const startOfToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
  );
  const dayMs = 24 * 60 * 60 * 1000;
  const t = d.getTime();
  if (t >= startOfToday.getTime()) return "today";
  if (t >= startOfToday.getTime() - dayMs) return "yesterday";
  if (t >= startOfToday.getTime() - 6 * dayMs) return "week";
  if (t >= startOfToday.getTime() - 30 * dayMs) return "month";
  return "older";
}

export type HistoryRow<T> =
  | { kind: "header"; group: HistoryGroup; key: string }
  | { kind: "item"; item: T; key: string };

/**
 * Interleave group headers into an already newest-first list.
 * Items keep their order; a header is inserted whenever the bucket changes.
 */
export function withGroupHeaders<T extends { id: string; createdAt: string }>(
  items: T[],
  now = new Date(),
): HistoryRow<T>[] {
  const rows: HistoryRow<T>[] = [];
  let current: HistoryGroup | null = null;
  for (const item of items) {
    const g = historyGroup(item.createdAt, now);
    if (g !== current) {
      rows.push({ kind: "header", group: g, key: `h-${g}-${rows.length}` });
      current = g;
    }
    rows.push({ kind: "item", item, key: item.id });
  }
  return rows;
}
