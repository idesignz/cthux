import { DEFAULT_WORKSPACE_ID, type Event, type SessionInfo, type WorkspaceInfo } from "./protocol";
import { shownState } from "./sessions";

/** The workspace list after one event. Repeats (re-announced after a reconnect) and updates upsert by id. */
export function reduceWorkspaces(ws: WorkspaceInfo[], ev: Event): WorkspaceInfo[] {
  if (ev.type === "workspace_removed") return ws.some((w) => w.id === ev.id) ? ws.filter((w) => w.id !== ev.id) : ws;
  if (ev.type !== "workspace_added" && ev.type !== "workspace_updated") return ws;
  const i = ws.findIndex((w) => w.id === ev.workspace.id);
  if (i < 0) return [...ws, ev.workspace];
  const next = ws.slice();
  next[i] = ev.workspace;
  return next;
}

/** The workspace to show once `id` is removed: the next one, else the one before it. */
export function neighbour(ws: WorkspaceInfo[], id: string): string | null {
  const i = ws.findIndex((w) => w.id === id);
  return i < 0 ? null : (ws[i + 1] ?? ws[i - 1])?.id ?? null;
}

export const sessionsIn = (sessions: SessionInfo[], workspace: string): SessionInfo[] =>
  sessions.filter((s) => (s.workspace ?? DEFAULT_WORKSPACE_ID) === workspace);

export function counts(sessions: SessionInfo[], workspace: string): { sessions: number; needsYou: number } {
  const mine = sessionsIn(sessions, workspace);
  return { sessions: mine.length, needsYou: mine.filter((s) => shownState(s) === "needs_you").length };
}
