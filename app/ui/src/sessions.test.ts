import { describe, expect, it } from "vitest";
import type { AskedStage, Event, Pos, SessionInfo } from "./protocol";
import { confirmMoves, dropMoves, reduce, serviceUnreachable, sessionLabels, shownState, withMoves, type Moves } from "./sessions";

const s = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id,
  name: `n-${id}`,
  agent: "shell",
  cwd: "/tmp",
  state: "idle",
  socket: `/tmp/run/${id}.sock`,
  agent_session_id: null,
  workspace: null,
  parent: null,
  position: null,
  done: false,
  agent_cwd: null,
  activity: null,
  running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [],
  ...p,
});

describe("reduce", () => {
  it("appends on session_added", () => {
    const a = s("a");
    const b = s("b", { agent: "claude" });
    expect(reduce([a], { type: "session_added", session: b })).toEqual([a, b]);
  });

  it("replaces a session that is added again (resync after reconnect)", () => {
    const a = s("a");
    const a2 = s("a", { state: "working" });
    const b = s("b");
    expect(reduce([a, b], { type: "session_added", session: a2 })).toEqual([a2, b]);
  });

  it("changes only that session on state_changed", () => {
    const a = s("a");
    const b = s("b");
    const next = reduce([a, b], { type: "state_changed", id: "b", state: "needs_you" });
    expect(next).toEqual([a, { ...b, state: "needs_you" }]);
    expect(next[0]).toBe(a);
  });

  it("replaces that session on session_updated, or adds it when unknown", () => {
    const a = s("a");
    const b = s("b");
    const a2 = s("a", { position: { x: 5, y: 6 }, done: true });
    expect(reduce([a, b], { type: "session_updated", session: a2 })).toEqual([a2, b]);
    expect(reduce([b], { type: "session_updated", session: a2 })).toEqual([b, a2]);
  });

  it("drops the session on session_removed", () => {
    const a = s("a");
    const b = s("b");
    expect(reduce([a, b], { type: "session_removed", id: "a" })).toEqual([b]);
  });

  it("ignores event types it doesn't know (from a newer rlyehd)", () => {
    const state = [s("a")];
    const future = { type: "session_moved", id: "a", to: 3 } as unknown as Event;
    expect(reduce(state, future)).toBe(state);
  });

  it("leaves the state unchanged for an unknown id", () => {
    const state = [s("a"), s("b")];
    expect(reduce(state, { type: "state_changed", id: "zz", state: "working" })).toBe(state);
    expect(reduce(state, { type: "session_removed", id: "zz" })).toBe(state);
  });
});

describe("moves", () => {
  const at = (x: number, y: number): Pos => ({ x, y });
  const updated = (id: string, position: Pos | null): Event => ({ type: "session_updated", session: s(id, { position }) });

  it("shows a move over rlyehd's position, and leaves rlyehd's own list as it is", () => {
    const own = [s("a", { position: at(1, 1) }), s("b"), s("c", { position: at(3, 3) })];
    const shown = withMoves(own, new Map([["a", at(5, 5)], ["b", at(6, 6)], ["c", at(3, 3)], ["gone", at(9, 9)]]));
    expect(shown).toEqual([{ ...own[0], position: at(5, 5) }, { ...own[1], position: at(6, 6) }, own[2]]);
    expect(own.map((x) => x.position)).toEqual([at(1, 1), null, at(3, 3)]);
    // Unmoved sessions stay the same objects, so their cards don't re-render.
    expect(shown[2]).toBe(own[2]);
    expect(withMoves(own, new Map())).toBe(own);
  });

  it("confirm: only an update with exactly that position ends a move", () => {
    const moves: Moves = new Map([["a", at(5, 5)], ["b", at(6, 6)]]);
    for (const ev of [
      updated("a", null),
      updated("a", at(1, 1)),
      updated("a", at(5, 6)),
      updated("c", at(5, 5)),
      { type: "state_changed", id: "a", state: "working" },
    ] as Event[]) expect(confirmMoves(moves, ev)).toBe(moves);
    expect([...confirmMoves(moves, updated("a", at(5, 5)))]).toEqual([["b", at(6, 6)]]);
    // Announced again after a reconnect: that confirms it as well.
    expect([...confirmMoves(moves, { type: "session_added", session: s("b", { position: at(6, 6) }) })]).toEqual([["a", at(5, 5)]]);
    expect([...confirmMoves(moves, { type: "session_removed", id: "a" })]).toEqual([["b", at(6, 6)]]);
    expect(moves.size).toBe(2);
  });

  it("supersede: neither the echo nor the failure of an older move ends a newer one", () => {
    const older = at(5, 5);
    const moves: Moves = new Map([["a", older], ["a", at(7, 7)]]);
    expect(confirmMoves(moves, updated("a", at(5, 5)))).toBe(moves);
    expect(dropMoves(moves, new Map([["a", older]]))).toBe(moves);
    // Also when the newer one goes to the same place: its own save may still succeed.
    const same: Moves = new Map([["a", at(5, 5)]]);
    expect(dropMoves(same, new Map([["a", older]]))).toBe(same);
  });

  it("fail: rlyehd's own position shows again", () => {
    const own = [s("a", { position: at(1, 1) }), s("b")];
    const failed = new Map([["a", at(5, 5)]]);
    const moves: Moves = new Map([...failed, ["b", at(6, 6)]]);
    const left = dropMoves(moves, failed);
    expect(withMoves(own, left).map((x) => x.position)).toEqual([at(1, 1), at(6, 6)]);
    expect(dropMoves(moves, new Map())).toBe(moves);
  });
});

