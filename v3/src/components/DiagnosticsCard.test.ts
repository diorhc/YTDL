import { describe, expect, it } from "vitest";
import { issueUrl } from "./DiagnosticsCard";

describe("issue report link", () => {
  it("puts the version and checks in a short pre-filled issue", () => {
    const url = issueUrl(
      [
        { id: "ytdlp", status: "ok", detail: "2026.11.23" },
        { id: "deno", status: "warn", detail: "not installed", hint: "deno" },
      ],
      "YTDL 3.2.0 diagnostics\n\nsecret log lines that must not be in the URL",
      "Paste the report here",
    );
    const u = new URL(url);
    expect(u.origin + u.pathname).toBe("https://github.com/diorhc/YTDL/issues/new");
    expect(u.searchParams.get("title")).toBe("[3.2.0] ");
    const body = u.searchParams.get("body") ?? "";
    expect(body).toContain("✅ ytdlp: 2026.11.23");
    expect(body).toContain("⚠️ deno: not installed");
    expect(body).toContain("Paste the report here");
    expect(body).not.toContain("secret log lines");
    expect(url.length).toBeLessThan(2000);
  });
});
