import { LOOK_MS } from "./glance";
import type { Event, MessageInfo } from "./protocol";

/** How long an edge pulses after a message, and how long a pair without an edge stays drawn. */
export const PULSE_MS = 1200;
export const GHOST_MS = 60_000;

export type HistoryTarget = { kind: "pair"; a: string; b: string } | { kind: "node"; id: string };

/** The message log after one rlyehd event: "message" upserts by id; the log stays sorted by id. */
export function reduceMessages(ms: MessageInfo[], ev: Event): MessageInfo[] {
  if (ev.type !== "message") return ms;
  const i = ms.findIndex((m) => m.id === ev.message.id);
  if (i >= 0) {
    const next = ms.slice();
    next[i] = ev.message;
    return next;
  }
  return [...ms, ev.message].sort((a, b) => a.id - b.id);
}

/** The same key for a pair of sessions, whichever end is named first. */
export function pairKey(a: string, b: string): string {
  return a < b ? `${a}|${b}` : `${b}|${a}`;
}

const between = (m: MessageInfo, a: string, b: string) =>
  m.from !== null && m.to !== null && pairKey(m.from, m.to) === pairKey(a, b);

export function pairHistory(ms: MessageInfo[], a: string, b: string): MessageInfo[] {
  return ms.filter((m) => between(m, a, b));
}

/** Everything sent by or to `id`. */
export function nodeHistory(ms: MessageInfo[], id: string): MessageInfo[] {
  return ms.filter((m) => m.from === id || m.to === id);
}

export function historyOf(ms: MessageInfo[], t: HistoryTarget): MessageInfo[] {
  return t.kind === "pair" ? pairHistory(ms, t.a, t.b) : nodeHistory(ms, t.id);
}

/** The newest message `id` sent, as one line (the summary, else the text's first non-empty line). */
export function latestReport(ms: MessageInfo[], id: string): { to: string; line: string } | null {
  for (let i = ms.length - 1; i >= 0; i--) {
    const m = ms[i];
    if (m.from !== id) continue;
    const first = m.text.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";
    return { to: m.to_name, line: m.summary ?? first };
  }
  return null;
}

/**
 * The name `id` had in its newest message (so ended sessions still read
 * right), else `live(id)` (a live session's name), else the id.
 */
export function nameOf(ms: MessageInfo[], id: string, live?: (id: string) => string | undefined): string {
  for (let i = ms.length - 1; i >= 0; i--) {
    if (ms[i].from === id) return ms[i].from_name;
    if (ms[i].to === id) return ms[i].to_name;
  }
  return live?.(id) ?? id;
}

export function messageCount(ms: MessageInfo[], id: string): number {
  return nodeHistory(ms, id).length;
}

/** `last`: when the pair's newest message was first seen. */
export type EdgeDecor = { count: number; last: number | null; pulse: { from: string; at: number } | null };

/** What an edge between `a` and `b` shows: the message count, the newest message's time and, briefly after a message, a pulse from its sender. */
export function edgeDecor(ms: MessageInfo[], a: string, b: string, now: number): EdgeDecor {
  const h = pairHistory(ms, a, b);
  const newest = h[h.length - 1];
  const pulse = newest && newest.from !== null && now - newest.at < PULSE_MS ? { from: newest.from, at: newest.at } : null;
  return { count: h.length, last: newest ? newest.at : null, pulse };
}

/** Pairs that talked recently but have no tree edge: both ends here, newest message within GHOST_MS. */
export function ghostPairs(
  ms: MessageInfo[],
  onCanvas: ReadonlySet<string>,
  treePairs: ReadonlySet<string>,
  now: number,
): { a: string; b: string; newest: MessageInfo }[] {
  const byPair = new Map<string, MessageInfo>();
  for (const m of ms) {
    if (m.from === null || m.to === null || m.from === m.to) continue;
    if (!onCanvas.has(m.from) || !onCanvas.has(m.to)) continue;
    const k = pairKey(m.from, m.to);
    if (treePairs.has(k)) continue;
    const old = byPair.get(k);
    if (!old || m.id > old.id) byPair.set(k, m);
  }
  return [...byPair.values()]
    .filter((m) => now - m.at < GHOST_MS)
    .map((newest) => ({ a: newest.from!, b: newest.to!, newest }));
}

/** When the next pulse, glance or faint line ends after `now`, or null if none will. */
export function nextExpiry(ms: MessageInfo[], now: number): number | null {
  let best: number | null = null;
  for (const m of ms) {
    for (const end of [m.at + PULSE_MS, m.at + LOOK_MS, m.at + GHOST_MS]) {
      if (end > now && (best === null || end < best)) best = end;
    }
  }
  return best;
}

/** The next local midnight after `now` (from date parts, so a DST day is right). */
export function nextMidnight(now: number): number {
  const d = new Date(now);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime();
}

/** A time of day as `HH:MM`, 24 hours, local. */
export const hhmm = (at: number) => {
  const d = new Date(at);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};
