import { describe, expect, it } from "vitest";
import { diffLines, reduceDialogs, type Dialogs } from "./dialogs";
import { normalizeSession, type DialogInfo } from "./protocol";

const bash = (id: number, command = "ls"): DialogInfo => ({
  id, at: id, background: false, said: null, cut: false, ask: { kind: "permission", tool: "Bash", note: null, warnings: [], detail: { kind: "command", command } },
});
const session = (dialogs: number) => normalizeSession({ id: "a", name: "a", agent: "claude", cwd: "/w", state: "idle", socket: "s", dialogs });

describe("reduceDialogs", () => {
  const one: Dialogs = new Map([["a", [bash(1)]], ["b", [bash(2)]]]);
  const ids = (d: Dialogs) => [...d].map(([id, l]) => [id, l.map((x) => x.id)]);

  it("replaces a session's list, and drops it with the session", () => {
    expect(ids(reduceDialogs(one, { type: "dialogs", session: "a", dialogs: [bash(3), bash(4)] }))).toEqual([["a", [3, 4]], ["b", [2]]]);
    expect(ids(reduceDialogs(one, { type: "dialogs", session: "a", dialogs: [] }))).toEqual([["b", [2]]]);
    expect(ids(reduceDialogs(one, { type: "session_removed", id: "b" }))).toEqual([["a", [1]]]);
  });

  it("drops what ended while the app was away", () => {
    expect(ids(reduceDialogs(one, { type: "session_added", session: session(0) }))).toEqual([["b", [2]]]);
    expect(reduceDialogs(one, { type: "session_added", session: session(1) })).toBe(one);
  });
});

it("diffLines has all old lines, then all new ones", () => {
  expect(diffLines("a\nb\n", "a\nc\n")).toEqual([{ sign: "-", text: "a" }, { sign: "-", text: "b" }, { sign: "+", text: "a" }, { sign: "+", text: "c" }]);
  expect(diffLines("", "x")).toEqual([{ sign: "+", text: "x" }]);
  expect(diffLines("x", "x\n")).toEqual([{ sign: "-", text: "x" }, { sign: "+", text: "x" }, { sign: "+", text: "" }]);
});
