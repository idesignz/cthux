// How cards and the view move, pure. Positions are canvas pixels; a point p
// of the canvas is on screen at p × zoom + the viewport's x and y.

import { getViewportForBounds, type Viewport } from "@xyflow/react";
import type { Rect } from "./layout";
import type { Pos } from "./protocol";

export const SLIDE_MS = 200;
/** The canvas's smallest zoom. */
export const MIN_ZOOM = 0.1;
/** The whole tree in view: with room around it (React Flow reads a plain number as pixels), and never above 1:1, where a terminal's text blurs. */
export const FIT_OPTIONS = { padding: "15%", maxZoom: 1 } as const;
/** Screen pixels between a card brought into view and the view's edge. */
const MARGIN = 24;

/** `t` (0..1) of the way from `a` to `b`, fast at first; exactly `a` at 0 and `b` at 1. */
const ease = (a: number, b: number, t: number) => (t >= 1 ? b : a + (b - a) * (1 - (1 - t) ** 3));

/** Positions `t` (0..1, eased out) of the way from `from` to `to`. Ids missing from `from` are at `to`. */
export function slideAt(from: ReadonlyMap<string, Pos>, to: ReadonlyMap<string, Pos>, t: number): Map<string, Pos> {
  return new Map(
    [...to].map(([id, b]) => {
      const a = from.get(id) ?? b;
      return [id, { x: ease(a.x, b.x, t), y: ease(a.y, b.y, t) }];
    }),
  );
}

/**
 * The view, eased like `slideAt`. Towards `keepInPlace(from, was, is)`, a
 * card sliding from `was` to `is` therefore holds its place all the way.
 */
export function viewAt(from: Viewport, to: Viewport, t: number): Viewport {
  return { x: ease(from.x, to.x, t), y: ease(from.y, to.y, t), zoom: ease(from.zoom, to.zoom, t) };
}

/** The viewport that keeps a point that moved from `was` to `is` at the same place on screen. */
export function keepInPlace(v: Viewport, was: Pos, is: Pos): Viewport {
  return { ...v, x: v.x + (was.x - is.x) * v.zoom, y: v.y + (was.y - is.y) * v.zoom };
}

/** The smallest pan that brings `r` (canvas px) into a `view` of that size with a 24 px margin; `r` larger than the view aligns its top left. */
export function panIntoView(v: Viewport, r: Rect, view: { w: number; h: number }): Viewport {
  const shift = (start: number, size: number, room: number) =>
    start < MARGIN || size > room - 2 * MARGIN ? MARGIN - start : Math.min(0, room - MARGIN - (start + size));
  return {
    ...v,
    x: v.x + shift(r.x * v.zoom + v.x, r.w * v.zoom, view.w),
    y: v.y + shift(r.y * v.zoom + v.y, r.h * v.zoom, view.h),
  };
}

/** All of `rects` in view, 15 % padding, at most 1:1 (what fitView does). */
export function fitViewport(rects: Rect[], view: { w: number; h: number }): Viewport {
  const x = Math.min(...rects.map((r) => r.x));
  const y = Math.min(...rects.map((r) => r.y));
  const width = Math.max(...rects.map((r) => r.x + r.w)) - x;
  const height = Math.max(...rects.map((r) => r.y + r.h)) - y;
  return getViewportForBounds({ x, y, width, height }, view.w, view.h, MIN_ZOOM, FIT_OPTIONS.maxZoom, FIT_OPTIONS.padding);
}

/** `r` in the middle of the view, at 1:1. */
export function centredOn(r: Rect, view: { w: number; h: number }): Viewport {
  return { x: view.w / 2 - (r.x + r.w / 2), y: view.h / 2 - (r.y + r.h / 2), zoom: 1 };
}
