// The sessions of a workspace as the rows of a tree, pure.

import type { SessionInfo } from "./protocol";
import { sessionsIn } from "./workspaces";

export type SessionRow = { session: SessionInfo; depth: number };

/**
 * For each row, by the depths they are drawn at, whether the line at each level
 * from 1 to its own runs on into the rows below.
 */
export function treeLines(depths: number[]): boolean[][] {
  const rows: boolean[][] = [];
  let below: boolean[] = [];
  // From the bottom up: only the rows below tell whether a line runs on.
  for (const depth of [...depths].reverse()) {
    const row = Array.from({ length: depth }, (_, i) => below[i] ?? false);
    rows.push(row);
    below = row.map((on, i) => on || i === depth - 1);
  }
  return rows.reverse();
}

/**
 * Parents before their children, siblings oldest first, so that no row moves
 * when a card does. A session whose parent isn't in the workspace is a root;
 * so is the first of a loop.
 */
export function sessionRows(sessions: SessionInfo[], workspace: string): SessionRow[] {
  const here = sessionsIn(sessions, workspace);
  const ids = new Set(here.map((s) => s.id));
  const kids = new Map<string | null, SessionInfo[]>();
  // sort() is stable: ties stay in list order.
  for (const s of [...here].sort((a, b) => (a.created_at ?? -Infinity) - (b.created_at ?? -Infinity) || 0)) {
    const parent = s.parent !== null && ids.has(s.parent) ? s.parent : null;
    kids.set(parent, [...(kids.get(parent) ?? []), s]);
  }

  const rows: SessionRow[] = [];
  const seen = new Set<string>();
  // Iterative, so that a deep chain cannot overflow the stack.
  const walk = (root: SessionInfo) => {
    const stack: SessionRow[] = [{ session: root, depth: 0 }];
    while (stack.length > 0) {
      const r = stack.pop()!;
      if (seen.has(r.session.id)) continue;
      seen.add(r.session.id);
      rows.push(r);
      for (const k of [...(kids.get(r.session.id) ?? [])].reverse()) stack.push({ session: k, depth: r.depth + 1 });
    }
  };
  for (const root of kids.get(null) ?? []) walk(root);
  const byId = new Map(here.map((x) => [x.id, x]));
  // Whoever is left hangs on a loop: go up to one that is on it.
  for (const s of here) {
    if (seen.has(s.id)) continue;
    const up = new Set<string>();
    let at = s;
    while (!up.has(at.id)) {
      up.add(at.id);
      at = byId.get(at.parent!)!;
    }
    const loop = new Set<string>();
    for (; !loop.has(at.id); at = byId.get(at.parent!)!) loop.add(at.id);
    walk(here.find((x) => loop.has(x.id))!);
  }
  return rows;
}
