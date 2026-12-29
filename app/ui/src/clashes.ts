// Sessions whose work would conflict.
import { createContext } from "react";
import { DEFAULT_WORKSPACE_ID, type Clash, type SessionInfo } from "./protocol";

/** Opens the files in which two sessions conflict. */
export const ClashContext = createContext<(a: string, b: string) => void>(() => {});

export const clashLabel = (count: number): string => `⚡ ${count} ${count === 1 ? "file" : "files"}`;

/** Every two of `sessions` that conflict, once. */
export function clashPairs(sessions: SessionInfo[]): { a: string; b: string; count: number }[] {
  const ids = new Set(sessions.map((s) => s.id));
  return sessions.flatMap((s) => s.clashes.filter((c) => s.id < c.with && ids.has(c.with)).map((c) => ({ a: s.id, b: c.with, count: c.count })));
}

export const clashBetween = (sessions: SessionInfo[], a: string, b: string): Clash | null =>
  (sessions.some((s) => s.id === b) && sessions.find((s) => s.id === a)?.clashes.find((c) => c.with === b)) || null;

/** The sessions in other workspaces that conflict with `s`: no line can lead there. */
export function clashesElsewhere(sessions: SessionInfo[], s: SessionInfo): { id: string; name: string; count: number }[] {
  const ws = (s: SessionInfo) => s.workspace ?? DEFAULT_WORKSPACE_ID;
  return s.clashes.flatMap((c) => {
    const other = sessions.find((o) => o.id === c.with);
    return other && ws(other) !== ws(s) ? [{ id: other.id, name: other.name, count: c.count }] : [];
  });
}
