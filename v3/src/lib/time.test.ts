import { describe, expect, it } from "vitest";
import { formatTime, parseTime, sectionFor } from "./time";
import { youtubeId } from "./links";

describe("time", () => {
  it("parses common forms", () => {
    expect(parseTime("1:30")).toBe(90);
    expect(parseTime("01:02:03")).toBe(3723);
    expect(parseTime("90s")).toBe(90);
    expect(parseTime(" 45 ")).toBe(45);
    expect(parseTime("1:75")).toBeNull();
    expect(parseTime("abc")).toBeNull();
    expect(parseTime("")).toBeNull();
  });

  it("formats seconds", () => {
    expect(formatTime(5)).toBe("0:05");
    expect(formatTime(90)).toBe("1:30");
    expect(formatTime(3723)).toBe("1:02:03");
  });

  it("gives a section only for a real part of the video", () => {
    expect(sectionFor(30, 90, 300)).toBe("0:30-1:30");
    expect(sectionFor(0, 300, 300)).toBeUndefined();
    expect(sectionFor(90, 30, 300)).toBeUndefined();
    expect(sectionFor(10, 20)).toBe("0:10-0:20");
  });

  it("finds YouTube ids", () => {
    expect(youtubeId("https://youtu.be/dQw4w9WgXcQ?t=3")).toBe("dQw4w9WgXcQ");
    expect(youtubeId("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=x")).toBe("dQw4w9WgXcQ");
    expect(youtubeId("https://youtube.com/shorts/dQw4w9WgXcQ")).toBe("dQw4w9WgXcQ");
    expect(youtubeId("https://vimeo.com/1")).toBeNull();
  });
});
