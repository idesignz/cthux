// How much is on the user, as points from 100 (nothing) to 0.
import { waitedFor, waitingCount, type WaitingRow } from "./waiting";

const MINUTE = 60_000;
/** How long a switch to another terminal counts. */
export const SWITCH_WINDOW_MS = 30 * MINUTE;
/** So many are free. */
const FREE_SWITCHES = 5;

export type SanityWord = "calm" | "strained" | "slipping";

export interface Sanity {
  points: number;
  word: SanityWord;
  /** What costs points now. */
  reasons: string[];
}

/** `switches`: when the user went from one session's terminal to another's. */
export function sanity(rows: WaitingRow[], switches: number[], now: number): Sanity {
  const waiting = waitingCount(rows);
  const since = Math.min(...rows.filter((r) => r.dim === null && r.since > 0).map((r) => r.since), now);
  const recent = switches.filter((at) => now - at < SWITCH_WINDOW_MS).length;
  const costs: [number, string][] = [
    [Math.min(50, 10 * waiting), `${waiting} waiting`],
    [Math.min(25, Math.floor((now - since) / (2 * MINUTE))), `oldest ${waitedFor(since, now)}`],
    [Math.min(25, 3 * Math.max(0, recent - FREE_SWITCHES)), `${recent} switches`],
  ];
  const points = costs.reduce((left, [cost]) => left - cost, 100);
  return {
    points,
    word: points >= 70 ? "calm" : points >= 40 ? "strained" : "slipping",
    reasons: costs.filter(([cost]) => cost > 0).map(([, reason]) => reason),
  };
}
