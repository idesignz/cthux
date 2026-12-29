// The shape of a line from a parent to a child, pure: a tentacle that leaves
// the parent's bottom port thick, tapers to the child's top, and carries
// suckers along its first half.

import type { EdgeShape } from "./edgePath";
import type { Pos } from "./protocol";
import { ROW_GAP } from "./tidy";

export const ROOT_WIDTH = 9;
export const TIP_WIDTH = 2;
/** The roots of all children together are at most this wide (a card is 220). */
export const ROOT_SPREAD = 96;

/** `path`: the centre line, for the pulse and clicks. `outline`: the closed shape to fill. */
export type Tendril = EdgeShape & { outline: string; suckers: { x: number; y: number; r: number }[] };

const STEPS = 48;
/** How far the shape goes on under the cards at both ends: the ports it runs between stick out of them. */
const UNDER = 6;
/** Shares of the length where the suckers begin and end, and the length for each. */
const SUCKERS = { from: 0.08, to: 0.5, every: 32 };
/** The gap between two rows, as far as it lies between the ports, which stick out of their cards. */
const GAP_BETWEEN_PORTS = ROW_GAP - 8;
/** Where on the (last) curve the message count sits: near the child, above its card. */
const LABEL_AT = 0.85;

type Cubic = [Pos, Pos, Pos, Pos];
/** A point of the centre line, the unit normal there, and its share of the length. */
type Sample = { x: number; y: number; nx: number; ny: number; s: number };

const fmt = (n: number) => String(Math.round(n * 100) / 100);
const pt = (p: Pos) => `${fmt(p.x)},${fmt(p.y)}`;
const widthAt = (s: number) => ROOT_WIDTH + (TIP_WIDTH - ROOT_WIDTH) * s ** 0.8;

function cubicAt([a, b, c, d]: Cubic, t: number): Pos {
  const u = 1 - t;
  const at = (k: "x" | "y") => u * u * u * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t * t * t * d[k];
  return { x: at("x"), y: at("y") };
}

function tangentAt([a, b, c, d]: Cubic, t: number): Pos {
  const u = 1 - t;
  const at = (k: "x" | "y") => u * u * (b[k] - a[k]) + 2 * u * t * (c[k] - b[k]) + t * t * (d[k] - c[k]);
  return { x: at("x"), y: at("y") };
}

function sample(curves: Cubic[]): Sample[] {
  const out: Sample[] = [];
  const add = (p: Pos, along: Pos) => {
    const last: Sample | undefined = out[out.length - 1];
    const len = Math.hypot(along.x, along.y);
    // Where the curve stands still it keeps its direction.
    const [nx, ny] = len > 1e-9 ? [-along.y / len, along.x / len] : last ? [last.nx, last.ny] : [1, 0];
    out.push({ ...p, nx, ny, s: last ? last.s + Math.hypot(p.x - last.x, p.y - last.y) : 0 });
  };
  curves.forEach((curve, c) => {
    // Each goes on where the one before ended.
    for (let i = c === 0 ? 0 : 1; i <= STEPS; i++) {
      // Closer together near the ends, where the bends are.
      const t = (1 - Math.cos((Math.PI * i) / STEPS)) / 2;
      add(cubicAt(curve, t), tangentAt(curve, t));
    }
  });
  const length = out[out.length - 1].s;
  for (const p of out) p.s = length > 0 ? p.s / length : 0;
  return out;
}

/** The point at share `s` of the length, between the samples around it. */
function along(samples: Sample[], s: number): Sample {
  const i = Math.max(1, samples.findIndex((p) => p.s >= s));
  const [a, b] = [samples[i - 1], samples[i]];
  const f = b.s > a.s ? (s - a.s) / (b.s - a.s) : 0;
  const mix = (k: keyof Sample) => a[k] + (b[k] - a[k]) * f;
  return { x: mix("x"), y: mix("y"), nx: mix("nx"), ny: mix("ny"), s };
}

