import { describe, expect, it } from "vitest";
import type { Briefs } from "./briefs";
import { answerText, draftKey, panelFor, panelView, plainAnswer } from "./panel";
import { normalizeBrief, normalizeSession, type AskedQuestion, type SessionInfo } from "./protocol";
import { waitingRows } from "./waiting";

const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo =>
  normalizeSession({ id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: "s", agent_session_id: "c", ...p });
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
const NONE: Briefs = new Map();
const briefs = (session: string, p: object): Briefs => new Map([[session, normalizeBrief({ session, ...p })]]);
/** The blocks of a panel: who asks, and each message with the numbers of its questions. */
const blocks = (id: string, all: SessionInfo[], b = NONE) =>
  panelView(id, all, b)!.blocks.map((x) => [x.asker.id, x.parts.map((p) => [p.context, p.questions.map((y) => y.number), p.plain?.text ?? null])]);

describe("panelView", () => {
  it("puts a passed-on question in the child's panel, under its asker", () => {
    const lead = sess("lead", { asked: [q(1, { about: "kid", context: "Lead says" })] });
    const kid = sess("kid", { parent: "lead", asked: [q(2, { context: "Kid says" })] });
    expect(blocks("kid", [lead, kid])).toEqual([["kid", [["Kid says", [2], null]]], ["lead", [["Lead says", [1], null]]]]);
    expect(blocks("lead", [lead, kid])).toEqual([]);
  });

  it("two questions with one message share a part", () => {
    const s = sess("a", { asked: [q(1, { context: "One" }), q(2, { context: "Two" }), q(3, { context: "One" })] });
    expect(blocks("a", [s])).toEqual([["a", [["One", [1, 3], null], ["Two", [2], null]]]]);
  });

  it("has a plain question with its own message", () => {
    const s = sess("a", { question: { line: "Which?", text: "Which?", context: "Two ways. Which?" }, asked: [q(1, { context: "One" })] });
    expect(blocks("a", [s])).toEqual([["a", [["One", [1], null], ["Two ways. Which?", [], "Which?"]]]]);
  });

  it("a gone session's question is with its asker", () => {
    expect(blocks("lead", [sess("lead", { asked: [q(1, { about: "gone", about_name: "kid" })] })])).toEqual([["lead", [[null, [1], null]]]]);
  });

  it("without a context, the last report", () => {
    const report = { text: "I did it.", at: 1 };
    expect(blocks("a", [sess("a", { asked: [q(1)] })], briefs("a", { report }))).toEqual([["a", [["I did it.", [1], null]]]]);
    // One that is still being written isn't explained by the message before.
    expect(blocks("a", [sess("a", { asked: [q(1, { stage: "writing" })] })], briefs("a", { report }))).toEqual([["a", [[null, [1], null]]]]);
    expect(panelView("a", [sess("a")], briefs("a", { report }))).toMatchObject({ blocks: [], work: [], dialog: [], report: "I did it." });
  });

  it("work is apart from questions", () => {
    const s = sess("a", { asked: [q(1), q(2, { steps: ["Open it"] })] });
    const v = panelView("a", [s], NONE)!;
    expect(v.work.map((w) => [w.asker.id, w.work.number])).toEqual([["a", 2]]);
    expect(blocks("a", [s])).toEqual([["a", [[null, [1], null]]]]);
  });

  it("work has its message, once for all that share it", () => {
    const at = (number: number, context: string | null, p: Partial<AskedQuestion> = {}) => q(number, { steps: ["Open it"], context, ...p });
    const contexts = (...asked: AskedQuestion[]) =>
      panelView("a", [sess("a", { asked })], briefs("a", { report: { text: "Last.", at: 1 } }))!.work.map((w) => [w.work.number, w.context]);
    expect(contexts(at(1, "One"), at(2, "One"), at(3, "Two"))).toEqual([[1, "One"], [2, null], [3, "Two"]]);
    expect(contexts(q(1, { context: "One" }), at(2, "One"))).toEqual([[2, null]]);
    expect(contexts(at(1, null))).toEqual([[1, "Last."]]);
    expect(contexts(at(1, null, { stage: "writing" }))).toEqual([[1, null]]);
  });

  it("the dialog's questions only while it needs you", () => {
    const b = briefs("a", { questions: [{ text: "Red?", choices: ["Yes"] }] });
    expect(panelView("a", [sess("a", { state: "needs_you" })], b)!.dialog).toEqual([{ text: "Red?", choices: ["Yes"] }]);
    expect(panelView("a", [sess("a")], b)!.dialog).toEqual([]);
    expect(panelView("a", [sess("a", { state: "needs_you", activity: "wants Bash" })], NONE)!.dialog).toEqual([{ text: "wants Bash", choices: [] }]);
  });

  it("the terminal text gives way to a dialog that can be answered", () => {
    const dialog = { id: 1, at: 1, background: false, said: null, cut: false, ask: { kind: "choice" as const, questions: [] } };
    const s = sess("a", { state: "needs_you", dialogs: 1 });
    expect(panelView("a", [s], NONE, new Map([["a", [dialog]]]))).toMatchObject({ dialogs: [dialog], dialog: [] });
    // Another one is open where only the terminal can answer it.
    const both = panelView("a", [{ ...s, dialogs_in_terminal: 1 }], NONE, new Map([["a", [dialog]]]))!;
    expect([both.dialogs, both.dialog]).toEqual([[dialog], [{ text: "Another one is open there.", choices: [] }]]);
    expect(panelView("a", [sess("a", { dialogs_in_terminal: 1, activity: "waiting" })], NONE)!.dialog).toHaveLength(1);
    // It counts already, and comes in a moment.
    expect(panelView("a", [s], NONE)).toMatchObject({ dialogs: [], dialog: [] });
    expect(panelView("a", [{ ...s, dialogs: 0 }], NONE)!.dialog).toHaveLength(1);
  });

  it("is null without the session", () => {
    expect(panelView("a", [], NONE)).toBeNull();
  });
});

