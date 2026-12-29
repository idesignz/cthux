import { describe, expect, it } from "vitest";
import type { Briefs } from "./briefs";
import { normalizeBrief, normalizeSession, type AskedQuestion, type SessionInfo } from "./protocol";
import { nextWaiting, waitedFor, waitingCount, waitingGroups, waitingRows, type WaitingGroup } from "./waiting";

/** An idle Claude; `*` at the end of `id`: an orchestrator. */
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => {
  const name = id.replace("*", "");
  return normalizeSession({
    id: name, name, agent: "claude", cwd: "/w", state: "idle", socket: "s", agent_session_id: "c", orchestrator: name !== id, ...p,
  });
};
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
const plain = (line: string) => ({ question: { line, text: `Some words. ${line}`, context: null } });
const NONE: Briefs = new Map();
const rowsOf = (...sessions: SessionInfo[]) => waitingRows(sessions, NONE);

describe("waitingRows", () => {
  it("has a row per registered question, dimmed while it doesn't wait for the user", () => {
    const a = sess("a", { asked: [q(1, { stage: "replied" }), q(2), q(3, { stage: "writing" })] });
    const rows = rowsOf(a);
    expect(rows[1]).toEqual({ key: "a:2", asker: a, under: a, kind: "asked", number: 2, text: "Question 2?", full: "Question 2?", gone: null, more: 0, since: 2, dim: null });
    expect(rows.map((r) => [r.key, r.dim])).toEqual([["a:1", "replied"], ["a:2", null], ["a:3", "writing"]]);
    expect(waitingCount(rows)).toBe(1);
  });

  it("has one row for a plain-text question, also beside registered ones", () => {
    expect(rowsOf(sess("a", { ...plain("Which?"), waiting_since: 7 }))).toMatchObject([
      { key: "a:text", kind: "text", number: null, text: "Which?", full: "Some words. Which?", more: 0, since: 7, dim: null },
    ]);
    const both = rowsOf(sess("a", { ...plain("Which?"), waiting_since: 7, asked: [q(8)] }));
    expect(both.map((r) => [r.key, r.text])).toEqual([["a:text", "Which?"], ["a:8", "Question 8?"]]);
    expect(waitingCount(both)).toBe(2);
  });

  it("has one row for a dialog, with its first question and how many more there are", () => {
    const a = sess("a", { state: "needs_you", dialog: 3, waiting_since: 5, activity: "wants to ask" });
    const briefs: Briefs = new Map([["a", normalizeBrief({ session: "a", questions: [{ text: "Red?", choices: [] }, { text: "Blue?", choices: [] }] })]]);
    expect(waitingRows([a], briefs)).toMatchObject([{ key: "a:dialog", kind: "dialog", number: null, text: "Red?", more: 2, since: 5, dim: null }]);
    expect(rowsOf(a)[0]!.text).toBe("wants to ask");
    expect(rowsOf(sess("a", { state: "needs_you", dialog: 1 }))[0]).toMatchObject({ text: "needs you", more: 0 });
    expect(rowsOf(sess("a", { state: "needs_you", dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [] }))[0]!.more).toBe(0);
  });

  it("doesn't give a dialog the text of another question", () => {
    const rows = rowsOf(sess("a", { state: "needs_you", ...plain("Which?"), waiting_since: 5, asked: [q(1)] }));
    expect(rows.map((r) => [r.key, r.text])).toEqual([["a:1", "Question 1?"], ["a:dialog", "needs you"]]);
    expect(rowsOf(sess("a", { state: "needs_you", ...plain("Which?") })).map((r) => [r.key, r.text])).toEqual([["a:dialog", "needs you"]]);
  });

  it("sorts by time, then number; no time is the oldest", () => {
    const rows = rowsOf(
      sess("a", { asked: [q(9, { at: 20 }), q(4, { at: 20 })] }),
      sess("b", { ...plain("Which?"), waiting_since: 10 }),
      sess("c", { state: "needs_you" }),
    );
    expect(rows.map((r) => r.key)).toEqual(["c:dialog", "b:text", "a:4", "a:9"]);
    expect(rows[0]!.since).toBe(0);
  });

  it("puts a question under the session it is about while that one lives, else names it", () => {
    const lead = sess("lead*", { asked: [q(1, { about: "kid", about_name: "kid" }), q(2, { about: "gone", about_name: "gone" })] });
    expect(rowsOf(lead, sess("kid", { parent: "lead" })).map((r) => [r.asker.id, r.under.id, r.gone])).toEqual([["lead", "kid", null], ["lead", "lead", "gone"]]);
  });
});

