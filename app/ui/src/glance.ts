import { createContext } from "react";
import type { MessageInfo, Pos } from "./protocol";

/** How long two sessions look at each other after a message. */
export const LOOK_MS = 4000;
/** How far a pupil turns at most, in the eye's own pixels (18×12): it stays inside the lid. */
export const LOOK_X = 3;
export const LOOK_Y = 1.8;

/** Where a pupil is turned to, from the middle of its eye. */
export type Look = readonly [x: number, y: number];
export type Glances = Readonly<Record<string, Look>>;

/** Where the eyes on the canvas look; one that isn't in it looks straight ahead. */
export const GlanceContext = createContext<Glances>({});

const fine = (n: number) => Math.round(n * 10) / 10 || 0;

/** The sessions of the newest messages, each looking at the other's card. */
export function glances(ms: MessageInfo[], nodes: { id: string; position: Pos; width: number; height: number }[], now: number): Glances {
  const recent = ms.filter((m) => now - m.at < LOOK_MS);
  if (recent.length === 0) return {};
  const centres = new Map(nodes.map((n) => [n.id, { x: n.position.x + n.width / 2, y: n.position.y + n.height / 2 }]));
  const looks: Record<string, Look> = {};
  // Oldest first: a newer message turns the eye again.
  for (const { from, to } of recent) {
    const a = from !== null && centres.get(from);
    const b = to !== null && centres.get(to);
    if (!a || !b) continue;
    const far = Math.hypot(b.x - a.x, b.y - a.y);
    if (far === 0) continue;
    const [x, y] = [((b.x - a.x) / far) * LOOK_X, ((b.y - a.y) / far) * LOOK_Y];
    looks[from!] = [fine(x), fine(y)];
    looks[to!] = [fine(-x), fine(-y)];
  }
  return looks;
}
