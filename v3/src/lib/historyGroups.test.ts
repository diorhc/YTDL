import { describe, expect, it } from "vitest";
import { historyGroup, parseDbDate, withGroupHeaders } from "./historyGroups";

const now = new Date(2026, 11, 2, 15, 0, 0); // local time

describe("history grouping", () => {
  it("parses SQLite UTC timestamps", () => {
    expect(parseDbDate("2026-12-02 10:00:00").toISOString()).toBe(
      "2026-12-02T10:00:00.000Z",
    );
    expect(parseDbDate("2026-12-02T10:00:00Z").toISOString()).toBe(
      "2026-12-02T10:00:00.000Z",
    );
  });

  it("buckets by calendar day, not by 24h windows", () => {
    const iso = (d: Date) => d.toISOString();
    expect(historyGroup(iso(new Date(2026, 11, 2, 0, 5)), now)).toBe("today");
    expect(historyGroup(iso(new Date(2026, 11, 1, 23, 59)), now)).toBe(
      "yesterday",
    );
    expect(historyGroup(iso(new Date(2026, 10, 28, 12)), now)).toBe("week");
    expect(historyGroup(iso(new Date(2026, 10, 10, 12)), now)).toBe("month");
    expect(historyGroup(iso(new Date(2025, 0, 1)), now)).toBe("older");
    expect(historyGroup("not a date", now)).toBe("older");
  });

  it("inserts a header whenever the bucket changes", () => {
    const rows = withGroupHeaders(
      [
        { id: "a", createdAt: new Date(2026, 11, 2, 14).toISOString() },
        { id: "b", createdAt: new Date(2026, 11, 2, 9).toISOString() },
        { id: "c", createdAt: new Date(2026, 11, 1, 9).toISOString() },
      ],
      now,
    );
    expect(rows.map((r) => (r.kind === "header" ? r.group : r.key))).toEqual([
      "today",
      "a",
      "b",
      "yesterday",
      "c",
    ]);
  });
});
