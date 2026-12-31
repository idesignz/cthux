import { describe, expect, it } from "vitest";
import { activityOf, briefView, issueLine, issueParts, questionsOf, quoteEnd, reduceBriefs, writtenBy, type Briefs } from "./briefs";
import { normalizeBrief, type AskedStage, type BriefInfo, type IssueRef, type SessionInfo } from "./protocol";

const issue = (key: string, title = `Title of ${key}`): IssueRef => ({ key, title, url: `https://x/${key.slice(1)}`, open: true });
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: `n-${id}`, agent: "claude", cwd: "/w", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: null,
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
const brief = (session: string, p: Partial<BriefInfo> = {}) => normalizeBrief({ session, ...p });
const map = (...bs: ReturnType<typeof brief>[]): Briefs => new Map(bs.map((b) => [b.session, b]));

describe("reduceBriefs", () => {
  it("upserts normalized briefs", () => {
    const first = reduceBriefs(new Map(), { type: "brief", brief: { session: "a", name: "Landing" } });
    expect(first.get("a")).toEqual(brief("a", { name: "Landing" }));
    expect(first.get("a")?.so_far).toEqual([]);
    const next = reduceBriefs(first, { type: "brief", brief: { session: "a", name: "Orders" } });
    expect(next.get("a")?.name).toBe("Orders");
    expect(first.get("a")?.name).toBe("Landing");
  });
  it("an_empty_brief_is_dropped", () => {
    const b = map(brief("a", { name: "x" }), brief("b", { about: "y" }));
    const next = reduceBriefs(b, { type: "brief", brief: { session: "a" } });
    expect([...next.keys()]).toEqual(["b"]);
    // Nothing there: nothing changes.
    expect(reduceBriefs(next, { type: "brief", brief: { session: "zz" } })).toBe(next);
    // Only flags set is not empty.
    expect(reduceBriefs(next, { type: "brief", brief: { session: "c", writing: true } }).has("c")).toBe(true);
  });
  it("drops a session that ended, ignores other events", () => {
    const b = map(brief("a", { name: "x" }));
    expect(reduceBriefs(b, { type: "session_removed", id: "a" }).size).toBe(0);
    expect(reduceBriefs(b, { type: "session_removed", id: "q" })).toBe(b);
    expect(reduceBriefs(b, { type: "warnings", warnings: [] })).toBe(b);
    expect(reduceBriefs(b, { type: "brief_settings_changed", settings: { writer: "apple" } })).toBe(b);
  });
});

describe("quote_end", () => {
  it("is the last paragraph", () => {
    // Earlier paragraphs are left out: `cut`.
    expect(quoteEnd("First part.\n\nSecond part.\n\n  Last one here.  \n\n")).toEqual({ quote: "Last one here.", cut: true });
    expect(quoteEnd("Only one.\n\n\n")).toEqual({ quote: "Only one.", cut: false });
  });
  it("is a single short text as it is", () => {
    expect(quoteEnd("Done.")).toEqual({ quote: "Done.", cut: false });
    expect(quoteEnd("Line one\nline two")).toEqual({ quote: "Line one\nline two", cut: false });
    expect(quoteEnd("")).toEqual({ quote: "", cut: false });
  });
  it("keeps the end, at a word boundary with a leading ellipsis", () => {
    const words = Array.from({ length: 200 }, (_, i) => `word${i}`);
    const { quote, cut } = quoteEnd(`Intro.\n\n${words.join(" ")}`);
    expect(cut).toBe(true);
    expect(quote.startsWith("…word")).toBe(true);
    expect(quote.length).toBeLessThanOrEqual(400);
    expect(quote.length).toBeGreaterThan(380);
    expect(quote.endsWith("word199")).toBe(true);
    // No broken word: every word in it is whole.
    for (const w of quote.slice(1).split(" ")) expect(words).toContain(w);
    expect(quoteEnd("a".repeat(500), 100).quote).toHaveLength(100);
    // No half of a surrogate pair after the ellipsis.
    const emoji = quoteEnd("\u{1F600}".repeat(10), 6);
    expect(emoji.cut).toBe(true);
    expect(emoji.quote).toBe("…\u{1F600}\u{1F600}");
    expect(quoteEnd("a\u{1F600}b\u{1F600}c", 4).quote).not.toMatch(/^…[\uDC00-\uDFFF]/);
    expect(quoteEnd("one two three four", 10)).toEqual({ quote: "…four", cut: true });
    // A word boundary right at the cut keeps the whole word.
    expect(quoteEnd("one two three four", 11)).toEqual({ quote: "…three four", cut: true });
  });
});

describe("issue_line_with_a_switch", () => {
  it("is the number and the short name, else the title", () => {
    expect(issueLine(undefined)).toBeNull();
    expect(issueLine(brief("a", { name: "Only a name" }))).toBeNull();
    expect(issueLine(brief("a", { issue: issue("#799", "New public landing page") }))).toBe("#799 New public landing page");
    expect(issueLine(brief("a", { issue: issue("#799", "New public landing page"), name: "Landing page" }))).toBe("#799 Landing page");
  });
  it("ends in the issue it may switch to", () => {
    const s = (sw: boolean) => ({ issue: issue("#803"), switch: sw });
    expect(issueLine(brief("a", { issue: issue("#799"), name: "Landing page", suggestion: s(true) }))).toBe("#799 Landing page → #803?");
    expect(issueLine(brief("a", { issue: issue("#799"), name: "Landing page", suggestion: s(false) }))).toBe("#799 Landing page");
    expect(issueLine(brief("a", { suggestion: s(true) }))).toBeNull();
  });
});

