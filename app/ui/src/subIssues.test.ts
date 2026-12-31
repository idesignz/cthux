import { describe, expect, it } from "vitest";
import type { Briefs } from "./briefs";
import { normalizeBrief, normalizeSession, type SessionInfo } from "./protocol";
import { hasOpenSubs, leadOf, workerOn } from "./subIssues";

const sess = (id: string, over: Partial<SessionInfo> = {}) =>
  normalizeSession({ id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: "s", workspace: "w", ...over });
/** Each of these sessions works on #11. */
const briefs = (ids: string[], open = true): Briefs =>
  new Map(ids.map((session) => [session, normalizeBrief({ session, issue: { key: "#11", title: "T", url: "u", open } })]));

describe("sub-issues", () => {
  it("knows an issue with open ones", () => {
    const issue = { key: "#11", title: "T", url: "u", updated_at: "" };
    expect([null, { done: 3, total: 3 }, { done: 1, total: 3 }].map((subs) => hasOpenSubs({ ...issue, subs }))).toEqual([false, false, true]);
  });

  it("finds the one orchestrator that has the parent issue", () => {
    const [a, b] = [sess("a", { orchestrator: true }), sess("b", { orchestrator: true })];
    const lead = (sessions: SessionInfo[], b: Briefs) => leadOf("#11", "w", sessions, b)?.id ?? null;
    expect(lead([a, b], briefs(["a"]))).toBe("a");
    expect(lead([a, b], briefs(["a", "b"]))).toBeNull();
    expect(lead([{ ...a, workspace: "other" }], briefs(["a"]))).toBeNull();
    expect(lead([{ ...a, orchestrator: false }], briefs(["a"]))).toBeNull();
    expect(lead([a], briefs(["a"], false))).toBeNull();
  });

  it("finds who works on an issue", () => {
    const who = (over: Partial<SessionInfo>) => workerOn("#11", "w", [sess("a", over)], briefs(["a"]))?.id ?? null;
    expect(who({})).toBe("a");
    expect(who({ running: "shell" })).toBeNull();
    expect(who({ workspace: "other" })).toBeNull();
  });
});
