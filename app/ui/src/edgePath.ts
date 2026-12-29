// Edge geometry, pure: the faint lines. The connectors themselves are in tendril.ts.

import { getBezierPath, Position } from "@xyflow/react";
import type { Pos } from "./protocol";

export const ARC_DIP = 40;

export type EdgeShape = { path: string; label: Pos };
type Box = { x: number; y: number; w: number; h: number };

const fmt = (n: number) => String(n);

/** A faint line between two cards: below them when their vertical ranges overlap, else React Flow's bezier. */
export function faintPath(a: Box, b: Box): EdgeShape {
  const start = { x: a.x + a.w / 2, y: a.y + a.h };
  const end = { x: b.x + b.w / 2, y: b.y + b.h };
  if (!(a.y < b.y + b.h && b.y < a.y + a.h)) {
    const [path, x, y] = getBezierPath({
      sourceX: start.x,
      sourceY: start.y,
      targetX: b.x + b.w / 2,
      targetY: b.y,
      sourcePosition: Position.Bottom,
      targetPosition: Position.Top,
    });
    return { path, label: { x, y } };
  }
  const lowest = Math.max(start.y, end.y) + ARC_DIP;
  const { t, c } = arcTo(lowest - start.y, lowest - end.y);
  const u = 1 - t;
  const x = u * u * (1 + 2 * t) * start.x + t * t * (1 + 2 * u) * end.x;
  const y = fmt(lowest + c);
  const path = `M${fmt(start.x)},${fmt(start.y)} C${fmt(start.x)},${y} ${fmt(end.x)},${y} ${fmt(end.x)},${fmt(end.y)}`;
  return { path, label: { x, y: lowest } };
}

/**
 * The cubic whose lowest point is `a` below its start and `b` below its end
 * (both > 0), with its two control points at one height: where that point is
 * (`t`), and how far below it the control points are (`c`).
 *
 * With u = 1 - t, the curve is a·u³ + b·t³ - 3tu·c above that height, so the
 * smallest c that reaches it is the minimum of (a·u²/t + b·t²/u) / 3. For
 * s = t/u and k = a/b, that is at s⁴ + 2s³ - 2ks - k = 0, a quartic with one
 * positive root and, by Ferrari's method, a short closed form.
 */
function arcTo(a: number, b: number): { t: number; c: number } {
  const k = Math.max(a, b) / Math.min(a, b);
  const m = (1 + Math.cbrt(4 * k * (k - 1))) / 2;
  const w = Math.sqrt(2 * m);
  const s = (w + Math.sqrt(3 - 2 * m + (2 * (2 * k - 1)) / w) - 1) / 2;
  // The lowest point is nearer the lower end: solved for a ≥ b, else mirrored.
  const t = a >= b ? s / (1 + s) : 1 / (1 + s);
  const u = 1 - t;
  return { t, c: ((a * u * u) / t + (b * t * t) / u) / 3 };
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** `14:03` for a time today (local), else `22 Dec`. */
export function labelTime(at: number, now: number): string {
  const d = new Date(at);
  const n = new Date(now);
  if (d.getFullYear() === n.getFullYear() && d.getMonth() === n.getMonth() && d.getDate() === n.getDate()) {
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }
  return `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}
