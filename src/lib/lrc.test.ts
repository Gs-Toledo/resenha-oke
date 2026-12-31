import { describe, expect, it } from "vitest";
import { findActiveLyricIndex, formatTime } from "./lrc";

describe("lrc helpers", () => {
  const sample = [
    { timeSec: 10.0, text: "Primeira linha" },
    { timeSec: 20.0, text: "Segunda linha" },
    { timeSec: 30.0, text: "Terceira linha" },
  ];

  it("finds active line index with positive and negative offset", () => {
    expect(findActiveLyricIndex(sample, 5.0, 0)).toBe(-1);
    expect(findActiveLyricIndex(sample, 10.0, 0)).toBe(0);
    expect(findActiveLyricIndex(sample, 19.6, 0.5)).toBe(1);
    expect(findActiveLyricIndex(sample, 19.6, -0.5)).toBe(0);
    expect(findActiveLyricIndex(sample, 45.0, 0)).toBe(2);
  });

  it("handles empty lyrics array safely", () => {
    expect(findActiveLyricIndex([], 12.0, 0)).toBe(-1);
  });

  it("formats negative, zero, null, and multi-minute durations", () => {
    expect(formatTime(0)).toBe("00:00");
    expect(formatTime(84.9)).toBe("01:24");
    expect(formatTime(-3)).toBe("00:00");
    expect(formatTime(null)).toBe("--:--");
  });
});
