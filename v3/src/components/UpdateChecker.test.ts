import { describe, expect, it } from "vitest";
import { shouldCheckNow } from "./UpdateChecker";

describe("shouldCheckNow", () => {
  const day = 24 * 60 * 60 * 1000;
  it("checks on first run and after a day", () => {
    expect(shouldCheckNow(Date.now(), null)).toBe(true);
    expect(shouldCheckNow(10 * day, String(8 * day))).toBe(true);
  });
  it("skips when checked less than a day ago", () => {
    expect(shouldCheckNow(10 * day, String(10 * day - 1000))).toBe(false);
  });
  it("treats a corrupted timestamp as never checked", () => {
    expect(shouldCheckNow(Date.now(), "garbage")).toBe(true);
  });
});