describe("waitingGroups", () => {
  /** `[name, row keys, groups below]` */
  type Shape = [string, string[], Shape[]];
  const shape = (g: WaitingGroup): Shape => [g.session.name, g.rows.map((r) => r.key), g.below.map(shape)];
  const groups = (...sessions: SessionInfo[]) => waitingGroups(sessions, rowsOf(...sessions)).map(shape);

  it("puts a child below its orchestrator only if that has rows", () => {
    const kid = sess("kid", { parent: "lead", asked: [q(2)] });
    expect(groups(sess("lead*", { asked: [q(1)] }), kid)).toEqual([["lead", ["lead:1"], [["kid", ["kid:2"], []]]]]);
    expect(groups(sess("lead*"), kid)).toEqual([["kid", ["kid:2"], []]]);
    // Nor below a parent that leads nobody.
    expect(groups(sess("lead", { asked: [q(1)] }), kid)).toEqual([["lead", ["lead:1"], []], ["kid", ["kid:2"], []]]);
  });

  it("passes over an orchestrator without rows", () => {
    expect(groups(sess("top*", { asked: [q(1)] }), sess("mid*", { parent: "top" }), sess("kid", { parent: "mid", asked: [q(2)] }))).toEqual([
      ["top", ["top:1"], [["kid", ["kid:2"], []]]],
    ]);
  });

  it("keeps every row when orchestrators stand above each other", () => {
    expect(
      groups(sess("a*", { parent: "b", asked: [q(1)] }), sess("b*", { parent: "a", asked: [q(2)] }), sess("kid", { parent: "b", asked: [q(3)] })),
    ).toEqual([["a", ["a:1"], []], ["b", ["b:2"], [["kid", ["kid:3"], []]]]]);
    // Also when neither has rows.
    expect(groups(sess("a*", { parent: "b" }), sess("b*", { parent: "a" }), sess("kid", { parent: "b", asked: [q(3)] }))).toEqual([["kid", ["kid:3"], []]]);
  });

  it("sorts by the oldest row in a group or below it, dim ones too", () => {
    expect(
      groups(
        sess("lead*", { asked: [q(5)] }),
        sess("late", { parent: "lead", asked: [q(6)] }),
        sess("early", { parent: "lead", asked: [q(1, { stage: "replied" })] }),
        sess("other", { asked: [q(3)] }),
      ),
    ).toEqual([["lead", ["lead:5"], [["early", ["early:1"], []], ["late", ["late:6"], []]]], ["other", ["other:3"], []]]);
  });
});

it("an idle session with a dialog has a row, and Next goes there", () => {
  const a = sess("a", { dialogs: 3, waiting_since: 5, activity: "wants to use Bash" });
  expect(rowsOf(a)).toMatchObject([{ key: "a:dialog", kind: "dialog", text: "wants to use Bash", more: 2, since: 5 }]);
  expect(nextWaiting(rowsOf(a), null)).toBe("a");
});

describe("nextWaiting", () => {
  // In the order of their oldest question: b, a, c.
  const rows = rowsOf(sess("a", { asked: [q(2), q(3)] }), sess("b", { asked: [q(1), q(5)] }), sess("c", { asked: [q(4)] }), sess("quiet"));

  it("goes round by waiting time, once per session", () => {
    expect([null, "b", "a", "c"].map((id) => nextWaiting(rows, id))).toEqual(["b", "a", "c", "b"]);
  });

  it("starts with the first from a session that doesn't wait", () => {
    expect(nextWaiting(rows, "quiet")).toBe("b");
  });

  it("is null when nobody else waits", () => {
    const only = rowsOf(sess("a", { asked: [q(1), q(2)] }));
    expect([nextWaiting(only, "a"), nextWaiting(only, null), nextWaiting([], null)]).toEqual([null, "a", null]);
  });

  it("passes over dim rows", () => {
    const dim = sess("d", { asked: [q(1, { stage: "writing" }), q(2, { stage: "replied" })] });
    expect([nextWaiting(rowsOf(dim), null), nextWaiting(rowsOf(dim), "d")]).toEqual([null, null]);
    // A session stands at its oldest row that isn't dim.
    const mixed = rowsOf(sess("a", { asked: [q(1, { stage: "replied" }), q(9)] }), sess("b", { asked: [q(5)] }));
    expect(nextWaiting(mixed, null)).toBe("b");
  });

  it("goes to the one it is about, where it is answered", () => {
    const rows = rowsOf(sess("lead*", { asked: [q(1, { about: "kid" })] }), sess("kid", { parent: "lead" }));
    expect([nextWaiting(rows, null), nextWaiting(rows, "lead"), nextWaiting(rows, "kid")]).toEqual(["kid", "kid", null]);
  });
});

it("waitedFor counts whole minutes, hours and days", () => {
  const MIN = 60_000;
  const after = (ms: number) => waitedFor(1000, 1000 + ms);
  expect([59_000, MIN, 59 * MIN, 60 * MIN, 24 * 60 * MIN - 1, 24 * 60 * MIN].map(after)).toEqual(["now", "1m", "59m", "1h", "23h", "1d"]);
  expect(after(-5 * MIN)).toBe("now");
});
