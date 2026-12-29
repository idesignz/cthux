// What waits for the user in the panel of a session, and what an answer there types.
import { createContext } from "react";
import type { Briefs } from "./briefs";
import type { Dialogs } from "./dialogs";
import type { AskedQuestion, DialogInfo, OpenQuestion, Question, SessionInfo } from "./protocol";
import { isWork } from "./signoff";
import { subjectOf, type WaitingRow } from "./waiting";

/** The questions of a session that came with one message. */
export interface Part {
  context: string | null;
  questions: AskedQuestion[];
  /** The one it asked in plain text. */
  plain: OpenQuestion | null;
}

/** What one session asks in a panel, by message. */
export interface AskerBlock {
  asker: SessionInfo;
  parts: Part[];
}

export interface PanelView {
  /** The panel's own session first, then by age. */
  blocks: AskerBlock[];
  /** Finished work to try, the oldest first. `context`: its message, unless that is shown above already. */
  work: { asker: SessionInfo; work: AskedQuestion; context: string | null }[];
  /** Dialogs that are answered here, the oldest first. */
  dialogs: DialogInfo[];
  /** What an open dialog of the session asks that only its terminal takes the answer to. */
  dialog: Question[];
  /** The session's last message. */
  report: string | null;
}

/** Null: there is no such session. */
export function panelView(id: string, sessions: SessionInfo[], briefs: Briefs, dialogs: Dialogs = new Map()): PanelView | null {
  const session = sessions.find((s) => s.id === id);
  if (!session) return null;
  const reportOf = (s: SessionInfo) => briefs.get(s.id)?.report?.text ?? null;
  const here = sessions
    .flatMap((asker) => asker.asked.filter((q) => subjectOf(sessions, asker, q).id === id).map((q) => ({ asker, q })))
    .sort((a, b) => a.q.at - b.q.at || a.q.number - b.q.number);

  const blocks: AskerBlock[] = [];
  const partOf = (asker: SessionInfo, context: string | null): Part => {
    let block = blocks.find((b) => b.asker.id === asker.id);
    if (!block) blocks.push((block = { asker, parts: [] }));
    let part = block.parts.find((p) => p.context === context);
    if (!part) block.parts.push((part = { context, questions: [], plain: null }));
    return part;
  };
  // The last message doesn't explain one that is still being written.
  const contextOf = (asker: SessionInfo, q: AskedQuestion) => q.context ?? (q.stage === "writing" ? null : reportOf(asker));
  for (const { asker, q } of here) {
    if (!isWork(q)) partOf(asker, contextOf(asker, q)).questions.push(q);
  }
  if (session.question) partOf(session, session.question.context ?? reportOf(session)).plain = session.question;

  const work: PanelView["work"] = [];
  for (const { asker, q } of here.filter(({ q }) => isWork(q))) {
    const context = contextOf(asker, q);
    const shown =
      blocks.some((b) => b.asker.id === asker.id && b.parts.some((p) => p.context === context)) ||
      work.some((w) => w.asker.id === asker.id && w.context === context);
    work.push({ asker, work: q, context: shown ? null : context });
  }

  const asks = briefs.get(id)?.questions ?? [];
  const there = session.dialogs_in_terminal > 0 || (session.state === "needs_you" && session.dialogs === 0);
  // What is known of an open dialog is about the newest: with others here, not of this one.
  const known: Question[] = session.dialogs > 0 ? [{ text: "Another one is open there.", choices: [] }] : asks;
  return {
    blocks: [...blocks.filter((b) => b.asker.id === id), ...blocks.filter((b) => b.asker.id !== id)],
    work,
    dialogs: dialogs.get(id) ?? [],
    dialog: !there ? [] : known.length > 0 ? known : [{ text: session.activity ?? "It asks something.", choices: [] }],
    report: reportOf(session),
  };
}

/** The name of the session above `id`. */
export function parentName(sessions: SessionInfo[], id: string): string | null {
  const parent = sessions.find((s) => s.id === id)?.parent;
  return sessions.find((s) => s.id === parent)?.name ?? null;
}

/** Whose panel the "needs you" of session `id` opens: a question it asks about another one is in that one's. */
export function panelFor(rows: WaitingRow[], id: string): string {
  const waits = rows.filter((r) => r.dim === null);
  return (waits.find((r) => r.under.id === id) ?? waits.find((r) => r.asker.id === id))?.under.id ?? id;
}

const MAX_QUOTE = 80;
const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();
const quote = (text: string) => {
  const chars = [...oneLine(text)];
  return chars.length > MAX_QUOTE ? `${chars.slice(0, MAX_QUOTE).join("")}…` : chars.join("");
};

/** The one line a session gets for its registered questions. Claude is told how it begins (rlyehd's `ASKS`). */
export const answerText = (answers: { question: AskedQuestion; text: string }[]): string =>
  answers.map(({ question: q, text }) => `Answer to question ${q.number} (${quote(q.text)}): ${oneLine(text)}`).join(" · ");

/** The answer to a question in plain text, as the user wrote it. */
export function plainAnswer(text: string): string {
  const line = oneLine(text);
  // Claude Code would run these as a command, or keep them as a note.
  return /^[/!#&]/.test(line) ? `Answer: ${line}` : line;
}

/** What the user has written, by `draftKey`: it outlives a closed panel. */
export const drafts = new Map<string, string>();
/** Agents ask in the same words again: one in plain text is told apart by its message. */
export const draftKey = (asker: string, q: AskedQuestion | OpenQuestion): string =>
  `${asker}:${"number" in q ? q.number : `text:${q.text}\n${q.context ?? ""}`}`;

/** Whether something is written for a question that still waits. */
export const hasDraft = (sessions: SessionInfo[]): boolean =>
  sessions.some((s) => [...s.asked, ...(s.question ? [s.question] : [])].some((q) => drafts.get(draftKey(s.id, q))?.trim()));

interface Panels {
  /** Opens the panel of a session. `byKey`: it was a key, so the panel takes the keyboard. */
  open: (id: string, byKey: boolean) => void;
  /** Opens the panel where what a session asks is answered (see `panelFor`). */
  answer: (id: string, byKey: boolean) => void;
}
export const PanelContext = createContext<Panels>({ open: () => {}, answer: () => {} });
