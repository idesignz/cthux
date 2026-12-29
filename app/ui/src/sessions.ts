import { runningAgent, type Event, type Pos, type SessionInfo, type SessionState } from "./protocol";

/** The session list after one rlyehd event. Unknown ids and event types change nothing. */
export function reduce(state: SessionInfo[], ev: Event): SessionInfo[] {
  switch (ev.type) {
    case "session_added":
    case "session_updated": {
      const i = state.findIndex((s) => s.id === ev.session.id);
      if (i < 0) return [...state, ev.session];
      const next = state.slice();
      next[i] = ev.session;
      return next;
    }
    case "session_removed":
      return state.some((s) => s.id === ev.id) ? state.filter((s) => s.id !== ev.id) : state;
    case "state_changed":
      return state.some((s) => s.id === ev.id)
        ? state.map((s) => (s.id === ev.id ? { ...s, state: ev.state } : s))
        : state;
    default:
      return state;
  }
}

/**
 * Positions set in this window that rlyehd has not confirmed yet, by session.
 * They are shown over rlyehd's own, which `reduce` keeps as they come: an
 * update sent before rlyehd handled the save still carries the old position.
 */
export type Moves = ReadonlyMap<string, Pos>;

export const samePos = (a: Pos | null, b: Pos) => a?.x === b.x && a?.y === b.y;

/** The sessions as shown: rlyehd's, with the unconfirmed moves on top. */
export function withMoves(sessions: SessionInfo[], moves: Moves): SessionInfo[] {
  if (moves.size === 0) return sessions;
  return sessions.map((s) => {
    const to = moves.get(s.id);
    return !to || samePos(s.position, to) ? s : { ...s, position: to };
  });
}

/** The moves left after one event: an update with exactly the position a card was moved to confirms its move. */
export function confirmMoves(moves: Moves, ev: Event): Moves {
  if (ev.type === "session_removed") return without(moves, [ev.id]);
  if (ev.type !== "session_added" && ev.type !== "session_updated") return moves;
  const to = moves.get(ev.session.id);
  return to && samePos(ev.session.position, to) ? without(moves, [ev.session.id]) : moves;
}

/** The moves left after `failed` could not be saved; a newer move of the same card (another object) stays. */
export function dropMoves(moves: Moves, failed: Moves): Moves {
  return without(moves, [...failed].filter(([id, to]) => moves.get(id) === to).map(([id]) => id));
}

function without(moves: Moves, ids: string[]): Moves {
  if (!ids.some((id) => moves.has(id))) return moves;
  return new Map([...moves].filter(([id]) => !ids.includes(id)));
}

export const STATE_WORDS: Record<SessionState, string> = {
  working: "working",
  needs_you: "needs you",
  idle: "idle",
  unknown: "starting",
};

export const AGENT_WORDS = { claude: "Claude", shell: "Shell" } as const;

/**
 * The state to show: an open question, in plain text or registered, needs you
 * like a dialog, and so does a dialog of an agent in the background, also while a message from another session keeps it working.
 * Whatever decides about typing into the session goes by `state` itself.
 */
export const shownState = (s: SessionInfo): SessionState =>
  s.question || s.dialogs + s.dialogs_in_terminal > 0 || s.asked.some((q) => q.stage === "open") ? "needs_you" : s.state;

/** Whether a key in its terminal may answer a dialog. One of an agent in the background isn't there while it waits here. */
export const terminalAsks = (s: SessionInfo): boolean =>
  s.dialogs_in_terminal > 0 || (s.state === "needs_you" && (s.dialogs === 0 || s.dialogs > s.dialogs_background));

/** What the sidebar and pane headers say about a session: always both its agent and its state. */
export function sessionLabels(s: SessionInfo): { agent: string; state: string; needsYou: boolean } {
  const state = shownState(s);
  return { agent: AGENT_WORDS[runningAgent(s)], state: STATE_WORDS[state], needsYou: state === "needs_you" };
}

/** A status line for the sidebar; `details` is for the technical part. */
export type Status = { message: string; details?: string };

/** rlyehd (the session service) didn't answer. */
export function serviceUnreachable(e: unknown): Status {
  return { message: "Can't reach the session service. Trying again…", details: `rlyehd: ${String(e)}` };
}