describe("sessionLabels", () => {
  it("labels a shell session that runs claude as Claude", () => {
    expect(sessionLabels(s("r", { agent: "shell", running: "claude" })).agent).toBe("Claude");
  });

  it("keeps the agent label next to the state, also when the session needs you", () => {
    expect(sessionLabels(s("a", { agent: "claude", state: "needs_you" }))).toEqual({
      agent: "Claude",
      state: "needs you",
      needsYou: true,
    });
    // A question in plain text, also while another session's message is worked on.
    for (const state of ["idle", "working"] as const)
      expect(sessionLabels(s("q", { agent: "claude", state, question: { line: "Which?", text: "Which?", context: null } }))).toEqual({
        agent: "Claude",
        state: "needs you",
        needsYou: true,
      });
    expect(sessionLabels(s("b", { agent: "shell", state: "idle" }))).toEqual({ agent: "Shell", state: "idle", needsYou: false });
    expect(sessionLabels(s("c", { agent: "claude", state: "working" })).state).toBe("working");
    expect(sessionLabels(s("d", { agent: "claude", state: "unknown" })).state).toBe("starting");
  });
});

describe("registered questions", () => {
  const plain = { line: "Go on?", text: "Go on?", context: null };
  const asked = (...stages: AskedStage[]) => stages.map((stage, i) => ({ number: i + 1, text: "Which?", steps: [], about: null, about_name: null, at: 1, stage, context: null }));
  const cases: [AskedStage[], boolean][] = [
    [["writing"], false],
    [["open"], true],
    [["replied"], false],
    [["replied", "open", "writing"], true],
  ];

  it("need you only once one is open, unless a plain question is open beside them", () => {
    for (const [stages, open] of cases)
      for (const state of ["idle", "working"] as const) {
        expect(shownState(s("a", { state, asked: asked(...stages) }))).toBe(open ? "needs_you" : state);
        expect(shownState(s("a", { state, question: plain, asked: asked(...stages) }))).toBe("needs_you");
      }
    expect(shownState(s("a", { state: "needs_you", asked: asked("replied") }))).toBe("needs_you");
  });
});

describe("serviceUnreachable", () => {
  it("says it in plain words; the binary name and error are only in the details", () => {
    const st = serviceUnreachable("connect /x/rlyehd.sock: No such file");
    expect(st.message).toBe("Can't reach the session service. Trying again…");
    expect(st.message).not.toMatch(/rlyehd/);
    expect(st.details).toBe("rlyehd: connect /x/rlyehd.sock: No such file");
  });
});

it("a background dialog of an idle session needs you", () => {
  expect(shownState(s("a", { state: "idle", dialogs: 1 }))).toBe("needs_you");
  expect(shownState(s("a", { state: "idle", dialogs_in_terminal: 1 }))).toBe("needs_you");
});
