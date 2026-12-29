import { describe, expect, it } from "vitest";
import { issueRows, problemText } from "./issues";
import { normalizeBrief, type IssueInfo, type SessionInfo } from "./protocol";
import type { Briefs } from "./briefs";

let t = 1000;
/** Issues in the list come newest first: `at` falls with every call. */
const iss = (n: number, p: Partial<IssueInfo> = {}): IssueInfo => ({
  key: `#${n}`, title: `Issue ${n}`, url: `https://x/${n}`, parent: null, subs: null, updated_at: new Date(Date.UTC(2026, 11, 1) + 1e6 * t--).toISOString(), ...p,
});
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: null,
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
const none: Briefs = new Map();
const keys = (rows: ReturnType<typeof issueRows>) => rows.map((r) => r.issue.key);

describe("issueRows", () => {
  it("rows_group_sort_and_fold", () => {
    t = 1000;
    // Listed newest first. #836 has sub-issues in the repository but none listed; #811's sub #799 is newer than #811.
    const list = [iss(799, { parent: "#811" }), iss(836, { subs: { done: 2, total: 11 } }), iss(811, { subs: { done: 8, total: 12 } }), iss(803, { parent: "#811" }), iss(745)];
    const rows = issueRows(list, new Set(["#811"]), "", none, []);
    expect(rows.map((r) => [r.issue.key, r.sub, r.folded])).toEqual([
      // #811 takes the place of its newest sub-issue.
      ["#811", false, false],
      ["#799", true, null],
      ["#803", true, null],
      ["#836", false, null],
      ["#745", false, null],
    ]);
    // Folded unless open: its sub-issues are not rows.
    const folded = issueRows(list, new Set(), "", none, []);
    expect(folded.map((r) => [r.issue.key, r.folded])).toEqual([["#811", true], ["#836", null], ["#745", null]]);
  });

  it("orphan_sub_issue_stands_alone", () => {
    t = 1000;
    const list = [iss(5, { parent: "#99" }), iss(6)];
    const rows = issueRows(list, new Set(), "", none, []);
    expect(rows.map((r) => [r.issue.key, r.sub, r.folded])).toEqual([["#5", false, null], ["#6", false, null]]);
  });

  it("search_keeps_the_parent", () => {
    t = 1000;
    const list = [iss(811, { subs: { done: 1, total: 2 } }), iss(799, { parent: "#811", title: "New public landing page" }), iss(803, { parent: "#811", title: "Redesign orders" }), iss(745, { title: "Data protection" })];
    const rows = (q: string) => issueRows(list, new Set(), q, none, []);
    // A sub-issue by number, with or without the hash: its parent comes along, unfolded.
    for (const q of ["799", "#799", " #79 "]) {
      expect(rows(q).map((r) => [r.issue.key, r.sub, r.folded]), q).toEqual([["#811", false, false], ["#799", true, null]]);
    }
    // By title, ignoring case.
    expect(keys(rows("LANDING"))).toEqual(["#811", "#799"]);
    expect(keys(rows("data prot"))).toEqual(["#745"]);
    // The parent itself matches, no sub-issue does: its normal folding.
    expect(rows("811").map((r) => [r.issue.key, r.folded])).toEqual([["#811", true]]);
    expect(issueRows(list, new Set(["#811"]), "811", none, []).map((r) => [r.issue.key, r.folded])).toEqual([["#811", false], ["#799", null], ["#803", null]]);
    // Only a sub-issue matches: unfolded, with the matches only.
    expect(rows("re").map((r) => [r.issue.key, r.folded])).toEqual([["#811", false], ["#803", null]]);
    // Parent and a sub-issue match: the matching sub-issue only.
    expect(rows("s").map((r) => [r.issue.key, r.folded])).toEqual([["#811", false], ["#803", null]]);
    expect(rows("nothing")).toEqual([]);
    // Only a hash, or blanks: no filter.
    expect(keys(rows("#"))).toEqual(["#811", "#745"]);
    expect(keys(rows("  "))).toEqual(["#811", "#745"]);
  });

  it("a loop of parents doesn't make issues vanish", () => {
    t = 1000;
    const list = [iss(1, { parent: "#2" }), iss(2, { parent: "#1" }), iss(3, { parent: "#3" })];
    expect(keys(issueRows(list, new Set(), "", none, []))).toEqual(["#1", "#2", "#3"]);
  });

  it("compares composed and decomposed letters alike", () => {
    t = 1000;
    const list = [iss(1, { title: "Gr\u00fc\u00dfe" }), iss(2, { title: "Other" })];
    expect(keys(issueRows(list, new Set(), "gru\u0308", none, []))).toEqual(["#1"]);
    const decomposed = [iss(3, { title: "Gru\u0308n" })];
    expect(keys(issueRows(decomposed, new Set(), "gr\u00fc", none, []))).toEqual(["#3"]);
  });

  it("in_two_sessions", () => {
    t = 1000;
    const list = [iss(799), iss(803)];
    const briefs: Briefs = new Map([
      ["a", normalizeBrief({ session: "a", issue: { key: "#799", title: "t", url: "u", open: true } })],
      ["b", normalizeBrief({ session: "b", issue: { key: "#799", title: "t", url: "u", open: true } })],
      ["c", normalizeBrief({ session: "c", issue: { key: "#803", title: "t", url: "u", open: true } })],
      ["d", normalizeBrief({ session: "d", name: "no issue" })],
      // A brief of a session that isn't in the list (another workspace).
      ["z", normalizeBrief({ session: "z", issue: { key: "#803", title: "t", url: "u", open: true } })],
    ]);
    const sessions = [sess("a"), sess("b"), sess("c"), sess("d")];
    const rows = issueRows(list, new Set(), "", briefs, sessions);
    expect(rows.map((r) => r.sessions.map((s) => s.id))).toEqual([["a", "b"], ["c"]]);
  });
});

describe("problem_texts", () => {
  it("says what is wrong and what to do [issues.no-gh]", () => {
    const at = new Date(2026, 11, 23, 14, 3).getTime();
    expect(problemText("no_project", null)).toBe("No GitHub repository in this folder.");
    expect(problemText("no_tool", null)).toBe("Install the GitHub CLI (gh) to see issues and pull requests.");
    expect(problemText("signed_out", null)).toBe("Run gh auth login in a terminal, then refresh.");
    expect(problemText("failed", at)).toBe("Couldn't load issues. Showing the list from 14:03.");
    expect(problemText("failed", null)).toBe("Couldn't load issues.");
    expect(problemText("failed", new Date(2026, 11, 23, 7, 5).getTime())).toBe("Couldn't load issues. Showing the list from 07:05.");
  });
});
