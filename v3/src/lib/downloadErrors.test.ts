import { describe, expect, it } from "vitest";
import { getErrorHint, normalizeErrorCode } from "./downloadErrors";
import en from "@/locales/en.json";
import ru from "@/locales/ru.json";

describe("download error hints", () => {
  it("falls back to unknown for missing or future codes", () => {
    expect(normalizeErrorCode(undefined)).toBe("unknown");
    expect(normalizeErrorCode("")).toBe("unknown");
    expect(normalizeErrorCode("something_new")).toBe("unknown");
  });

  it("offers a fix for actionable errors", () => {
    expect(getErrorHint("extractor_outdated").action).toBe("update_ytdlp");
    expect(getErrorHint("auth_required").action).toBe("sign_in");
    expect(getErrorHint("cookies_locked").action).toBe("retry_same");
    expect(getErrorHint("cookies_unreadable").action).toBe("sign_in");
    expect(getErrorHint("ffmpeg_missing").action).toBe("install_ffmpeg");
    expect(getErrorHint("format_unavailable").action).toBe("retry");
    expect(getErrorHint("geo_blocked").action).toBeUndefined();
  });

  it("has translations for every hint and action in both languages", () => {
    const codes = [
      "ytdlp_missing",
      "ffmpeg_missing",
      "disk",
      "rate_limited",
      "auth_required",
      "geo_blocked",
      "format_unavailable",
      "unsupported_url",
      "extractor_outdated",
      "unavailable",
      "network",
      "unknown",
    ];
    for (const locale of [en, ru] as Array<Record<string, unknown>>) {
      const block = locale.downloadErrors as Record<string, string>;
      for (const code of codes) {
        const hint = getErrorHint(code);
        const msgKey = hint.messageKey.split(".")[1];
        expect(block, `${code} message`).toHaveProperty(msgKey);
        if (hint.actionKey) {
          expect(block, `${code} action`).toHaveProperty(
            hint.actionKey.split(".")[1],
          );
        }
      }
    }
  });
});
