import { beforeEach, describe, expect, it, vi } from "vitest";
import { lastAutoSubs, planAutoSubs, rememberAutoSubs, takeAutoSubs } from "./autoSubs";

describe("subtitles after download", () => {
  beforeEach(() => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => store.get(k) ?? null,
      setItem: (k: string, v: string) => void store.set(k, v),
      removeItem: (k: string) => void store.delete(k),
      clear: () => store.clear(),
    });
  });

  it("runs each plan once", () => {
    planAutoSubs("d1", { lang: "ru", burn: true });
    planAutoSubs("d2", { lang: "", burn: false });
    expect(takeAutoSubs("d1")).toEqual({ lang: "ru", burn: true });
    expect(takeAutoSubs("d1")).toBeNull();
    expect(takeAutoSubs("d2")).toEqual({ lang: "", burn: false });
    expect(takeAutoSubs("missing")).toBeNull();
  });

  it("remembers the last choice", () => {
    expect(lastAutoSubs()).toEqual({ on: false, lang: "", burn: false });
    rememberAutoSubs({ on: true, lang: "de", burn: false });
    expect(lastAutoSubs()).toEqual({ on: true, lang: "de", burn: false });
  });

  it("survives broken storage", () => {
    localStorage.setItem("ytdl.autoSubs", "{not json");
    expect(takeAutoSubs("d1")).toBeNull();
    planAutoSubs("d3", { lang: "es", burn: false });
    expect(takeAutoSubs("d3")).toEqual({ lang: "es", burn: false });
  });
});
