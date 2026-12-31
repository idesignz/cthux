import { describe, expect, it } from "vitest";
import type { SessionInfo, WorkspaceInfo } from "./protocol";
import { counts, neighbour, reduceWorkspaces } from "./workspaces";

const w = (id: string, name = id): WorkspaceInfo => ({ id, name, folder: "/f", tidy: false });
const s = (id: string, workspace: string | null, state: SessionInfo["state"] = "idle"): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/", state, socket: "/x", agent_session_id: null, workspace,
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [],
});

describe("reduceWorkspaces", () => {
  it("appends on workspace_added", () => {
    expect(reduceWorkspaces([w("a")], { type: "workspace_added", workspace: w("b") })).toEqual([w("a"), w("b")]);
  });
  it("upserts a repeat by id, replacing a changed name", () => {
    const next = reduceWorkspaces([w("a"), w("b")], { type: "workspace_added", workspace: w("a", "renamed") });
    expect(next).toEqual([w("a", "renamed"), w("b")]);
  });
  it("replaces by id on workspace_updated", () => {
    const next = reduceWorkspaces([w("a"), w("b")], { type: "workspace_updated", workspace: { ...w("b"), tidy: true } });
    expect(next).toEqual([w("a"), { ...w("b"), tidy: true }]);
  });
  it("drops a removed one, once", () => {
    const st = [w("a"), w("b")];
    expect(reduceWorkspaces(st, { type: "workspace_removed", id: "a" })).toEqual([w("b")]);
    expect(reduceWorkspaces(st, { type: "workspace_removed", id: "x" })).toBe(st);
  });
  it("ignores other events", () => {
    const st = [w("a")];
    expect(reduceWorkspaces(st, { type: "session_removed", id: "x" })).toBe(st);
  });
});

describe("neighbour", () => {
  it("is the next one, else the one before", () => {
    const st = [w("a"), w("b"), w("c")];
    expect(["a", "b", "c", "x"].map((id) => neighbour(st, id))).toEqual(["b", "c", "b", null]);
    expect(neighbour([w("a")], "a")).toBeNull();
  });
});

describe("counts", () => {
  it("counts sessions and needs_you of one workspace", () => {
    const ss = [s("1", "a", "needs_you"), s("2", "a"), s("3", "b", "needs_you"), s("4", null, "needs_you")];
    expect(counts(ss, "a")).toEqual({ sessions: 2, needsYou: 1 });
    const asks = { ...s("5", "a"), question: { line: "Which?", text: "Which?", context: null } };
    expect(counts([...ss, asks], "a")).toEqual({ sessions: 3, needsYou: 2 });
    expect(counts(ss, "default")).toEqual({ sessions: 1, needsYou: 1 });
  });
});