describe("issue_line_parts", () => {
  it("keeps the issue it may switch to apart", () => {
    const s = (sw: boolean) => ({ issue: issue("#803"), switch: sw });
    expect(issueParts(brief("a", { issue: issue("#799"), name: "Landing page", suggestion: s(true) }))).toEqual({ line: "#799 Landing page", to: " → #803?" });
    expect(issueParts(brief("a", { issue: issue("#799"), name: "Landing page", suggestion: s(false) }))).toEqual({ line: "#799 Landing page", to: "" });
    expect(issueParts(brief("a", { name: "Only a name" }))).toBeNull();
  });
});

describe("brief_view_for_a_parent_without_a_task", () => {
  const main = sess("main");
  const c1 = sess("c1", { parent: "main", name: "orders", state: "needs_you", activity: "wants to run ls" });
  const c2 = sess("c2", { parent: "main", name: "landing", state: "working", activity: "editing Hero.tsx" });
  const c3 = sess("c3", { parent: "main", name: "tests", state: "idle" });
  const c4 = sess("c4", { parent: "main", name: "docs" });
  const grand = sess("g1", { parent: "c1" });
  const all = [main, c1, c2, c3, c4, grand];

  it("is null without a brief of its own or of a child", () => {
    expect(briefView("main", map(brief("zz", { name: "x" })), all)).toBeNull();
    expect(briefView("c3", map(), all)).toBeNull();
    // A grandchild's brief doesn't count for main.
    expect(briefView("main", map(brief("g1", { name: "x" })), all)).toBeNull();
  });
  it("a child's row shows what it asks in plain text, after a dialog", () => {
    const question = { line: "Which?", text: "Two ways.\nWhich?", context: null };
    expect(activityOf(sess("a", { activity: "Two ways.", question }), null)).toBe("Which?");
    expect(activityOf(sess("a", { state: "needs_you", activity: "wants to use Bash", question }), null)).toBe("wants to use Bash");
  });

  it("has the children's rows when only they have briefs", () => {
    const briefs = map(
      brief("c1", { issue: issue("#803"), name: "Orders", questions: [{ text: "Add a column?" }], report: { text: "Old report", at: 1 } }),
      brief("c2", { name: "Hero section" }),
      brief("c3", { report: { text: "\nAll green.\nSecond line", at: 2 } }),
    );
    const v = briefView("main", briefs, all)!;
    expect(v.brief).toBeNull();
    expect(v.children.map((c) => [c.session.id, c.label, c.line])).toEqual([
      ["c1", "#803 Orders", "Add a column?"],
      ["c2", "Hero section", "editing Hero.tsx"],
      ["c3", "tests", "All green."],
      ["c4", "docs", ""],
    ]);
  });
  it("shows the brief of the session itself too", () => {
    const v = briefView("c3", map(brief("c3", { name: "x" })), all)!;
    expect(v.brief?.name).toBe("x");
    expect(v.children).toEqual([]);
  });
});

describe("writtenBy", () => {
  it("names the writer", () => {
    expect(writtenBy(brief("a", { written_by: "apple", issue: issue("#1") }))).toBe(
      "Written by Apple Intelligence from the issue.",
    );
    expect(writtenBy(brief("a", { written_by: "apple" }))).toBe("Written by Apple Intelligence from the task.");
    expect(writtenBy(brief("a", { written_by: "claude", issue: issue("#1") }))).toBe("Written by Claude from the issue and the session's reports.");
    expect(writtenBy(brief("a", { written_by: "claude" }))).toBe("Written by Claude from the task and the session's reports.");
    expect(writtenBy(brief("a"))).toBe("");
  });
});

describe("registered questions", () => {
  const q = (number: number, text: string, stage: AskedStage) => ({ number, text, steps: [], about: null, about_name: null, at: 1, stage, context: null });
  const question = { line: "Go on?", text: "Go on?", context: null };
  const asked = [q(1, "Done?", "replied"), q(2, "Merge it?", "open"), q(3, "New icon?", "open")];
  const dialog = brief("a", { questions: [{ text: "Allow it?" }] });

  it("says an open dialog first, then the first open registered question, then the plain one, then the activity", () => {
    const of = (p: Partial<SessionInfo>) => activityOf(sess("a", { activity: "editing", question, ...p }), dialog);
    expect(of({ state: "needs_you", asked })).toBe("Allow it?");
    expect(of({ asked })).toBe("Merge it?");
    expect(of({})).toBe("Go on?");
    const dim = [q(1, "Done?", "replied"), q(2, "Next?", "writing")];
    expect(of({ asked: dim })).toBe("Go on?");
    expect(of({ question: null, asked: dim })).toBe("editing");
  });

  it("shows what the session asks: an open dialog's questions, then the open registered ones, and the plain one without a dialog", () => {
    const texts = (p: Partial<SessionInfo>) => questionsOf(sess("a", { question, ...p }), dialog).map((x) => x.text);
    expect(texts({ state: "needs_you", asked })).toEqual(["Allow it?", "Merge it?", "New icon?"]);
    expect(texts({ asked })).toEqual(["Merge it?", "New icon?", "Go on?"]);
    expect(texts({})).toEqual(["Go on?"]);
    expect(texts({ question: null, asked: [q(1, "Done?", "replied")] })).toEqual([]);
  });
});
