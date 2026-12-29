import { describe, expect, it } from "vitest";
import { decide, fpsMeasurable, percentile, summarize, type EngineResult } from "./stress-stats";

const r = (engine: "ghostty" | "xterm", fps: number | null, median: number | null): EngineResult => ({
  engine,
  fps,
  fpsNote: fps === null ? "not measurable: window hidden, screen locked or frame rate throttled" : null,
  idleFps: fps === null ? 1 : 60,
  echo: median === null ? null : { median, p95: median * 2, mean: median, samples: 50, timeouts: 0 },
  loadKBps: 330,
  at: "2026-12-16T00:00:00Z",
});

describe("percentile / summarize", () => {
  it("median of an odd and an even count", () => {
    expect(percentile([5, 1, 3], 50)).toBe(3);
    expect(percentile([4, 1, 3, 2], 50)).toBe(2.5);
  });

  it("p95 is the nearest-rank value", () => {
    const xs = Array.from({ length: 50 }, (_, i) => i + 1); // 1..50
    expect(percentile(xs, 95)).toBe(48);
    expect(percentile([7], 95)).toBe(7);
  });

  it("summarize counts timeouts apart and leaves them out of the stats", () => {
    expect(summarize([1, null, 3, 2])).toEqual({ median: 2, p95: 3, mean: 2, samples: 3, timeouts: 1 });
    expect(summarize([null, null])).toBeNull();
  });
});

describe("fpsMeasurable", () => {
  it("needs a visible page whose idle frame rate is not throttled", () => {
    expect(fpsMeasurable({ visible: true, idleFps: 60 })).toBe(true);
    expect(fpsMeasurable({ visible: true, idleFps: 120 })).toBe(true);
    expect(fpsMeasurable({ visible: false, idleFps: 60 })).toBe(false);
    expect(fpsMeasurable({ visible: true, idleFps: 2 })).toBe(false);
  });
});

describe("decide (the brief's decision rule)", () => {
  it("switches to xterm.js when ghostty-web's median echo is more than twice xterm.js's and 2 ms or more slower", () => {
    expect(decide(r("ghostty", 60, 9), r("xterm", 60, 4)).default).toBe("xterm");
    expect(decide(r("ghostty", 60, 8), r("xterm", 60, 4)).default).toBe("ghostty");
    expect(decide(r("ghostty", 60, 2), r("xterm", 60, 0)).default).toBe("xterm");
    expect(decide(r("ghostty", 60, 3), r("xterm", 60, 1)).default).toBe("xterm");
  });

  it("doesn't switch on the clock's 1 ms steps", () => {
    // WebKit's clock ticks in whole milliseconds: 1 against 0 is noise.
    expect(decide(r("ghostty", 60, 1), r("xterm", 60, 0))).toMatchObject({ default: "ghostty", pending: false });
    expect(decide(r("ghostty", 60, 1.5), r("xterm", 60, 0))).toMatchObject({ default: "ghostty", pending: false });
    expect(decide(r("ghostty", 60, 2.5), r("xterm", 60, 1)).default).toBe("ghostty");
  });

  it("switches to xterm.js when ghostty-web is below 30 fps while xterm.js is at 50 or more", () => {
    expect(decide(r("ghostty", 29, 4), r("xterm", 50, 4)).default).toBe("xterm");
    expect(decide(r("ghostty", 29, 4), r("xterm", 49, 4)).default).toBe("ghostty");
    expect(decide(r("ghostty", 30, 4), r("xterm", 60, 4)).default).toBe("ghostty");
  });

  it("keeps ghostty-web and marks the frame-rate half pending when FPS wasn't measurable", () => {
    const d = decide(r("ghostty", null, 4), r("xterm", null, 4));
    expect(d.default).toBe("ghostty");
    expect(d.pending).toBe(true);
    // A latency verdict needs no FPS.
    expect(decide(r("ghostty", null, 10), r("xterm", null, 4))).toMatchObject({ default: "xterm", pending: false });
  });

  it("is pending without both engines' numbers", () => {
    expect(decide(r("ghostty", 60, 4), undefined)).toMatchObject({ default: "ghostty", pending: true });
  });
});
