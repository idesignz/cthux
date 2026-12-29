// Canvas geometry, pure. Positions are top-left, in canvas pixels.

import type { Pos } from "./protocol";

export const CARD = { w: 220, h: 112 };
/** An open terminal's smallest size. */
export const LIVE = { w: 720, h: 460 };
export const GAP = 32;
/** How much of the canvas an open terminal takes: the edges of its neighbours stay visible. */
const LIVE_SHARE = 0.8;

export type Size = { w: number; h: number };

/** The size of every open terminal on a canvas of that size. */
export function liveSize(canvas: Size): Size {
  return { w: Math.max(LIVE.w, Math.round(canvas.w * LIVE_SHARE)), h: Math.max(LIVE.h, Math.round(canvas.h * LIVE_SHARE)) };
}

export type Rect = { id: string; x: number; y: number; w: number; h: number };
type Pt = { x: number; y: number };

const overlaps = (a: Rect, b: Rect, margin = 0) =>
  a.x < b.x + b.w + margin && a.x + a.w + margin > b.x && a.y < b.y + b.h + margin && a.y + a.h + margin > b.y;

const byId = (a: Rect, b: Rect) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

/**
 * Moves rects that overlap the grown one (and, in turn, those the moved ones
 * now overlap) right (or down, when that shift is under half the right one) to clear it by GAP.
 * Returns only the moved ids. Deterministic (ids are processed in sorted
 * order) and bounded, so it ends for any input.
 */
export function makeRoom(rects: Rect[], grownId: string): Map<string, Pt> {
  const cur = new Map<string, Rect>();
  for (const r of [...rects].sort(byId)) cur.set(r.id, { ...r });
  const moved = new Map<string, Pt>();
  const grown = cur.get(grownId);
  if (!grown) return moved;
  const ids = [...cur.keys()];
  const queue = [grownId];
  let budget = 100 + ids.length * ids.length * 4;
  while (queue.length > 0 && budget-- > 0) {
    const p = cur.get(queue.shift()!)!;
    for (const id of ids) {
      if (id === grownId || id === p.id) continue;
      const q = cur.get(id)!;
      if (!overlaps(p, q)) continue;
      const right = p.x + p.w + GAP - q.x;
      const down = p.y + p.h + GAP - q.y;
      // Right is the canvas's reading direction: down only when it is far cheaper.
      // For a terminal, judged at its smallest size: a card goes the same way in every window.
      const [wider, taller] = [Math.max(0, p.w - LIVE.w), Math.max(0, p.h - LIVE.h)];
      if ((down - taller) * 2 > right - wider) q.x += right;
      else q.y += down;
      moved.set(id, { x: q.x, y: q.y });
      queue.push(id);
    }
  }
  return moved;
}

/** Shown positions of cards at their homes once `open` terminals (in the order opened) have made room. */
export function roomFor(homes: ReadonlyMap<string, Pos>, open: Iterable<string>, size: Size = LIVE): Map<string, Pos> {
  const rects = new Map<string, Rect>();
  for (const [id, p] of homes) rects.set(id, { id, ...p, ...CARD });
  for (const id of open) {
    const r = rects.get(id);
    if (!r) continue;
    Object.assign(r, size);
    // A pushed card can push another one onto the terminal, which makeRoom
    // doesn't look at again: repeat until nothing is left under it. Cards only
    // move right or down, so one that has cleared the terminal stays clear:
    // one pass per card is enough.
    for (let pass = 0; pass < rects.size; pass++) {
      const moves = makeRoom([...rects.values()], id);
      if (moves.size === 0) break;
      for (const [moved, p] of moves) Object.assign(rects.get(moved)!, p);
    }
  }
  return new Map([...rects].map(([id, r]) => [id, { x: r.x, y: r.y }]));
}

/** Below the parent, or right of the last sibling when there already are children. */
export function childPosition(parent: Rect, siblings: Rect[]): Pt {
  const y = parent.y + parent.h + GAP;
  if (siblings.length === 0) return { x: parent.x, y };
  return { x: Math.max(...siblings.map((s) => s.x + s.w)) + GAP, y };
}

/** The free CARD slot nearest to `center` (the slot's center), on a grid of card + GAP. */
export function rootPosition(center: Pt, rects: Rect[]): Pt {
  const sx = CARD.w + GAP;
  const sy = CARD.h + GAP;
  const ox = Math.round(center.x - CARD.w / 2);
  const oy = Math.round(center.y - CARD.h / 2);
  const rings = rects.length + 1;
  let best: Pt | null = null;
  let bestD = Infinity;
  for (let dy = -rings; dy <= rings; dy++) {
    for (let dx = -rings; dx <= rings; dx++) {
      const c = { x: ox + dx * sx, y: oy + dy * sy };
      const slot: Rect = { id: "", ...c, ...CARD };
      if (rects.some((r) => overlaps(slot, r))) continue;
      const d = dx * dx + dy * dy;
      if (d < bestD || (d === bestD && best && (c.y < best.y || (c.y === best.y && c.x < best.x)))) {
        best = c;
        bestD = d;
      }
    }
  }
  return best ?? { x: ox + (rings + 1) * sx, y: oy };
}
