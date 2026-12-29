import { getBezierPath, Position } from "@xyflow/react";
import { describe, expect, it } from "vitest";
import { ARC_DIP, faintPath, labelTime } from "./edgePath";

/** Every number pair in a path made of M, L and C commands (absolute). */
function points(d: string): [number, number][] {
  const n = (d.match(/-?\d+(\.\d+)?/g) ?? []).map(Number);
  const out: [number, number][] = [];
  for (let i = 0; i + 1 < n.length; i += 2) out.push([n[i], n[i + 1]]);
  return out;
}

describe("faintPath", () => {
  const card = (x: number, y: number) => ({ x, y, w: 220, h: 112 });
  it("faint_lines_dip_below_a_row", () => {
    const s = faintPath(card(0, 192), card(252, 192));
    const p = points(s.path);
    expect(p[0]).toEqual([110, 304]);
    expect(p.slice(-1)[0]).toEqual([362, 304]);
    // Cubic: lowest point at t = 0.5 from the control points.
    const [[, y0], [, y1], [, y2], [, y3]] = p;
    expect((y0 + 3 * y1 + 3 * y2 + y3) / 8).toBeCloseTo(304 + ARC_DIP, 6);
    expect(s.label.y).toBeCloseTo(344, 6);
    expect(s.label.x).toBeCloseTo(236, 6);
  });

  it("dips_below_the_lower_of_two_different_bottoms", () => {
    const s = faintPath(card(0, 100), { x: 300, y: 100, w: 720, h: 460 });
    expect(s.label.y).toBeCloseTo(560 + ARC_DIP, 4);
  });

  it("dips_just_as_far_between_any_two_heights", () => {
    // Overlapping vertical ranges with bottoms up to 459 px apart, either way round.
    for (const [ha, hb] of [[112, 112], [112, 113], [113, 112], [112, 193], [112, 460], [460, 112], [460, 1]]) {
      const s = faintPath({ x: 0, y: 0, w: 220, h: ha }, { x: 900, y: 0, w: 220, h: hb });
      const [p0, p1, p2, p3] = points(s.path);
      const at = (i: 0 | 1, t: number) => (1 - t) ** 3 * p0[i] + 3 * (1 - t) ** 2 * t * p1[i] + 3 * (1 - t) * t ** 2 * p2[i] + t ** 3 * p3[i];
      const ts = Array.from({ length: 10_001 }, (_, i) => i / 10_000);
      const lowest = ts.reduce((a, b) => (at(1, b) > at(1, a) ? b : a));
      expect(at(1, lowest), `${ha}, ${hb}`).toBeCloseTo(Math.max(ha, hb) + ARC_DIP, 4);
      // The label sits at that lowest point.
      expect(s.label.y).toBeCloseTo(Math.max(ha, hb) + ARC_DIP, 6);
      expect(Math.abs(s.label.x - at(0, lowest))).toBeLessThan(0.5);
    }
  });

  it("cards_in_different_rows_use_a_bezier", () => {
    const s = faintPath(card(0, 0), card(0, 300));
    const [d, x, y] = getBezierPath({
      sourceX: 110, sourceY: 112, targetX: 110, targetY: 300,
      sourcePosition: Position.Bottom, targetPosition: Position.Top,
    });
    expect(s).toEqual({ path: d, label: { x, y } });
  });
});

describe("labelTime", () => {
  const at = (d: number, h: number, m: number) => new Date(2026, 11, d, h, m).getTime();
  it("label_time_is_a_clock_today_and_a_date_before", () => {
    const now = at(23, 15, 0);
    expect(labelTime(at(23, 14, 3), now)).toBe("14:03");
    expect(labelTime(at(22, 23, 59), now)).toBe("22 Dec");
  });
});
