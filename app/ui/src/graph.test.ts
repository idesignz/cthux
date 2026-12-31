import { describe, expect, it } from "vitest";
import { newChildPosition, toFlow } from "./graph";
import { CARD, GAP, LIVE } from "./layout";
import type { SessionInfo, WorkspaceInfo } from "./protocol";

const W1: WorkspaceInfo = { id: "w1", name: "One", folder: "/w1", tidy: false };

const s = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/tmp", state: "idle", socket: "/x", agent_session_id: null,
  workspace: "w1", parent: null, position: { x: 0, y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});

describe("newChildPosition", () => {
  const list = [s("p", { position: { x: 100, y: 50 } }), s("other", { position: { x: 900, y: 0 } }), s("far", { workspace: "w2", parent: "p" })];

  it("is below the parent, beside its other children", () => {
    expect(newChildPosition(list, W1, "p")).toEqual({ x: 100, y: 50 + CARD.h + GAP });
    // Also beside one that has no saved position yet.
    const kids = [...list, s("a", { parent: "p", position: { x: 100, y: 400 } }), s("b", { parent: "p", position: null })];
    expect(newChildPosition(kids, W1, "p")).toEqual({ x: 100 + 2 * (CARD.w + GAP), y: 50 + CARD.h + GAP });
  });

  it("is the workspace's own to give when it is arranged, and needs the parent there", () => {
    expect(newChildPosition(list, { ...W1, tidy: true }, "p")).toBeNull();
    expect(newChildPosition(list, W1, "far")).toBeNull();
  });
});

