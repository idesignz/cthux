// The dialogs of agents that can be answered in a panel.
import type { DialogInfo, Event } from "./protocol";

/** By session, oldest first. Sessions without any aren't in it. */
export type Dialogs = ReadonlyMap<string, DialogInfo[]>;

export function reduceDialogs(d: Dialogs, ev: Event): Dialogs {
  if (ev.type === "dialogs") return ev.dialogs.length > 0 ? new Map(d).set(ev.session, ev.dialogs) : drop(d, ev.session);
  if (ev.type === "session_removed") return drop(d, ev.id);
  // At a new connection: they may have ended meanwhile.
  if ((ev.type === "session_added" || ev.type === "session_updated") && ev.session.dialogs === 0) return drop(d, ev.session.id);
  return d;
}

function drop(d: Dialogs, id: string): Dialogs {
  if (!d.has(id)) return d;
  const next = new Map(d);
  next.delete(id);
  return next;
}

export interface DiffLine {
  sign: "-" | "+";
  text: string;
}

/** What an edit takes out, then what it puts there. Whether a text ends its last line shows if only that differs. */
export function diffLines(old: string, now: string): DiffLine[] {
  const only = old.replace(/\n$/, "") === now.replace(/\n$/, "");
  const lines = (text: string) => (text === "" ? [] : (only ? text : text.replace(/\n$/, "")).split("\n"));
  return [...lines(old).map((text): DiffLine => ({ sign: "-", text })), ...lines(now).map((text): DiffLine => ({ sign: "+", text }))];
}
