import { askedLine } from "./signoff";
import { normalizeBrief, type Brief, type BriefInfo, type Event, type Question, type Report, type SessionInfo } from "./protocol";

/** The briefs by session id, every field present. */
export type Briefs = ReadonlyMap<string, Brief>;

/** A brief with nothing set but its session: the service's way to say it is gone. */
const isEmpty = (b: Brief) =>
  b.issue === null && b.suggestion === null && b.name === null && b.about === null && b.done.length === 0 && b.next.length === 0 &&
  b.report === null && b.so_far.length === 0 && b.questions.length === 0 && !b.writing && !b.failed && !b.not_picked_up &&
  b.written_at === null && b.written_by === null;

/** The briefs after one rlyehd event: "brief" upserts, or drops one with only its id; "session_removed" drops. */
export function reduceBriefs(b: Briefs, ev: Event): Briefs {
  if (ev.type === "session_removed") return drop(b, ev.id);
  if (ev.type !== "brief") return b;
  const brief = normalizeBrief(ev.brief);
  if (isEmpty(brief)) return drop(b, brief.session);
  return new Map(b).set(brief.session, brief);
}

function drop(b: Briefs, id: string): Briefs {
  if (!b.has(id)) return b;
  const next = new Map(b);
  next.delete(id);
  return next;
}

/**
 * The end of the report `text`: its last paragraph, at most `max` characters
 * (the ellipsis included). `cut`: anything was left out, earlier paragraphs
 * or the start of the last one.
 */
export function quoteEnd(text: string, max = 400): { quote: string; cut: boolean } {
  const paragraphs = text.split(/\n\s*\n/).map((p) => p.trim()).filter((p) => p !== "");
  const paragraph = paragraphs.pop() ?? "";
  const earlier = paragraphs.length > 0;
  if (paragraph.length <= max) return { quote: paragraph, cut: earlier };
  let start = paragraph.length - (max - 1);
  // Never half a surrogate pair.
  if (/[\uDC00-\uDFFF]/.test(paragraph[start]!)) start++;
  let tail = paragraph.slice(start);
  // A word that was cut in two goes (unless it is all there is).
  if (!/\s/.test(paragraph[start - 1]!) && /\s/.test(tail)) tail = tail.replace(/^\S*/, "");
  return { quote: `…${tail.trimStart()}`, cut: true };
}

const withoutStop = (text: string) => text.trim().replace(/\.$/, "");

/** So far, without its newest line when that is the whole last report, which Now shows already. */
export function soFar({ report, so_far }: Brief): Report[] {
  const [newest, ...earlier] = so_far;
  const shown = report !== null && newest !== undefined && !quoteEnd(report.text).cut && withoutStop(report.text) === withoutStop(newest.text);
  return shown ? earlier : so_far;
}

/** One direct child in a brief's Sessions part. */
export type ChildRow = { session: SessionInfo; label: string; line: string };

export type BriefView = { brief: Brief | null; children: ChildRow[] };

const firstLine = (text: string) => text.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";

const openLine = (s: SessionInfo) => {
  const q = s.asked.find((q) => q.stage === "open");
  return q && askedLine(q);
};

/** A dialog is open in it. One of an agent in the background doesn't change `state`. */
export const inDialog = (s: SessionInfo): boolean => s.state === "needs_you" || s.dialogs + s.dialogs_in_terminal > 0;

/** What a session is asking, as one line, while it needs you; else what it is doing. */
export const activityOf = (s: SessionInfo, b: BriefInfo | null | undefined): string =>
  (inDialog(s) && (firstLine(b?.questions?.[0]?.text ?? "") || s.activity)) ||
  openLine(s) ||
  s.question?.line ||
  s.activity ||
  "";

/** The questions a brief shows: those of an open dialog, then the open registered ones; without a dialog, also the one asked in plain text. */
export const questionsOf = (s: SessionInfo, b: BriefInfo | null | undefined): Question[] => {
  const dialog = inDialog(s) ? (b?.questions ?? []) : [];
  const registered = s.asked.filter((q) => q.stage === "open").map((q) => ({ text: askedLine(q), choices: [] }));
  const plain = dialog.length === 0 ? s.question : null;
  return [...dialog, ...registered, ...(plain ? [{ text: plain.text, choices: [] }] : [])];
};

/** What `id`'s brief panel shows; null: the session has no brief, and no child has one (no ⓘ). */
export function briefView(id: string, briefs: Briefs, sessions: SessionInfo[]): BriefView | null {
  const brief = briefs.get(id) ?? null;
  const kids = sessions.filter((s) => s.parent === id);
  if (brief === null && !kids.some((k) => briefs.has(k.id))) return null;
  const children = kids.map((session): ChildRow => {
    const b = briefs.get(session.id);
    const line = activityOf(session, b) || firstLine(b?.report?.text ?? "");
    return { session, label: issueLine(b) ?? b?.name ?? session.name, line };
  });
  return { brief, children };
}

/** The card's issue line in two parts: `#799 Landing page`, and ` → #803?` while the session may have moved on (else ""); null without an issue. */
export function issueParts(b: BriefInfo): { line: string; to: string } | null {
  if (!b.issue) return null;
  return { line: `${b.issue.key} ${b.name ?? b.issue.title}`, to: b.suggestion?.switch ? ` → ${b.suggestion.issue.key}?` : "" };
}

/** Both parts as one text; null without an issue. */
export function issueLine(b: BriefInfo | undefined): string | null {
  const parts = b ? issueParts(b) : null;
  return parts && parts.line + parts.to;
}

/** What the user can do about Apple's model, from the reason why it can't be used (writer/apple.rs, helpers/cthux-brief); null: nothing, so nothing is said. */
export function appleHelp(problem: string | null): "turn-on" | "wait" | null {
  if (problem?.includes("System Settings")) return "turn-on";
  return problem?.includes("getting ready") ? "wait" : null;
}

/** The tooltip on the time of what a model wrote. */
export function writtenBy(b: BriefInfo): string {
  if (!b.written_by) return "";
  const about = b.issue ? "issue" : "task";
  // Apple's model gets no reports.
  return b.written_by === "apple" ? `Written by Apple Intelligence from the ${about}.` : `Written by Claude from the ${about} and the session's reports.`;
}
