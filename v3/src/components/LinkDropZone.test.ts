import { describe, expect, it } from "vitest";
import { linkFromDrop } from "./LinkDropZone";

describe("linkFromDrop", () => {
  it("prefers the uri-list and skips its comments", () => {
    expect(
      linkFromDrop("# from browser\r\nhttps://youtu.be/dQw4w9WgXcQ", "Never Gonna"),
    ).toBe("https://youtu.be/dQw4w9WgXcQ");
  });

  it("finds a link inside dropped text", () => {
    expect(linkFromDrop("", "Watch this: https://vimeo.com/76979871 nice")).toBe(
      "https://vimeo.com/76979871",
    );
  });

  it("returns null without a web link", () => {
    expect(linkFromDrop("", "just words")).toBeNull();
    expect(linkFromDrop("file:///C:/video.mp4", "")).toBeNull();
  });
});
