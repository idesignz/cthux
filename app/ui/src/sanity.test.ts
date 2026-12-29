import { describe, expect, it } from "vitest";
import { sanity } from "./sanity";
import type { WaitingRow } from "./waiting";

const NOW = 1_800_000_000_000;
const MIN = 60_000;
const row = (minutes: number | null, dim: WaitingRow["dim"] = null) => ({ since: minutes === null ? 0 : NOW - minutes * MIN, dim }) as WaitingRow;
const switches = (n: number, minutesAgo = 1) => Array.from({ length: n }, () => NOW - minutesAgo * MIN);

describe("sanity", () => {
  it("is full with nothing on you", () => {
    expect(sanity([], [], NOW)).toEqual({ points: 100, word: "calm", reasons: [] });
  });

  it("falls by what waits, how long, and the switches", () => {
    const rows = [row(42), row(3), row(1)];
    expect(sanity(rows, switches(9), NOW)).toEqual({ points: 37, word: "slipping", reasons: ["3 waiting", "oldest 42m", "9 switches"] });
    expect(sanity([], switches(9), NOW)).toEqual({ points: 88, word: "calm", reasons: ["9 switches"] });
  });

  it("each has a limit, and all together empty it", () => {
    const many = Array.from({ length: 20 }, () => row(1));
    expect(sanity(many, [], NOW).points).toBe(50);
    expect(sanity([row(5000)], [], NOW).points).toBe(65);
    expect(sanity([], switches(200), NOW).points).toBe(75);
    expect(sanity([...many, row(5000)], switches(200), NOW).points).toBe(0);
  });

  it("counts only what waits now, and only switches of the last 30 minutes", () => {
    expect(sanity([row(60, "replied"), row(60, "writing")], [...switches(5), ...switches(50, 31)], NOW)).toEqual({ points: 100, word: "calm", reasons: [] });
  });

  it("takes an unknown time, or one ahead of the clock, as no time", () => {
    expect(sanity([row(null)], [], NOW).points).toBe(90);
    expect(sanity([row(-10)], [], NOW).points).toBe(90);
    expect(sanity([row(null), row(20)], [], NOW).points).toBe(70);
  });

  it("changes its word at 70 and at 40", () => {
    const word = (points: number, rows: WaitingRow[], n = 0) => {
      const s = sanity(rows, switches(n), NOW);
      expect(s.points).toBe(points);
      return s.word;
    };
    const waits = (n: number, oldest = 0) => Array.from({ length: n }, () => row(oldest));
    expect(word(70, waits(3))).toBe("calm");
    expect(word(69, waits(3, 2))).toBe("strained");
    expect(word(40, waits(5, 20))).toBe("strained");
    expect(word(39, waits(5, 22))).toBe("slipping");
  });
});