/** Straight down out of the parent and into the child, with a bend between. */
function direct(from: Pos, to: Pos): Cubic {
  const h = to.y - from.y;
  const k = h > 0 ? Math.min(h, Math.max(0.62 * h, 32)) : Math.max(32, 0.3 * -h);
  // Up to a child right above: out beside the cards, not back onto itself.
  const aside = h <= 0 && Math.abs(to.x - from.x) < 40 ? 60 : 0;
  return [from, { x: from.x + aside, y: from.y + k }, { x: to.x + aside, y: to.y - k }, to];
}

/** Between two points, vertical at both. */
function bend(from: Pos, to: Pos): Cubic {
  const y = (from.y + to.y) / 2;
  return [from, { x: from.x, y }, { x: to.x, y }, to];
}

/**
 * Over to the strip beside the rows in the gap below the parent, down there,
 * and over to the child in the gap above it. While cards slide, the child may
 * not be that far down yet: then both gaps are what there is between the two.
 */
function railed(from: Pos, to: Pos, x: number): Cubic[] {
  let top = from.y + GAP_BETWEEN_PORTS;
  let bottom = to.y - GAP_BETWEEN_PORTS;
  if (top > bottom) top = bottom = (from.y + to.y) / 2;
  return [bend(from, { x, y: top }), bend({ x, y: top }, { x, y: bottom }), bend({ x, y: bottom }, to)];
}

/**
 * From a parent's bottom centre, `root` px aside, to a child's top centre.
 * `rail`: for a child in a further row, where from the parent's centre the
 * strip is that the line runs down in, so that it crosses no card.
 */
export function tendril(from: Pos, to: Pos, rail: number | null, root: number): Tendril {
  const start = { x: from.x + root, y: from.y };
  const curves = rail === null ? [direct(start, to)] : railed(start, to, from.x + rail);
  const path = `M${pt(start)}${curves
    .map(([a, b, c, d]) => (a.x === d.x && a.x === b.x && b.x === c.x && rail !== null ? ` L${pt(d)}` : ` C${pt(b)} ${pt(c)} ${pt(d)}`))
    .join("")}`;

  const samples = sample(curves);
  // On under the cards: up at the parent, down at the child.
  const first = samples[0];
  const end = samples[samples.length - 1];
  const shown = [{ ...first, y: first.y - UNDER, nx: -1, ny: 0 }, ...samples, { ...end, y: end.y + UNDER, nx: -1, ny: 0 }];
  const side = (dir: 1 | -1) =>
    shown.map(({ x, y, nx, ny, s }) => pt({ x: x + (dir * nx * widthAt(s)) / 2, y: y + (dir * ny * widthAt(s)) / 2 }));
  const outline = `M${[...side(1), ...side(-1).reverse()].join(" L")}Z`;

  const length = samples.slice(1).reduce((sum, p, i) => sum + Math.hypot(p.x - samples[i].x, p.y - samples[i].y), 0);
  const count = Math.min(12, Math.max(2, Math.floor(length / SUCKERS.every)));
  // The lower side: a line to the left has it on its left normal.
  const under = (rail === null ? to.x : from.x + rail) < start.x ? -1 : 1;
  const suckers = Array.from({ length: count }, (_, i) => {
    const p = along(samples, SUCKERS.from + ((SUCKERS.to - SUCKERS.from) * i) / (count - 1));
    const w = widthAt(p.s);
    return { x: p.x + under * p.nx * w * 0.16, y: p.y + under * p.ny * w * 0.16, r: w * 0.24 };
  });
  return { path, label: cubicAt(curves[curves.length - 1], LABEL_AT), outline, suckers };
}

/** Offset of child `i` of `n`, in left-to-right order: side by side, closer when there are many. */
export function rootOffset(i: number, n: number): number {
  return n < 2 ? 0 : (i - (n - 1) / 2) * Math.min(ROOT_WIDTH, ROOT_SPREAD / (n - 1));
}
