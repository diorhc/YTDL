import { describe, expect, it } from "vitest";
import { isDirectImage } from "./Thumbnail";

describe("isDirectImage", () => {
  it("loads YouTube covers directly", () => {
    expect(isDirectImage("https://i.ytimg.com/vi/x/hqdefault.jpg")).toBe(true);
    expect(isDirectImage("https://yt3.ggpht.com/a")).toBe(true);
  });

  it("sends every other site through the app", () => {
    expect(isDirectImage("https://scontent.cdninstagram.com/v/a.jpg")).toBe(false);
    expect(isDirectImage("https://ytimg.com.example.org/a.jpg")).toBe(false);
    expect(isDirectImage("http://i.ytimg.com/a.jpg")).toBe(false);
    expect(isDirectImage("")).toBe(false);
  });
});