describe("panelFor", () => {
  it("the mark on the parent opens the panel its question is in", () => {
    const rows = waitingRows([sess("lead", { asked: [q(1, { about: "kid" })] }), sess("kid", { parent: "lead" })], NONE);
    expect([panelFor(rows, "lead"), panelFor(rows, "kid"), panelFor([], "lead")]).toEqual(["kid", "kid", "lead"]);
  });

  it("the session's own question comes first, unless it doesn't wait", () => {
    const rows = (stage: AskedQuestion["stage"]) =>
      waitingRows([sess("lead", { asked: [q(1, { about: "kid" }), q(2, { stage })] }), sess("kid")], NONE);
    expect(panelFor(rows("open"), "lead")).toBe("lead");
    expect(panelFor(rows("replied"), "lead")).toBe("kid");
  });
});

describe("what is typed", () => {
  it("types each answer with its question, cut to 80 characters", () => {
    const long = q(13, { text: "x".repeat(90) });
    expect(answerText([{ question: q(12, { text: "Is the icon fine?" }), text: " Yes,\nkeep it. " }, { question: long, text: "No" }]))
      .toBe(`Answer to question 12 (Is the icon fine?): Yes, keep it. · Answer to question 13 (${"x".repeat(80)}…): No`);
  });

  it("a plain answer never becomes a command", () => {
    expect(["red", "/clear", " !rm x", "#1", "& co"].map(plainAnswer)).toEqual(["red", "Answer: /clear", "Answer: !rm x", "Answer: #1", "Answer: & co"]);
  });
});

it("another question has another draft", () => {
  const plain = (text: string) => ({ line: text, text, context: null });
  expect(draftKey("a", plain("Which?"))).not.toBe(draftKey("a", plain("And now?")));
  expect(draftKey("a", plain("Which?"))).not.toBe(draftKey("b", plain("Which?")));
  expect(draftKey("a", q(1))).not.toBe(draftKey("a", q(2)));
  // The same words about something else.
  expect(draftKey("a", { ...plain("All right?"), context: "Part one. All right?" })).not.toBe(draftKey("a", { ...plain("All right?"), context: "Part two. All right?" }));
});
