import type { SessionInfo } from "./protocol";

/** What a drop would do, or why it can't be done. */
export type Connection = { ok: boolean; label: string };

/** Whether `s` is anywhere below session `top`. */
function isBelow(sessions: SessionInfo[], s: SessionInfo, top: string): boolean {
  let at: SessionInfo | undefined = s;
  // Each step goes one up: more steps than sessions is a loop.
  for (let i = 0; i < sessions.length; i++) {
    const parent: string | null = at.parent;
    if (parent === top) return true;
    at = sessions.find((p) => p.id === parent);
    if (!at) return false;
  }
  return false;
}

/**
 * What a drag from the handle of session `from` does when it is dropped on
 * session `to`; null: nothing. Only what the app can tell: rlyehd also knows
 * of sessions that aren't shown, and may still refuse.
 */
export function connection(sessions: SessionInfo[], from: string, to: string): Connection | null {
  const parent = sessions.find((s) => s.id === from);
  const child = sessions.find((s) => s.id === to);
  if (!parent || !child || from === to || child.parent === from) return null;
  if (isBelow(sessions, parent, to)) return { ok: false, label: `${parent.name} is below ${child.name} already` };
  const old = sessions.find((s) => s.id === child.parent);
  return { ok: true, label: `Child of ${parent.name}${old ? ` instead of ${old.name}` : ""}` };
}

/** Two sessions as parent and child, if they are that. */
export function connectedPair(sessions: SessionInfo[], a: string, b: string): { parent: SessionInfo; child: SessionInfo } | null {
  const [one, other] = [a, b].map((id) => sessions.find((s) => s.id === id));
  if (!one || !other) return null;
  if (other.parent === one.id) return { parent: one, child: other };
  return one.parent === other.id ? { parent: other, child: one } : null;
}
