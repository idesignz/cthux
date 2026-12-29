import { describe, expect, it } from "vitest";
import { ROOT_SPREAD, ROOT_WIDTH, TIP_WIDTH, rootOffset, tendril } from "./tendril";

type Pt = [number, number];
const from = { x: 362, y: 112 };
/** A child in the next row of a tidy tree: the ports stick out 7.5 px of the 80. */
const below = (x: number) => ({ x, y: from.y + 72.5 });

const points = (d: string): Pt[] => [...d.matchAll(/(-?[\d.]+),(-?[\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]);
/** The path's cubic (its last four points) at `t`. */
function bez(path: string, t: number): Pt {
  const [a, b, c, d] = points(path).slice(-4);
  const u = 1 - t;
  const at = (i: 0 | 1) => u ** 3 * a[i] + 3 * u * u * t * b[i] + 3 * u * t * t * c[i] + t ** 3 * d[i];
  return [at(0), at(1)];
}
/** The outline's two sides, both from the parent to the child. */
function sides(outline: string): [Pt[], Pt[]] {
  const p = points(outline);
  return [p.slice(0, p.length / 2), p.slice(p.length / 2).reverse()];
}
const last = <T>(a: T[]): T => a[a.length - 1];
const apart = (a: Pt, b: Pt) => Math.hypot(a[0] - b[0], a[1] - b[1]);

describe("tendril", () => {
  it("starts_and_ends_at_the_ports", () => {
    const p = points(tendril(from, below(110), null, -9).path);
    expect(p[0]).toEqual([353, 112]);
    expect(last(p)).toEqual([110, 184.5]);
  });

  it("tapers_from_9_to_2", () => {
    const { outline } = tendril(from, below(from.x), null, 0);
    expect(outline.endsWith("Z")).toBe(true);
    const [l, r] = sides(outline);
    const widths = l.map((p, i) => apart(p, r[i]));
    expect(widths[0]).toBeCloseTo(ROOT_WIDTH, 1);
    expect(last(widths)).toBeCloseTo(TIP_WIDTH, 1);
    expect([ROOT_WIDTH, TIP_WIDTH]).toEqual([9, 2]);
    for (let i = 1; i < widths.length; i++) expect(widths[i]).toBeLessThanOrEqual(widths[i - 1] + 0.05);
  });

  it("stays_in_the_gap_between_rows", () => {
    const to = below(1200);
    const { path } = tendril(from, to, null, 0);
    for (let i = 0; i <= 100; i++) {
      const y = bez(path, i / 100)[1];
      expect(y).toBeGreaterThanOrEqual(from.y - 1e-6);
      expect(y).toBeLessThanOrEqual(to.y + 1e-6);
    }
  });

  /** The middle of the outline, from the parent to the child. */
  const centreLine = (outline: string) => {
    const [l, r] = sides(outline);
    return l.map((p, i): Pt => [(p[0] + r[i][0]) / 2, (p[1] + r[i][1]) / 2]);
  };

  it("a_railed_line_stays_in_its_strip", () => {
    // As in tidy.test.ts: main at 284, the fourth child at (32, 384), the strip from 0 to 32.
    const at = { x: 394, y: 112 };
    const to = { x: 142, y: 384 };
    const { path, outline, label } = tendril(at, to, 16 - 394, -9);
    expect(points(path)[0]).toEqual([385, 112]);
    expect(last(points(path))).toEqual([142, 384]);
    const beside = centreLine(outline).filter(([, y]) => y > 192 && y < 304);
    expect(beside.length).toBeGreaterThan(2);
    for (const [x, y] of beside) expect(Math.abs(x - 16), `at ${y}`).toBeLessThan(11);
    expect(path).toContain("L16,");
    expect(label.y).toBeGreaterThan(304);
    expect(label.y).toBeLessThan(384);
  });

  it("a_railed_line_stays_whole_while_cards_slide", () => {
    for (let dy = -50; dy <= 300; dy += 10) {
      const t = tendril(from, { x: 110, y: from.y + dy }, -346, 0);
      expect(`${t.path} ${t.outline} ${JSON.stringify([t.suckers, t.label])}`, `${dy}`).not.toMatch(/NaN|Infinity|null/);
      if (dy <= 0) continue;
      const ys = points(t.path).map((p) => p[1]);
      expect(ys, `${dy}`).toEqual([...ys].sort((a, b) => a - b));
    }
  });

  it("siblings_never_cross", () => {
    const paths = Array.from({ length: 10 }, (_, i) => tendril(from, below(i * 252 - 700), null, rootOffset(i, 10)).path);
    for (let k = 0; k < 50; k++) {
      const xs = paths.map((p) => bez(p, k / 49)[0]);
      for (let i = 1; i < xs.length; i++) expect(xs[i], `child ${i} at ${k}/49`).toBeGreaterThan(xs[i - 1]);
    }
  });

  it("suckers_shrink_and_stop_half_way", () => {
    for (const x of [from.x, 110, 2000]) {
      const { suckers, path } = tendril(from, below(x), null, 0);
      expect(suckers.length).toBeGreaterThanOrEqual(2);
      expect(suckers.length).toBeLessThanOrEqual(12);
      for (let i = 1; i < suckers.length; i++) expect(suckers[i].r).toBeLessThan(suckers[i - 1].r);
      // Where each is on the line, by the nearest of many points.
      const line = Array.from({ length: 2001 }, (_, i) => bez(path, i / 2000));
      const upTo = [0];
      for (let i = 1; i < line.length; i++) upTo.push(upTo[i - 1] + apart(line[i], line[i - 1]));
      const share = suckers.map((s) => {
        const d = line.map((p) => apart(p, [s.x, s.y]));
        const i = d.indexOf(Math.min(...d));
        const at = upTo[i] / last(upTo);
        const half = (ROOT_WIDTH + (TIP_WIDTH - ROOT_WIDTH) * at ** 0.8) / 2;
        expect(d[i] + s.r, "inside the line").toBeLessThan(half);
        return at;
      });
      expect(Math.abs(last(share) - 0.5)).toBeLessThan(0.02);
    }
  });

  it("the_label_is_on_the_line_near_the_child", () => {
    const to = below(110);
    const { path, label } = tendril(from, to, null, -9);
    const [x, y] = bez(path, 0.85);
    expect(label.x).toBeCloseTo(x, 1);
    expect(label.y).toBeCloseTo(y, 1);
    expect(label.y).toBeGreaterThan(to.y - 30);
    expect(label.y).toBeLessThan(to.y);
  });

  it("bends_look_round", () => {
    // The outline is made of straight pieces: nowhere may one cut a corner of the curve by a visible amount.
    const off = ([x, y]: Pt, [ax, ay]: Pt, [bx, by]: Pt) => {
      const len2 = (bx - ax) ** 2 + (by - ay) ** 2;
      const f = len2 > 0 ? Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len2)) : 0;
      return Math.hypot(x - ax - f * (bx - ax), y - ay - f * (by - ay));
    };
    // Up to a child above, and to the side: the tightest bends there are.
    for (const to of [{ x: -106, y: -140 }, { x: 382, y: -260 }, { x: 762, y: 60 }]) {
      const { path, outline } = tendril(from, to, null, 0);
      const [l, r] = sides(outline);
      const mid = l.map((p, i): Pt => [(p[0] + r[i][0]) / 2, (p[1] + r[i][1]) / 2]);
      for (let k = 0; k <= 500; k++) {
        const p = bez(path, k / 500);
        const nearest = Math.min(...mid.slice(1).map((b, i) => off(p, mid[i], b)));
        expect(nearest, `${k}/500 of the way to ${to.x}, ${to.y}`).toBeLessThan(0.3);
      }
    }
  });

  it("the_outline_reaches_under_both_cards", () => {
    // The ports stick out: without this there is a gap between a card and its line.
    const to = below(110);
    const [l] = sides(tendril(from, to, null, 0).outline);
    expect(l[0][1]).toBeLessThanOrEqual(from.y - 5);
    expect(last(l)[1]).toBeGreaterThanOrEqual(to.y + 5);
  });

  it("any_position_gives_a_finite_shape", () => {
    const { x, y } = from;
    for (const to of [{ x, y }, { x, y: y + 1 }, { x: x + 300, y }, { x, y: y - 300 }, { x: x - 300, y: y - 300 }]) {
      for (const rail of [null, -346]) {
        const t = tendril(from, to, rail, 0);
        const where = `${to.x}, ${to.y}, rail ${rail}`;
        expect(`${t.path} ${t.outline} ${JSON.stringify([t.suckers, t.label])}`, where).not.toMatch(/NaN|Infinity|null/);
        expect(last(points(t.path)), where).toEqual([to.x, to.y]);
      }
    }
  });
});

describe("rootOffset", () => {
  it("roots_spread_over_96_px_at_most", () => {
    expect(rootOffset(0, 1)).toBe(0);
    expect([0, 1, 2].map((i) => rootOffset(i, 3))).toEqual([-9, 0, 9]);
    const many = Array.from({ length: 30 }, (_, i) => rootOffset(i, 30));
    expect(many[0]).toBeCloseTo(-ROOT_SPREAD / 2, 6);
    expect(last(many)).toBeCloseTo(48, 6);
    for (let i = 1; i < many.length; i++) expect(many[i]).toBeGreaterThan(many[i - 1]);
  });
});