describe("toFlow", () => {
  it("includes only the workspace's sessions", () => {
    const { nodes } = toFlow([s("a"), s("b", { workspace: "w2" })], W1, new Set(), null);
    expect(nodes.map((n) => n.id)).toEqual(["a"]);
  });

  it("builds edges from parent, dropping other-workspace and missing parents", () => {
    const { edges } = toFlow(
      [s("p", { position: { x: 0, y: 0 } }), s("c", { parent: "p", position: { x: 0, y: 200 } }),
       s("x", { parent: "o", position: { x: 500, y: 0 } }), s("y", { parent: "gone", position: { x: 900, y: 0 } }),
       s("o", { workspace: "w2" })],
      W1, new Set(), null);
    expect(edges).toEqual([{ id: "p->c", source: "p", target: "c", rail: null, root: 0, state: "idle" }]);
  });

  it("a_line_has_the_state_of_the_child's_eye", () => {
    const states = (c: Partial<SessionInfo>) => toFlow([s("p", { state: "working" }), s("c", { parent: "p", ...c })], W1, new Set(), null).edges.map((e) => e.state);
    expect(states({ state: "idle" })).toEqual(["idle"]);
    // An open question in plain text: its state is still idle.
    expect(states({ state: "idle", question: { line: "Which?", text: "Which?", context: null } })).toEqual(["needs_you"]);
  });

  it("roots_follow_the_children_on_screen", () => {
    const kid = (id: string, x: number) => s(id, { parent: "p", position: { x, y: 400 } });
    const roots = (list: SessionInfo[]) => Object.fromEntries(toFlow(list, W1, new Set(), null).edges.map((e) => [e.target, e.root]));
    expect(roots([s("p"), kid("c", 300), kid("a", 600), kid("b", 0)])).toEqual({ b: -9, c: 0, a: 9 });
    // On top of each other: by id.
    expect(roots([s("p"), kid("z", 300), kid("y", 300)])).toEqual({ y: -4.5, z: 4.5 });
  });

  it("sizes live nodes LIVE and others CARD, and marks selection", () => {
    const { nodes } = toFlow([s("a"), s("b", { position: { x: 900, y: 0 } })], W1, new Set(["a"]), "b");
    expect(nodes[0]).toMatchObject({ width: LIVE.w, height: LIVE.h, data: { live: true, selected: false } });
    expect(nodes[1]).toMatchObject({ width: CARD.w, height: CARD.h, data: { live: false, selected: true } });
  });

  it.each([false, true])("lays terminals of another size out without overlap (arranged: %s)", (tidy) => {
    const size = { w: 1280, h: 800 };
    const list = [s("p"), s("a", { parent: "p", position: { x: 0, y: 144 } }), s("b", { parent: "p", position: { x: 252, y: 144 } })];
    const { nodes } = toFlow(list, { ...W1, tidy }, new Set(["a", "p"]), null, Infinity, size);
    expect(nodes.map((n) => [n.width, n.height])).toEqual([[1280, 800], [1280, 800], [CARD.w, CARD.h]]);
    for (const m of nodes)
      for (const n of nodes) {
        if (m.id >= n.id) continue;
        const apart = m.position.x + m.width <= n.position.x || n.position.x + n.width <= m.position.x || m.position.y + m.height <= n.position.y || n.position.y + n.height <= m.position.y;
        expect(apart, `${m.id} and ${n.id}`).toBe(true);
      }
  });

  it("places sessions without a position, not on top of another node", () => {
    const { nodes } = toFlow(
      [s("a"), s("b", { position: null }), s("c", { position: null }), s("d", { position: null, parent: "a" })],
      W1, new Set(), null);
    const pos = nodes.map((n) => `${n.position.x},${n.position.y}`);
    expect(new Set(pos).size).toBe(4);
    const b = nodes.find((n) => n.id === "b")!;
    expect(b.position).not.toEqual({ x: 0, y: 0 });
  });

  it("position includes the room open terminals take, data.home does not", () => {
    const sessions = [s("a"), s("b", { position: { x: 252, y: 0 } }), s("c", { position: { x: 0, y: 900 } })];
    const at = (live: string[]) => toFlow(sessions, W1, new Set(live), null).nodes.map((n) => [n.id, n.position, n.data.home]);
    expect(at(["a"])).toEqual([
      ["a", { x: 0, y: 0 }, { x: 0, y: 0 }],
      ["b", { x: 752, y: 0 }, { x: 252, y: 0 }],
      ["c", { x: 0, y: 900 }, { x: 0, y: 900 }],
    ]);
    expect(at([]).map(([, position, home]) => [position, home])).toEqual(sessions.map((x) => [x.position, x.position]));
  });

  it("a first place is a home: the same whatever is open", () => {
    const sessions = [s("a"), s("b", { position: null, parent: "a" }), s("c", { position: null, parent: "a" }), s("d", { position: null })];
    const homes = (live: string[]) => toFlow(sessions, W1, new Set(live), null).nodes.map((n) => n.data.home);
    expect(homes(["a"])).toEqual(homes([]));
    expect(homes([])[1]).toEqual({ x: 0, y: CARD.h + GAP });
  });

  describe("tidy_workspace_uses_the_tidy_layout", () => {
    const TIDY = { ...W1, tidy: true };
    // Placed by hand, a to c from left to right.
    const tree = [
      s("main", { position: { x: 40, y: 700 } }),
      s("c", { parent: "main", position: { x: 610, y: 20 } }),
      s("a", { parent: "main", position: { x: -30, y: 40 } }),
      s("b", { parent: "main", position: { x: 300, y: 0 } }),
    ];
    const at = (ws: WorkspaceInfo, live: string[] = [], sessions = tree) =>
      Object.fromEntries(toFlow(sessions, ws, new Set(live), null).nodes.map((n) => [n.id, n.position]));

    it("rows when tidy, the saved positions when free", () => {
      expect(at(TIDY)).toEqual({ main: { x: 252, y: 0 }, a: { x: 0, y: 192 }, b: { x: 252, y: 192 }, c: { x: 504, y: 192 } });
      expect(at(W1)).toEqual(Object.fromEntries(tree.map((x) => [x.id, x.position])));
    });

    it("open terminals count at their size; the home is the place shown", () => {
      expect(at(TIDY, ["b"])).toEqual({ main: { x: 502, y: 0 }, a: { x: 0, y: 192 }, b: { x: 252, y: 192 }, c: { x: 1004, y: 192 } });
      for (const n of toFlow(tree, TIDY, new Set(["b"]), null).nodes) expect(n.data.home).toEqual(n.position);
    });

    it("only an arranged workspace wraps", () => {
      const four = [...tree, s("d", { parent: "main", position: { x: 900, y: 0 } })];
      const rails = (ws: WorkspaceInfo) => Object.fromEntries(toFlow(four, ws, new Set(), null, 3).edges.map((e) => [e.target, e.rail]));
      expect(rails(TIDY)).toEqual({ a: null, b: null, c: null, d: -378 });
      expect(rails(W1)).toEqual({ a: null, b: null, c: null, d: null });
    });

    it("lines to further rows start left of the others", () => {
      const more = [...tree, ...["d", "e", "f", "g"].map((id, i) => s(id, { parent: "main", position: { x: 900 + i, y: 0 } }))];
      const roots = toFlow(more, TIDY, new Set(), null, 3).edges;
      expect([...roots].sort((x, y) => x.root - y.root).map((e) => e.target)).toEqual(["g", "d", "e", "f", "a", "b", "c"]);
    });

    it("a parent on another canvas makes a root", () => {
      const far = [...tree, s("o", { workspace: "w2" }), s("x", { parent: "o", position: { x: 2000, y: 0 } })];
      expect(at(TIDY, [], far).x).toEqual({ x: 724 + 96, y: 0 });
    });
  });
});
