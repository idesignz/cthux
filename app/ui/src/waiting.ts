import { activityOf, inDialog, type Briefs } from "./briefs";
import { orchestratorOf } from "./orchestrator";
import type { AskedQuestion, AskedStage, SessionInfo } from "./protocol";
import { askedLine, isWork } from "./signoff";

/** One question or dialog in the list of what waits for the user. */
export interface WaitingRow {
  key: string;
  /** Whose terminal answers it. */
  asker: SessionInfo;
  /** Under which session it stands: the one it is about if that is live, else the asker. */
  under: SessionInfo;
  kind: "asked" | "ready" | "text" | "dialog";
  /** A registered question's. */
  number: number | null;
  text: string;
  /** For the tooltip: rlyehd cuts the line of a plain-text question. */
  full: string;
  /** The name of the session it is about, if that is gone. */
  gone: string | null;
  /** Further questions of the same dialog. */
  more: number;
  /** Milliseconds since the epoch; 0: not known, and taken as the oldest. */
  since: number;
  /** Listed, but not waiting for the user now. */
  dim: "writing" | "replied" | null;
}

/** A session's rows, and the groups of the sessions it leads. */
export interface WaitingGroup {
  session: SessionInfo;
  rows: WaitingRow[];
  below: WaitingGroup[];
}

const dimOf = (stage: AskedStage) => (stage === "open" ? null : stage);

/** The session a question is about: the one that asks, unless it named another that is still there. */
export const subjectOf = (sessions: SessionInfo[], asker: SessionInfo, q: AskedQuestion): SessionInfo =>
  sessions.find((o) => o.id === q.about) ?? asker;

/** Everything that waits for the user, oldest first. */
export function waitingRows(sessions: SessionInfo[], briefs: Briefs): WaitingRow[] {
  const rows = sessions.flatMap((s): WaitingRow[] => {
    const own = { asker: s, under: s, number: null, gone: null, more: 0, since: s.waiting_since ?? 0, dim: null };
    const asked = s.asked.map((q): WaitingRow => {
      return {
        key: `${s.id}:${q.number}`,
        asker: s,
        under: subjectOf(sessions, s, q),
        kind: isWork(q) ? "ready" : "asked",
        number: q.number,
        text: askedLine(q),
        full: askedLine(q),
        gone: sessions.some((o) => o.id === q.about) ? null : q.about_name,
        more: 0,
        since: q.at,
        dim: dimOf(q.stage),
      };
    });
    if (inDialog(s)) {
      // Without its other questions, or the dialog would get the text of one of them.
      const text = activityOf({ ...s, asked: [], question: null }, briefs.get(s.id)) || "needs you";
      return [...asked, { ...own, key: `${s.id}:dialog`, kind: "dialog", text, full: text, more: Math.max(1, s.dialog, s.dialogs + s.dialogs_in_terminal) - 1 }];
    }
    return s.question ? [...asked, { ...own, key: `${s.id}:text`, kind: "text", text: s.question.line, full: s.question.text }] : asked;
  });
  return rows.sort((a, b) => a.since - b.since || (a.number ?? 0) - (b.number ?? 0));
}

/** `rows` by the session they stand under, below the nearest orchestrator that has rows too. */
export function waitingGroups(sessions: SessionInfo[], rows: WaitingRow[]): WaitingGroup[] {
  const groups = new Map<string, WaitingGroup>();
  for (const r of rows) {
    const g = groups.get(r.under.id);
    if (g) g.rows.push(r);
    else groups.set(r.under.id, { session: r.under, rows: [r], below: [] });
  }

  const above = new Map<string, string>();
  for (const { session } of groups.values()) {
    const seen = new Set([session.id]);
    let at = orchestratorOf(sessions, session);
    while (at && !seen.has(at.id) && !groups.has(at.id)) {
      seen.add(at.id);
      at = orchestratorOf(sessions, at);
    }
    if (at && !seen.has(at.id)) above.set(session.id, at.id);
  }
  const inLoop = (id: string) => {
    const seen = new Set<string>();
    let at = above.get(id);
    while (at !== undefined && at !== id && !seen.has(at)) {
      seen.add(at);
      at = above.get(at);
    }
    return at === id;
  };

  const top: WaitingGroup[] = [];
  for (const [id, g] of groups) {
    const parent = inLoop(id) ? undefined : groups.get(above.get(id) ?? "");
    (parent ? parent.below : top).push(g);
  }
  const oldest = (g: WaitingGroup): number => Math.min(...g.rows.map((r) => r.since), ...g.below.map(oldest));
  const sort = (list: WaitingGroup[]) => {
    list.sort((a, b) => oldest(a) - oldest(b));
    for (const g of list) sort(g.below);
  };
  sort(top);
  return top;
}

const waits = (r: WaitingRow) => r.dim === null;

/** How many rows wait for the user now. */
export const waitingCount = (rows: WaitingRow[]): number => rows.filter(waits).length;

/** Whose panel to open after that of `current`, by waiting time and round again; null: nothing waits, or only there. */
export function nextWaiting(rows: WaitingRow[], current: string | null): string | null {
  const panels = [...new Set(rows.filter(waits).map((r) => r.under.id))];
  const at = current === null ? -1 : panels.indexOf(current);
  const next = panels[(at + 1) % panels.length] ?? null;
  return next === current ? null : next;
}

/** How long ago `since` was, in its largest whole unit. */
export function waitedFor(since: number, now: number): string {
  const minutes = Math.floor((now - since) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}
