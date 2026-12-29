// Tidy tree layout, pure: where every card goes, from the tree, the sibling
// order and the card sizes. Positions are rounded top-left canvas pixels.

import type { Pos } from "./protocol";
import { GAP } from "./layout";

export const ROW_GAP = 80; // between rows
export const TREE_GAP = 96; // between trees

/** One card, in list order (the order of last resort). `parent`: null for a root or a parent not on this canvas. */
export type TidyItem = { id: string; parent: string | null; w: number; h: number; position: Pos | null; createdAt: number | null };

export type Tidy = {
  at: Map<string, Pos>; // each card's top-left
  /**
   * For a child in its parent's second or a later line: where the strip left
   * free beside the lines is, from the parent's centre. Its connector runs
   * down there.
   */
  rail: Map<string, number>;
};

/**
 * `w`, `h`: the node's block, which holds its card and everything below it.
 * `lines`: its children, as many in each as fit in a row. `inner`: how wide
 * the lines are, with the strip for the rail.
 */
type Node = { item: TidyItem; index: number; parent: Node | null; kids: Node[]; lines: Node[][]; inner: number; w: number; h: number };

/** Saved position first (x, then y), then none; ties by creation (null first), then list order. */
function byOrder(a: Node, b: Node): number {
  const pa = a.item.position;
  const pb = b.item.position;
  if (pa && !pb) return -1;
  if (!pa && pb) return 1;
  if (pa && pb && (pa.x !== pb.x || pa.y !== pb.y)) return pa.x !== pb.x ? pa.x - pb.x : pa.y - pb.y;
  const ca = a.item.createdAt;
  const cb = b.item.createdAt;
  if (ca !== cb) return ca === null ? -1 : cb === null ? 1 : ca - cb;
  return a.index - b.index;
}

/** The effective parent of each node: null when absent, and one card of every loop cut loose. */
function link(nodes: Node[]): void {
  const byId = new Map(nodes.map((n) => [n.item.id, n]));
  for (const n of nodes) {
    const p = n.item.parent === null ? undefined : byId.get(n.item.parent);
    n.parent = p ?? null;
  }
  // Walk up from each card; a walk that meets itself has found a loop.
  const walk = new Map<Node, number>(); // node -> the walk that first saw it
  nodes.forEach((start, i) => {
    let n: Node | null = start;
    while (n && !walk.has(n)) {
      walk.set(n, i);
      n = n.parent;
    }
    if (n && walk.get(n) === i) {
      let first = n;
      for (let m = n.parent; m !== n && m; m = m.parent) if (m.index < first.index) first = m;
      first.parent = null;
    }
  });
}

const sum = (ns: number[]) => ns.reduce((a, b) => a + b, 0);
const heightOf = (line: Node[]) => line.reduce((h, k) => Math.max(h, k.h), 0);

/** Splits `kids` into lines and measures the block, whose children are measured already. */
function measure(n: Node, perRow: number): void {
  for (let i = 0; i < n.kids.length; i += perRow) n.lines.push(n.kids.slice(i, i + perRow));
  const widths = n.lines.map((line) => sum(line.map((k) => k.w)) + GAP * (line.length - 1));
  n.inner = widths.reduce((a, b) => Math.max(a, b), 0) + (n.lines.length > 1 ? GAP : 0);
  n.w = Math.max(n.item.w, n.inner);
  n.h = n.item.h + sum(n.lines.map((line) => ROW_GAP + heightOf(line)));
}

/**
 * Trees side by side, children below their parent: at most `perRow` next to
 * each other, further ones in a new line below everything of the line above.
 */
export function tidyLayout(items: TidyItem[], perRow = Infinity): Tidy {
  const nodes: Node[] = items.map((item, index) => ({ item, index, parent: null, kids: [], lines: [], inner: 0, w: 0, h: 0 }));
  link(nodes);
  const roots: Node[] = [];
  for (const n of nodes) (n.parent ? n.parent.kids : roots).push(n);
  roots.sort(byOrder);

  // Iterative, so that a deep chain cannot overflow the stack.
  const order: Node[] = []; // parents before children
  const stack = [...roots];
  while (stack.length > 0) {
    const n = stack.pop()!;
    n.kids.sort(byOrder);
    stack.push(...n.kids);
    order.push(n);
  }
  for (let i = order.length - 1; i >= 0; i--) measure(order[i], perRow);

  // Each block's top-left, parents before children.
  const block = new Map<Node, Pos>();
  let treeX = 0;
  for (const r of roots) {
    block.set(r, { x: treeX, y: 0 });
    treeX += r.w + TREE_GAP;
  }
  for (const n of order) {
    const b = block.get(n)!;
    let y = b.y + n.item.h;
    for (const line of n.lines) {
      y += ROW_GAP;
      let x = b.x + (n.w - n.inner) / 2 + (n.lines.length > 1 ? GAP : 0);
      for (const k of line) {
        block.set(k, { x, y });
        x += k.w + GAP;
      }
      y += heightOf(line);
    }
  }

  // Cards: children first, so that a parent can centre over its first line.
  const left = new Map<Node, number>(); // a card's left edge, before rounding
  const centre = (n: Node) => left.get(n)! + n.item.w / 2;
  for (let i = order.length - 1; i >= 0; i--) {
    const n = order[i];
    const start = block.get(n)!.x;
    const line = n.lines[0];
    const mid = line ? (centre(line[0]) + centre(line[line.length - 1])) / 2 : start + n.w / 2;
    left.set(n, Math.min(Math.max(mid - n.item.w / 2, start), start + n.w - n.item.w));
  }

  const at = new Map<string, Pos>();
  const rail = new Map<string, number>();
  for (const n of nodes) {
    const b = block.get(n)!;
    const x = Math.round(left.get(n)!);
    at.set(n.item.id, { x, y: Math.round(b.y) });
    const strip = Math.round(b.x + (n.w - n.inner) / 2 + GAP / 2);
    for (const k of n.lines.slice(1).flat()) rail.set(k.item.id, strip - (x + n.item.w / 2));
  }
  return { at, rail };
}
