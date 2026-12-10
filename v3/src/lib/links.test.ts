import { describe, expect, it } from "vitest";
import { detectLinkKind, displayTitle, parseHttpUrl, shortLink } from "./links";

describe("detectLinkKind", () => {
  it("recognises plain videos", () => {
    expect(detectLinkKind("https://www.youtube.com/watch?v=abc")).toBe("video");
    expect(detectLinkKind("https://youtu.be/abc")).toBe("video");
    expect(detectLinkKind("https://vimeo.com/123")).toBe("video");
  });

  it("separates playlists from videos inside a playlist", () => {
    expect(detectLinkKind("https://www.youtube.com/playlist?list=PL123")).toBe(
      "playlist",
    );
    expect(
      detectLinkKind("https://www.youtube.com/watch?v=abc&list=PL123"),
    ).toBe("video_in_playlist");
    expect(detectLinkKind("https://youtu.be/abc?list=PL123")).toBe(
      "video_in_playlist",
    );
  });

  it("ignores auto-generated mixes", () => {
    expect(
      detectLinkKind("https://www.youtube.com/watch?v=abc&list=RDabc"),
    ).toBe("video");
  });

  it("rejects text that is not an http(s) link", () => {
    expect(detectLinkKind("hello world")).toBe("invalid");
    expect(detectLinkKind("file:///C:/x.mp4")).toBe("invalid");
    expect(detectLinkKind("https://localhost")).toBe("invalid");
    expect(parseHttpUrl("https://a.com/x y")).toBeNull();
  });

  it("shortens long links for display", () => {
    expect(shortLink("https://www.youtube.com/watch?v=abc")).toBe(
      "youtube.com/watch?v=abc",
    );
    expect(
      shortLink("https://example.com/" + "a".repeat(100), 20),
    ).toHaveLength(20);
  });
});

describe("displayTitle", () => {
  it("keeps real titles", () => {
    expect(displayTitle("Me at the zoo")).toEqual({
      title: "Me at the zoo",
      link: null,
    });
  });

  it("turns a raw URL into the site name", () => {
    const r = displayTitle("https://www.youtube.com/watch?v=jNQXAC9IVRw");
    expect(r.title).toBe("youtube.com");
    expect(r.link).toContain("youtube.com");
  });
});
