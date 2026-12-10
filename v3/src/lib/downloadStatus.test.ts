import { describe, expect, it } from "vitest";
import {
  canPause,
  isActiveStatus,
  isIndeterminateStatus,
  isRunningStatus,
} from "./downloadStatus";

describe("download statuses", () => {
  it("counts live, premiere and network waits as active", () => {
    for (const s of ["queued", "downloading", "merging", "recording", "waiting", "retrying"] as const) {
      expect(isActiveStatus(s)).toBe(true);
    }
    for (const s of ["paused", "completed", "error", "cancelled"] as const) {
      expect(isActiveStatus(s)).toBe(false);
    }
  });

  it("shows a progress row only while yt-dlp works", () => {
    expect(isRunningStatus("queued")).toBe(false);
    expect(isRunningStatus("recording")).toBe(true);
    expect(isRunningStatus("retrying")).toBe(true);
  });

  it("has no percentage for recordings and waits", () => {
    expect(isIndeterminateStatus("downloading")).toBe(false);
    expect(isIndeterminateStatus("recording")).toBe(true);
    expect(isIndeterminateStatus("waiting")).toBe(true);
  });

  it("lets waits and recordings be paused, not queued items", () => {
    expect(canPause("retrying")).toBe(true);
    expect(canPause("recording")).toBe(true);
    expect(canPause("queued")).toBe(false);
    expect(canPause("merging")).toBe(false);
  });
});
