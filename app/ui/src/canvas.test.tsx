// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { NodeChangeset, type FinalConnectionState, type ReactFlowProps, type Viewport } from "@xyflow/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { attach, completePath, createSession, createWorkspace, detach, homeDir, listIssues, listWorkspaces, notify, pickFolder, setParent, setPosition, setTidy } from "./bridge";
import { LEGEND_KEY } from "./CanvasCorner";
import { FolderField } from "./FolderField";
import { CARD, LIVE } from "./layout";
import { PANEL_WIDTH } from "./MessagePanel";
import type { BriefInfo, CreateError, Event, MessageInfo, SessionInfo, WorkspaceInfo } from "./protocol";
// @ts-expect-error: no @types/node in the app (as in vite.config.ts); vitest stubs CSS imports, even ?raw.
import { readFileSync } from "node:fs";
import { fitViewport } from "./view";

// The props React Flow last rendered with, so a test can play the parts of a
// gesture jsdom can't perform (a connection drag, a node drag), spies on
// the viewport calls the canvas makes (they still run), and a zoom or a pan
// as the user's fingers would set it.
const rf = vi.hoisted(() => ({
  props: null as ReactFlowProps | null,
  renders: 0,
  setCenter: vi.fn(),
  fitView: vi.fn(),
  zoomTo: (_zoom: number) => {},
  viewTo: (_v: Viewport) => {},
  viewport: (): Viewport => ({ x: 0, y: 0, zoom: 1 }),
}));
vi.mock("@xyflow/react", async (orig) => {
  const m = await orig<typeof import("@xyflow/react")>();
  const { createElement } = await import("react");
  const Spy = (p: Parameters<typeof m.ReactFlow>[0]) => {
    rf.props = p as ReactFlowProps;
    rf.renders++;
    return createElement(m.ReactFlow, p);
  };
  type Instance = ReturnType<typeof m.useReactFlow>;
  const wrapped = new WeakMap<Instance, Instance>();
  const useReactFlow = (() => {
    const inst = m.useReactFlow();
    let w = wrapped.get(inst);
    if (!w) {
      w = {
        ...inst,
        setCenter: (...a: Parameters<Instance["setCenter"]>) => (rf.setCenter(...a), inst.setCenter(...a)),
        fitView: (...a: Parameters<Instance["fitView"]>) => (rf.fitView(...a), inst.fitView(...a)),
      };
      wrapped.set(inst, w);
    }
    rf.viewTo = (v) => void inst.setViewport(v);
    rf.zoomTo = (zoom) => rf.viewTo({ x: 0, y: 0, zoom });
    rf.viewport = () => inst.getViewport();
    return w;
  }) as typeof m.useReactFlow;
  return { ...m, ReactFlow: Spy, useReactFlow };
});

const fake = vi.hoisted(() => ({
  sessions: [] as SessionInfo[],
  workspaces: [] as WorkspaceInfo[],
  /** Sends an rlyehd event to the app. */
  emit: (_ev: Event) => {},
}));
vi.mock("./bridge", () => ({
  watchUpdate: vi.fn(async () => {}),
  checkForUpdate: vi.fn(),
  installUpdate: vi.fn(),
  cancelUpdate: vi.fn(),
  isCreateError: (e: unknown) => typeof e === "object" && e !== null && "code" in e && "message" in e,
  listSessions: vi.fn(async () => fake.sessions),
  listWorkspaces: vi.fn(async () => fake.workspaces),
  subscribe: vi.fn(async (on: (ev: Event) => void) => {
    fake.emit = on;
    for (const session of fake.sessions) on({ type: "session_added", session });
    for (const workspace of fake.workspaces) on({ type: "workspace_added", workspace });
  }),
  termStyle: vi.fn(async () => null),
  homeDir: vi.fn(async () => "/h"),
  createSession: vi.fn(),
  createWorkspace: vi.fn(),
  setPosition: vi.fn(async () => {}),
  setDone: vi.fn(async () => {}),
  setTitle: vi.fn(async () => {}),
  setUnsent: vi.fn(async () => {}),
  setParent: vi.fn(async () => {}),
  setTidy: vi.fn(async () => {}),
  completePath: vi.fn(),
  repoAddress: vi.fn(async () => null),
  pickFolder: vi.fn(async () => null),
  attach: vi.fn(async () => 1),
  detach: vi.fn(),
  termInput: vi.fn(),
  termResize: vi.fn(),
  termAck: vi.fn(),
  inputSeen: vi.fn(async () => {}),
  clipboardWrite: vi.fn(),
  openLink: vi.fn(),
  notify: vi.fn(async () => {}),
  listIssues: vi.fn(async (workspace: string) => ({ workspace, issues: [] })),
  getLinear: vi.fn(async () => ({ state: "not_connected" })),
  getBriefSettings: vi.fn(async () => ({ writer: "apple", apple_problem: null })),
  setBriefWriter: vi.fn(async () => {}),
  acceptSuggestion: vi.fn(async () => {}),
  dismissSuggestion: vi.fn(async () => {}),
  refreshBrief: vi.fn(async () => {}),
  unlinkIssue: vi.fn(async () => {}),
  dismissQuestion: vi.fn(async () => {}),
}));

/** The sessions whose labels were made: once per render of a session's node. */
const labelled = vi.hoisted(() => ({ ids: [] as string[] }));
vi.mock("./sessions", async (orig) => {
  const m = await orig<typeof import("./sessions")>();
  return { ...m, sessionLabels: (s: SessionInfo) => (labelled.ids.push(s.id), m.sessionLabels(s)) };
});

/** Every mounted test terminal's focus(). */
const termFocus = vi.hoisted(() => vi.fn());
vi.mock("./engine", () => ({
  savedEngine: () => "xterm",
  saveEngine: () => {},
  prepareEngine: () => Promise.resolve(),
  termOptions: () => ({
    fontSize: 13,
    fontFamily: "Menlo",
    theme: { background: "#000", foreground: "#fff", cursor: "#0f0", selectionBackground: "#333" },
    scrollback: 100,
    cursorBlink: false,
  }),
  createTerminal: () => ({
    engine: "xterm",
    cols: 80,
    rows: 24,
    open() {},
    fit() {},
    write(_d: Uint8Array, parsed?: () => void) {
      parsed?.();
    },
    paste() {},
    focus: termFocus,
    hasSelection: () => false,
    getSelection: () => "",
    onData: () => ({ dispose() {} }),
    onResize: () => ({ dispose() {} }),
    setKeyHandler() {},
    setLinkHandler() {},
    dispose() {},
  }),
}));

const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };

const sess = (id: string, over: Partial<SessionInfo> = {}): SessionInfo => ({
  id,
  name: id,
  agent: "shell",
  cwd: "/w",
  state: "idle",
  socket: `/s/${id}.sock`,
  agent_session_id: null,
  workspace: "default",
  parent: null,
  position: { x: 0, y: 0 },
  done: false,
  agent_cwd: null,
  activity: null,
  running: null,
  agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [],
  ...over,
});

const nodeEl = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`);
const cardOf = (id: string) => nodeEl(id)!.querySelector<HTMLElement>(".session-card")!;
/** Where React Flow shows a node, in canvas pixels (jsdom leaves out a zero y). */
const shownAt = (id: string) => {
  const [, x, y = "0"] = /translate\((-?[\d.]+)px(?:, (-?[\d.]+)px)?\)/.exec(nodeEl(id)!.style.transform)!;
  return [Number(x), Number(y)];
};

async function renderApp(sessions: SessionInfo[], workspaces: WorkspaceInfo[] = [HOME]) {
  fake.sessions = sessions;
  fake.workspaces = workspaces;
  render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".react-flow__node")).toHaveLength(
    sessions.filter((s) => (s.workspace ?? "default") === (localStorage.getItem("cthux.workspace") ?? workspaces[0]?.id ?? "default")).length,
  ));
}

/**
 * What React Flow passes `onConnectEnd` for a drag from `from` released over
 * `target`; `toNode` is the node whose handle was within the connection radius.
 */
const released = (from: string, target: Element, clientX = 300, clientY = 400, toNode: string | null = null) =>
  [
    { target, clientX, clientY } as unknown as MouseEvent,
    { fromNode: { id: from }, toNode: toNode && { id: toNode }, isValid: null } as unknown as FinalConnectionState,
  ] as const;

/**
 * A mouse press as WebKit delivers it: with a `view`, so React Flow's drag
 * handler (d3-drag) runs and stops the mousedown's propagation, as in the
 * app. (jsdom refuses its own window as `view` in the init, hence the define.)
 */
function press(el: Element, opts: { metaKey?: boolean; from?: [number, number]; to?: [number, number] } = {}) {
  const [fx, fy] = opts.from ?? [10, 10];
  const [tx, ty] = opts.to ?? [fx, fy];
  const fire = (type: "mouseDown" | "mouseUp" | "click", clientX: number, clientY: number) => {
    const ev = createEvent[type](el, { button: 0, metaKey: opts.metaKey ?? false, clientX, clientY });
    Object.defineProperty(ev, "view", { value: window });
    fireEvent(el, ev);
  };
  fire("mouseDown", fx, fy);
  fire("mouseUp", tx, ty);
  fire("click", tx, ty);
}

const cmd = (key: string, code = key) => fireEvent.keyDown(document.body, { key, code, metaKey: true });
const flush = () => act(() => new Promise((r) => setTimeout(r, 20)));

/**
 * Numbers attachments; returns the sessions with an attachment open now
 * (attached and not yet detached), in attach order.
 */
function trackClients(): () => string[] {
  const opened = new Map<number, string>();
  vi.mocked(attach).mockImplementation(async (id) => {
    const h = opened.size + 1;
    opened.set(h, id);
    return h;
  });
  return () => {
    const closed = new Set(vi.mocked(detach).mock.calls.map((c) => c[0]));
    return [...opened].filter(([h]) => !closed.has(h)).map(([, id]) => id);
  };
}

/** The system's "reduce motion": on for every test that doesn't watch a slide, so each step is immediate. */
const reduceMotion = (reduce: boolean) =>
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: reduce && query === "(prefers-reduced-motion: reduce)" }));

beforeEach(() => {
  localStorage.clear();
  // One long row, as these trees are laid out; wrapping has its own tests (tidy, settings).
  localStorage.setItem("cthux.perRow", "all");
  vi.clearAllMocks();
  reduceMotion(true);
  vi.mocked(attach).mockImplementation(async () => 1);
  rf.props = null;
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("canvas", () => {
  it("cards_never_attach", async () => {
    const list = Array.from({ length: 25 }, (_, i) => sess(`s${i}`, { position: { x: (i % 5) * 260, y: Math.floor(i / 5) * 130 } }));
    await renderApp(list);
    expect(document.querySelectorAll(".session-card")).toHaveLength(25);
    expect(attach).not.toHaveBeenCalled();

    fireEvent.click(cardOf("s7"), { metaKey: true });
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));
    expect(vi.mocked(attach).mock.calls[0][0]).toBe("s7");
    await act(() => new Promise((r) => setTimeout(r, 30)));
    expect(attach).toHaveBeenCalledTimes(1);
    expect(JSON.parse(localStorage.getItem("cthux.live.default")!)).toEqual(["s7"]);
  });

  it("double_click_on_a_card_opens_it_live", async () => {
    await renderApp([sess("a"), sess("b", { position: { x: 400, y: 0 } })]);
    fireEvent.doubleClick(cardOf("a"));
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));
    expect(vi.mocked(attach).mock.calls[0][0]).toBe("a");
    expect(nodeEl("a")!.querySelector(".live-body")).not.toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("open_button_on_a_card_opens_it_live", async () => {
    await renderApp([sess("a")]);
    fireEvent.click(within(cardOf("a")).getByRole("button", { name: "Open terminal" }));
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));
    expect(nodeEl("a")!.querySelector(".live-body")).not.toBeNull();
    await act(() => new Promise((r) => setTimeout(r, 30)));
    expect(attach).toHaveBeenCalledTimes(1);
  });

  it("close_button_on_a_live_header_turns_it_back_into_a_card", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a")]);
    await waitFor(() => expect(clients()).toEqual(["a"]));
    const header = nodeEl("a")!.querySelector(".live-header") as HTMLElement;
    fireEvent.click(within(header).getByRole("button", { name: "Close terminal" }));
    await waitFor(() => expect(clients()).toEqual([]));
    expect(nodeEl("a")!.querySelector(".live-body")).toBeNull();
    expect(cardOf("a")).toBeTruthy();
  });

  it("live_node_marks_terminal_nodrag_nopan", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { position: { x: 900, y: 0 } })]);
    await waitFor(() => expect(document.querySelector(".term-host")).not.toBeNull());
    expect(document.querySelectorAll(".term-host")).toHaveLength(1);
    const body = document.querySelector(".term-host")!.parentElement!;
    const header = nodeEl("a")!.querySelector(".live-header")!;
    for (const c of ["nodrag", "nopan"]) {
      expect(body.classList.contains(c)).toBe(true);
      expect(header.classList.contains(c)).toBe(false);
    }
  });

  describe("the wheel", () => {
    /** Two live terminals, `a` with the keyboard, and what the wheel does to each and to the view. */
    async function twoTerminals() {
      localStorage.setItem("cthux.live.default", JSON.stringify(["a", "b"]));
      await renderApp([sess("a"), sess("b", { position: { x: 900, y: 0 } })]);
      await waitFor(() => expect(document.querySelectorAll(".term-host")).toHaveLength(2));
      const hostOf = (id: string) => nodeEl(id)!.querySelector(".term-host")!;
      fireEvent.mouseDown(hostOf("a"));
      await waitFor(() => expect(hostOf("a").parentElement!.classList.contains("nowheel")).toBe(true));
      act(() => rf.viewTo({ x: 0, y: 0, zoom: 1 }));
      const seen: string[] = [];
      for (const id of ["a", "b"]) hostOf(id).addEventListener("wheel", () => seen.push(id));
      /** A wheel event at time `at` (ms); whether the browser's own scroll or zoom was prevented. */
      const wheel = (target: Element, at: number, init: WheelEventInit = {}) => {
        const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 40, ...init });
        Object.defineProperty(e, "timeStamp", { value: at });
        act(() => void target.dispatchEvent(e));
        return e.defaultPrevented;
      };
      return { hostOf, seen, wheel, pane: document.querySelector(".react-flow__pane")! };
    }

    it("scrolls the focused terminal, not the canvas", async () => {
      const { hostOf, seen, wheel } = await twoTerminals();
      wheel(hostOf("a"), 1e6);
      expect(seen).toEqual(["a"]);
      expect(rf.viewport()).toEqual({ x: 0, y: 0, zoom: 1 });
    });

    it("moves the canvas over a terminal that isn't focused, as over the empty canvas", async () => {
      const { hostOf, seen, wheel, pane } = await twoTerminals();
      wheel(pane, 1e6, { deltaX: 10 });
      const moved = rf.viewport();
      expect(moved.y).toBeLessThan(0);
      act(() => rf.viewTo({ x: 0, y: 0, zoom: 1 }));
      expect(wheel(hostOf("b"), 2e6, { deltaX: 10 })).toBe(true);
      expect(rf.viewport()).toEqual(moved);
      expect(seen).toEqual([]);
    });

    it("zooms the canvas when pinching over a terminal that isn't focused", async () => {
      const { hostOf, seen, wheel } = await twoTerminals();
      expect(wheel(hostOf("b"), 1e6, { ctrlKey: true, deltaY: -10 })).toBe(true);
      expect(rf.viewport().zoom).toBeGreaterThan(1);
      expect(seen).toEqual([]);
    });

    it("stays with the canvas when the focused terminal comes under the pointer, until it pauses", async () => {
      const { hostOf, seen, wheel, pane } = await twoTerminals();
      wheel(pane, 1e6);
      const { y } = rf.viewport();
      wheel(hostOf("a"), 1e6 + 100);
      wheel(hostOf("a"), 1e6 + 200); // each event carries it on
      expect(rf.viewport().y).toBeCloseTo(3 * y);
      expect(seen).toEqual([]);
      wheel(hostOf("a"), 1e6 + 1000);
      expect(rf.viewport().y).toBeCloseTo(3 * y);
      expect(seen).toEqual(["a"]);
    });

    it("scrolls the canvas over every terminal once none is focused", async () => {
      const { hostOf, seen, wheel, pane } = await twoTerminals();
      fireEvent.click(pane);
      await waitFor(() => expect(document.querySelector(".nowheel")).toBeNull());
      wheel(hostOf("a"), 1e6);
      expect(rf.viewport().y).toBeLessThan(0);
      expect(seen).toEqual([]);
    });
  });

  it("connect_end_on_pane_opens_dialog_with_parent_defaults", async () => {
    await renderApp([sess("p1", { name: "main", agent: "claude", cwd: "/w", agent_cwd: "/w/x" })]);
    const pane = document.querySelector(".react-flow__pane")!;
    act(() => rf.props!.onConnectEnd!(...released("p1", pane)));

    const dialog = await screen.findByRole("form", { name: "New session" });
    expect(within(dialog).getByRole("heading").textContent).toBe("New session from main");
    expect(within(dialog).getByRole("radio", { name: "Claude" }).getAttribute("aria-checked")).toBe("true");
    expect((within(dialog).getByLabelText("Folder") as HTMLInputElement).value).toBe("/w/x");

    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("form", { name: "New session" })).toBeNull();
    expect(createSession).not.toHaveBeenCalled();
  });

  describe("connecting two sessions", () => {
    const line = () => [
      sess("top"),
      sess("mid", { parent: "top", position: { x: 0, y: 200 } }),
      sess("low", { parent: "mid", position: { x: 0, y: 400 } }),
      sess("q", { position: { x: 400, y: 0 } }),
    ];
    const drop = (from: string, on: Element) => act(() => rf.props!.onConnectEnd!(...released(from, on)));
    const label = () => document.querySelector<HTMLElement>(".connect-label")!;

    it("a_drop_on_a_card_or_a_terminal_connects", async () => {
      await renderApp(line());
      drop("low", cardOf("q").querySelector(".node-name")!);
      expect(vi.mocked(setParent).mock.calls).toEqual([["q", "low"]]);
      expect(screen.queryByRole("form", { name: "New session" })).toBeNull();
      fireEvent.click(within(cardOf("q")).getByRole("button", { name: "Open terminal" }));
      await waitFor(() => expect(nodeEl("q")!.querySelector(".live-body")).not.toBeNull());
      drop("top", nodeEl("q")!.querySelector(".live-body")!);
      expect(vi.mocked(setParent).mock.calls.slice(1)).toEqual([["q", "top"]]);
    });

    it("a_drop_that_would_change_nothing_or_make_a_loop_sends_nothing", async () => {
      await renderApp(line());
      const q = cardOf("q");
      drop("mid", cardOf("mid"));
      drop("mid", cardOf("low"));
      drop("low", cardOf("top"));
      act(() => fake.emit({ type: "session_removed", id: "q" }));
      drop("top", q);
      expect(setParent).not.toHaveBeenCalled();
      expect(screen.queryByRole("form", { name: "New session" })).toBeNull();
    });

    it("the_card_under_the_pointer_says_what_a_drop_does", async () => {
      await renderApp(line());
      const marks = () =>
        [...document.querySelectorAll("[data-drop-over], [data-drop-blocked]")].map((el) => [
          el.getAttribute("data-session-drop"),
          el.hasAttribute("data-drop-blocked") ? "blocked" : "over",
        ]);
      const over = (el: Element) => fireEvent.pointerMove(el, { clientX: 50, clientY: 60 });
      over(cardOf("q"));
      expect([marks(), label().hidden]).toEqual([[], true]);

      act(() => rf.props!.onConnectStart!({} as MouseEvent, { nodeId: "low", handleId: null, handleType: "source" }));
      const renders = labelled.ids.length;
      over(cardOf("q").querySelector(".node-name")!);
      expect([marks(), label().hidden, label().textContent]).toEqual([[["q", "over"]], false, "Child of low"]);
      over(cardOf("top"));
      expect([marks(), label().hidden, label().textContent]).toEqual([[["top", "blocked"]], false, "low is below top already"]);
      for (const nothing of [cardOf("low"), document.querySelector(".react-flow__pane")!]) {
        over(nothing);
        expect([marks(), label().hidden]).toEqual([[], true]);
      }
      expect(labelled.ids.length).toBe(renders);

      over(cardOf("q"));
      drop("low", cardOf("q"));
      over(cardOf("q"));
      expect([marks(), label().hidden]).toEqual([[], true]);
    });

    it("a_refusal_says_why", async () => {
      await renderApp(line());
      vi.mocked(setParent).mockRejectedValueOnce({ code: "bad_request", message: "It has ended.", suggestion: null });
      drop("top", cardOf("q"));
      const dialog = await screen.findByRole("dialog", { name: "Can't connect q to top" });
      expect(within(dialog).getByText("It has ended.")).toBeTruthy();
      fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    it("the_history_of_parent_and_child_disconnects_them", async () => {
      await renderApp(line());
      const open = (id: string, a: string, b: string) =>
        act(() => rf.props!.onEdgeClick!({} as never, { id, source: a, target: b, data: { a, b } } as never));
      open("mid->low", "mid", "low");
      const panel = () => within(screen.getByRole("complementary", { name: "Messages" }));
      const button = panel().getByRole("button", { name: "Disconnect" });
      expect(button.title).toBe("low will have no parent.");
      fireEvent.click(button);
      expect(vi.mocked(setParent).mock.calls).toEqual([["low", null]]);
      // The panel stays, with nothing left to disconnect.
      act(() => fake.emit({ type: "session_updated", session: { ...line()[2], parent: null } }));
      await waitFor(() => expect(panel().queryByRole("button", { name: "Disconnect" })).toBeNull());
      expect(document.querySelector('.react-flow__edge[data-id="mid->low"]')).toBeNull();
      // A faint line isn't a connection.
      open("ghost:low|q", "low", "q");
      expect(panel().queryByRole("button", { name: "Disconnect" })).toBeNull();
    });
  });

  it("create_from_connect_end_sends_workspace_parent_and_rounded_position", async () => {
    const parent = sess("p1", { name: "main", agent: "shell", cwd: "/w/y" });
    await renderApp([parent]);
    vi.mocked(createSession).mockResolvedValue(sess("c1", { name: "kid", parent: "p1", position: { x: 1, y: 2 } }));
    act(() => rf.props!.onConnectEnd!(...released("p1", document.querySelector(".react-flow__pane")!, 300.6, 400.2)));
    const dialog = await screen.findByRole("form", { name: "New session" });
    expect(within(dialog).getByRole("radio", { name: "Shell" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: "kid" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    const [name, agent, cwd, opts] = vi.mocked(createSession).mock.calls[0];
    expect([name, agent, cwd]).toEqual(["kid", "shell", "/w/y"]);
    expect(opts).toMatchObject({ workspace: "default", parent: "p1" });
    expect(Number.isInteger(opts!.x) && Number.isInteger(opts!.y)).toBe(true);
    await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
  });

  it("name_taken_offers_the_suggestion", async () => {
    await renderApp([sess("p1")]);
    vi.mocked(createSession).mockRejectedValueOnce({ code: "name_taken", message: "taken", suggestion: "kid-2" });
    act(() => rf.props!.onConnectEnd!(...released("p1", document.querySelector(".react-flow__pane")!)));
    const dialog = await screen.findByRole("form", { name: "New session" });
    fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: "kid" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    fireEvent.click(await within(dialog).findByRole("button", { name: "Use kid-2" }));
    expect((within(dialog).getByLabelText("Name") as HTMLInputElement).value).toBe("kid-2");
  });

  it("cmd_t_opens_root_dialog_with_workspace_defaults", async () => {
    await renderApp([sess("a", { agent: "shell" })]);
    fireEvent.keyDown(document.body, { key: "t", code: "KeyT", metaKey: true });
    const dialog = await screen.findByRole("form", { name: "New session" });
    expect(within(dialog).getByRole("heading").textContent).toBe("New session");
    expect(within(dialog).getByRole("radio", { name: "Claude" }).getAttribute("aria-checked")).toBe("true");
    expect((within(dialog).getByLabelText("Folder") as HTMLInputElement).value).toBe("/h");
  });

  it("drag_stop_sends_rounded_position", async () => {
    await renderApp([sess("a", { position: { x: 0, y: 0 } })]);
    act(() =>
      rf.props!.onNodesChange!(new NodeChangeset([{ type: "position", id: "a", position: { x: 5.2, y: 7.7 }, dragging: true }])),
    );
    expect(setPosition).not.toHaveBeenCalled();
    const node = { ...rf.props!.nodes!.find((n) => n.id === "a")!, position: { x: 10.4, y: 20.6 } };
    act(() => rf.props!.onNodeDragStop!(new MouseEvent("mouseup"), node, [node]));
    expect(setPosition).toHaveBeenCalledTimes(1);
    expect(setPosition).toHaveBeenCalledWith("a", 10, 21);
  });

  it("a_drag_saves_the_shown_position_only_if_the_card_moved", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { position: { x: 252, y: 0 } })]);
    expect(shownAt("b")).toEqual([752, 0]);
    const b = rf.props!.nodes!.find((n) => n.id === "b")!;
    const drag = (to: { x: number; y: number }) => {
      act(() => rf.props!.onNodeDragStart!(new MouseEvent("mousemove"), b, [b]));
      const dropped = { ...b, position: to };
      act(() => rf.props!.onNodeDragStop!(new MouseEvent("mouseup"), dropped, [dropped]));
    };
    // Back where the drag began: not a move, though its home is elsewhere.
    drag({ x: 752.3, y: 0 });
    expect(setPosition).not.toHaveBeenCalled();
    drag({ x: 800, y: 300 });
    expect(vi.mocked(setPosition).mock.calls).toEqual([["b", 800, 300]]);
    await waitFor(() => expect(shownAt("b")).toEqual([800, 300]));
    expect(rf.props!.nodeDragThreshold).toBe(4);
  });

  it("a_card_dropped_on_an_open_terminal_is_shown_beside_it", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { position: { x: 0, y: 900 } })]);
    const b = rf.props!.nodes!.find((n) => n.id === "b")!;
    act(() => rf.props!.onNodeDragStart!(new MouseEvent("mousemove"), b, [b]));
    act(() => rf.props!.onNodesChange!(new NodeChangeset([{ type: "position", id: "b", position: { x: 600, y: 100 }, dragging: true }])));
    await waitFor(() => expect(shownAt("b")).toEqual([600, 100]));
    act(() => rf.props!.onNodesChange!(new NodeChangeset([{ type: "position", id: "b", position: { x: 600, y: 100 }, dragging: false }])));
    const dropped = { ...b, position: { x: 600, y: 100 } };
    act(() => rf.props!.onNodeDragStop!(new MouseEvent("mouseup"), dropped, [dropped]));
    expect(vi.mocked(setPosition).mock.calls).toEqual([["b", 600, 100]]);
    await waitFor(() => expect(shownAt("b")).toEqual([752, 100]));
  });

  it.each([
    // t pushes p and s; u pushes q, and s further on.
    ["t", { u: [0, 560], p: [252, 0], s: [400, 400], q: [752, 700] }],
    ["u", { t: [0, 0], p: [752, 0], s: [400, 492], q: [252, 700] }],
  ])("neighbours_go_home_when_the_session_of_their_terminal_ends: %s", async (ended, left) => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["t", "u"]));
    const homes = { t: [0, 0], u: [0, 560], p: [252, 0], s: [400, 400], q: [252, 700] };
    await renderApp(Object.entries(homes).map(([id, [x, y]]) => sess(id, { position: { x, y } })));
    const at = (ids: string[]) => Object.fromEntries(ids.map((id) => [id, shownAt(id)]));
    expect(at(Object.keys(homes))).toEqual({ t: [0, 0], u: [0, 560], p: [752, 0], s: [752, 492], q: [752, 700] });

    act(() => fake.emit({ type: "session_removed", id: ended }));
    await waitFor(() => expect(nodeEl(ended)).toBeNull());
    expect(at(Object.keys(left))).toEqual(left);
    // Nobody is under the terminal still open.
    const other = ended === "t" ? "u" : "t";
    const [tx, ty] = shownAt(other);
    for (const id of ["p", "s", "q"]) {
      const [x, y] = shownAt(id);
      expect(x < tx + LIVE.w && tx < x + CARD.w && y < ty + LIVE.h && ty < y + CARD.h, `${id} under ${other}`).toBe(false);
    }

    // With that one gone too, everybody is home.
    act(() => fake.emit({ type: "session_removed", id: other }));
    await waitFor(() => expect(nodeEl(other)).toBeNull());
    expect(at(["p", "s", "q"])).toEqual({ p: homes.p, s: homes.s, q: homes.q });
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("an_unplaced_session_saves_its_home_not_its_room", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { position: null, parent: "a" })]);
    await waitFor(() => expect(vi.mocked(setPosition).mock.calls).toEqual([["b", 0, 144]]));
    expect(shownAt("b")).toEqual([0, 492]);
  });

  it("unpositioned_session_placement_is_saved_once", async () => {
    await renderApp([sess("a", { position: null }), sess("b", { position: { x: 0, y: 0 } })]);
    await waitFor(() => expect(setPosition).toHaveBeenCalledTimes(1));
    const [id, x, y] = vi.mocked(setPosition).mock.calls[0];
    expect(id).toBe("a");
    expect(Number.isInteger(x) && Number.isInteger(y)).toBe(true);
    act(() => fake.emit({ type: "state_changed", id: "b", state: "working" }));
    await act(() => new Promise((r) => setTimeout(r, 30)));
    expect(nodeEl("b")!.querySelector(".eye.working")).not.toBeNull();
    expect(setPosition).toHaveBeenCalledTimes(1);
  });

  it("sidebar_badges_and_cmd_digits", async () => {
    const shopWs: WorkspaceInfo = { id: "w2", name: "Shop", folder: "/shop", tidy: false };
    await renderApp(
      [sess("a"), sess("b", { workspace: "w2", state: "needs_you" }), sess("c", { workspace: "w2", position: { x: 300, y: 0 } })],
      [HOME, shopWs],
    );
    const nav = screen.getByRole("navigation", { name: "Workspaces and sessions" });
    const home = within(nav).getByRole("button", { name: /^Home/ });
    const shop = within(nav).getByRole("button", { name: /^Shop/ });
    expect(home.querySelector(".ws-badge")).toBeNull();
    expect(shop.querySelector(".ws-badge")!.textContent).toBe("1");
    expect(home.querySelector(".ws-count")!.textContent).toBe("1");
    expect(shop.querySelector(".ws-count")!.textContent).toBe("2");
    expect(home.getAttribute("aria-current")).toBe("true");

    fireEvent.keyDown(document.body, { key: "2", code: "Digit2", metaKey: true });
    await waitFor(() => expect(shop.getAttribute("aria-current")).toBe("true"));
    expect(localStorage.getItem("cthux.workspace")).toBe("w2");
    await waitFor(() => expect(nodeEl("b")).not.toBeNull());
    expect(nodeEl("a")).toBeNull();
  });

  it("new_workspace_dialog_creates_and_selects_it", async () => {
    await renderApp([sess("a")]);
    vi.mocked(createWorkspace).mockResolvedValue({ id: "w9", name: "Docs", folder: "/h/docs", tidy: false });
    fireEvent.click(screen.getByRole("button", { name: /workspace/i }));
    const dialog = await screen.findByRole("form", { name: "New workspace" });
    fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: "Docs" } });
    fireEvent.change(within(dialog).getByLabelText("Folder"), { target: { value: "docs" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    await waitFor(() => expect(createWorkspace).toHaveBeenCalledWith("Docs", "/h/docs"));
    const nav = screen.getByRole("navigation", { name: "Workspaces and sessions" });
    await waitFor(() => expect(within(nav).getByRole("button", { name: /Docs/ }).getAttribute("aria-current")).toBe("true"));
  });
});

describe("full-size", () => {
  const fullView = () => document.querySelector<HTMLElement>(".fullsize");
  const fullHeader = () => fullView()!.querySelector(".full-header")!.textContent;

  it("fullsize_unmounts_canvas_single_client", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a", { name: "main" }), sess("b", { name: "kid", parent: "a", position: { x: 900, y: 0 } })]);
    await waitFor(() => expect(clients()).toEqual(["a"]));
    // The press brings the terminal to 1:1; that is the view to come back to.
    fireEvent.mouseDown(nodeEl("a")!.querySelector(".live-body")!);
    const viewport = document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform;

    cmd("Enter");
    await waitFor(() => expect(fullView()).not.toBeNull());
    expect(document.querySelector(".react-flow")).toBeNull();
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(2));
    await flush();
    expect(clients()).toEqual(["a"]);
    expect(fullView()!.querySelectorAll(".term-host")).toHaveLength(1);
    expect(fullHeader()).toContain("Home › main");
    expect(fullHeader()).toContain("idle");
    expect(fullHeader()).toContain("⌘↩ back to canvas");

    cmd("Enter");
    await waitFor(() => expect(document.querySelector(".react-flow")).not.toBeNull());
    expect(fullView()).toBeNull();
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(3));
    await flush();
    expect(clients()).toEqual(["a"]);
    // Back where it was: the viewport is kept, not fitted again.
    expect(rf.props!.fitView).toBe(false);
    expect(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform).toBe(viewport);
    expect(nodeEl("a")!.querySelector(".session-live.selected")).not.toBeNull();
  });

  it("cmd_t_leaves_full_size_for_the_new_session_dialog", async () => {
    await renderApp([sess("a"), sess("b", { position: { x: 900, y: 0 } })]);
    press(cardOf("a"));
    cmd("Enter");
    expect(fullView()).not.toBeNull();
    cmd("t", "KeyT");
    expect(fullView()).toBeNull();
    const dialog = screen.getByRole("form", { name: "New session" });
    await flush();
    expect(document.activeElement).toBe(within(dialog).getByLabelText("Name"));
  });

  it("cmd_t_stays_in_full_size_behind_a_dialog", async () => {
    await renderApp([sess("a")]);
    press(cardOf("a"));
    cmd("Enter");
    fireEvent.click(screen.getByRole("button", { name: /workspace$/ }));
    cmd("t", "KeyT");
    expect(fullView()).not.toBeNull();
    expect(document.querySelectorAll(".overlay")).toHaveLength(1);
  });

  it("cmd_enter_without_a_selection_does_nothing", async () => {
    await renderApp([sess("a")]);
    cmd("Enter");
    await flush();
    expect(fullView()).toBeNull();
    expect(attach).not.toHaveBeenCalled();
  });

  it("minimap_click_switches_session", async () => {
    const clients = trackClients();
    await renderApp([
      sess("a", { name: "main" }),
      sess("b", { name: "kid", parent: "a", state: "needs_you", position: { x: 0, y: 200 } }),
      sess("x", { name: "other", workspace: "w2" }),
    ], [HOME, { id: "w2", name: "Shop", folder: "/shop", tidy: false }]);
    press(cardOf("a"));
    cmd("Enter");
    const map = await screen.findByRole("group", { name: "Mini-map" });
    await waitFor(() => expect(clients()).toEqual(["a"]));
    // The workspace's sessions only, with their states; the shown one outlined.
    const main = within(map).getByRole("button", { name: "main" });
    const kid = within(map).getByRole("button", { name: "kid" });
    expect(within(map).getAllByRole("button")).toHaveLength(2);
    expect(main.getAttribute("aria-current")).toBe("true");
    expect(kid.getAttribute("aria-current")).toBeNull();
    expect(kid.getAttribute("class")).toContain("needs_you");

    fireEvent.click(kid);
    await waitFor(() => expect(clients()).toEqual(["b"]));
    expect(fullHeader()).toContain("Home › main › kid");
    expect(fullHeader()).toContain("needs you");
    expect(within(map).getByRole("button", { name: "kid" }).getAttribute("aria-current")).toBe("true");

    // Back on the canvas, the session switched to is the selected one.
    cmd("Enter");
    await waitFor(() => expect(nodeEl("b")).not.toBeNull());
    expect(cardOf("b").classList.contains("selected")).toBe(true);
    await flush();
    expect(clients()).toEqual([]);
  });

  it("the_minimap_is_tidy_too", async () => {
    const kid = (id: string, x: number) => sess(id, { parent: "main", position: { x, y: 0 } });
    await renderApp([sess("main", { position: { x: 0, y: 900 } }), kid("a", 0), kid("b", 300), kid("c", 900)], [{ ...HOME, tidy: true }]);
    press(cardOf("a"));
    cmd("Enter");
    const map = await screen.findByRole("group", { name: "Mini-map" });
    const rect = (id: string) => {
      const r = within(map).getByRole("button", { name: id });
      return ["x", "y", "width", "height"].map((k) => Number(r.getAttribute(k)));
    };
    // The tree is 724 × 304, drawn 148 wide: main centred above its children.
    const scale = 148 / 724;
    const [ox, oy] = rect("a");
    const expected = { main: [252, 0], a: [0, 192], b: [252, 192], c: [504, 192] };
    for (const [id, [x, y]] of Object.entries(expected)) {
      const [rx, ry, w, h] = rect(id);
      expect(rx - ox, id).toBeCloseTo(x * scale);
      expect(ry - oy, id).toBeCloseTo((y - 192) * scale);
      expect([w, h]).toEqual([expect.closeTo(220 * scale), expect.closeTo(112 * scale)]);
    }
    expect(screen.queryByRole("button", { name: /Arrange/ })).toBeNull();
  });

  it("hovering_a_minimap_card_shows_its_name", async () => {
    const kid = sess("b", { name: "kid", parent: "a", position: { x: 0, y: 200 } });
    await renderApp([sess("a", { name: "main" }), kid]);
    press(cardOf("a"));
    cmd("Enter");
    const map = await screen.findByRole("group", { name: "Mini-map" });
    const card = (name: string) => within(map).getByRole("button", { name });
    const label = () => document.querySelector(".minimap-name")?.textContent ?? null;
    expect(label()).toBeNull();

    fireEvent.mouseEnter(card("main"));
    expect(label()).toBe("main");
    // No second, slower tooltip from the system.
    expect(map.querySelector("title")).toBeNull();
    fireEvent.mouseLeave(card("main"));
    expect(label()).toBeNull();

    fireEvent.mouseEnter(card("kid"));
    expect(label()).toBe("kid");
    // The pointer is still on the card after a click, and through a rename.
    fireEvent.click(card("kid"));
    await waitFor(() => expect(fullHeader()).toContain("Home › main › kid"));
    expect(label()).toBe("kid");
    act(() => fake.emit({ type: "session_updated", session: { ...kid, name: "renamed" } }));
    expect(label()).toBe("renamed");
  });

  it("a_minimap_name_goes_with_its_session", async () => {
    await renderApp([sess("a", { name: "main" }), sess("b", { name: "kid", parent: "a", position: { x: 0, y: 200 } })]);
    press(cardOf("a"));
    cmd("Enter");
    const map = await screen.findByRole("group", { name: "Mini-map" });
    fireEvent.mouseEnter(within(map).getByRole("button", { name: "kid" }));
    expect(document.querySelector(".minimap-name")!.textContent).toBe("kid");
    // No mouseleave comes from an element that is removed.
    act(() => fake.emit({ type: "session_removed", id: "b" }));
    expect(fullView()).not.toBeNull();
    expect(document.querySelector(".minimap-name")).toBeNull();
  });

  it("full_size_ends_with_its_session", async () => {
    await renderApp([sess("a"), sess("b", { position: { x: 400, y: 0 } })]);
    press(cardOf("a"));
    cmd("Enter");
    await waitFor(() => expect(fullView()).not.toBeNull());
    act(() => fake.emit({ type: "session_removed", id: "a" }));
    await waitFor(() => expect(nodeEl("b")).not.toBeNull());
    expect(fullView()).toBeNull();
  });

  it("cmd_0_fits_the_view_and_is_a_no_op_in_full_size", async () => {
    await renderApp([sess("a")]);
    cmd("0", "Digit0");
    expect(rf.fitView).toHaveBeenCalledTimes(1);
    expect(rf.fitView).toHaveBeenCalledWith({ padding: "15%", maxZoom: 1 });

    press(cardOf("a"));
    cmd("Enter");
    await waitFor(() => expect(fullView()).not.toBeNull());
    cmd("0", "Digit0");
    await flush();
    expect(rf.fitView).toHaveBeenCalledTimes(1);
    expect(fullView()).not.toBeNull();
  });

  it("cmd_0_never_zooms_past_1_to_1", async () => {
    // React Flow fits only measured nodes, and measures them when its
    // ResizeObserver reports them: here one that reports each element once.
    class Reporting {
      constructor(private cb: ResizeObserverCallback) {}
      observe(target: Element) {
        queueMicrotask(() => this.cb([{ target } as ResizeObserverEntry], this as unknown as ResizeObserver));
      }
      unobserve() {}
      disconnect() {}
    }
    vi.stubGlobal("ResizeObserver", Reporting);
    await renderApp([sess("a")]);
    const zoom = () => Number(/scale\(([\d.]+)\)/.exec(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform)![1]);
    // The fit on mount, into jsdom's small default pane: well below 1.
    await waitFor(() => expect(zoom()).toBeLessThan(0.9));
    const mounted = zoom();
    // Now a window-sized pane (React Flow reads it on resize), where one card
    // would fit at well over 1:1.
    Object.defineProperties(document.querySelector(".react-flow__renderer")!, {
      offsetWidth: { configurable: true, value: 1600 },
      offsetHeight: { configurable: true, value: 1000 },
    });
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    cmd("0", "Digit0");
    await waitFor(() => expect(zoom()).not.toBe(mounted));
    expect(zoom()).toBe(1);
  });
});

describe("arranged workspaces", () => {
  const TIDY: WorkspaceInfo = { ...HOME, tidy: true };
  // Placed by hand; a, b, c from left to right.
  const tree = () => [
    sess("main", { position: { x: 40, y: 700 }, created_at: 1 }),
    sess("a", { parent: "main", position: { x: -30, y: 40 }, created_at: 2 }),
    sess("b", { parent: "main", position: { x: 300, y: 0 }, created_at: 3 }),
    sess("c", { parent: "main", position: { x: 610, y: 20 }, created_at: 4 }),
  ];
  const TIDY_AT = { main: [252, 0], a: [0, 192], b: [252, 192], c: [504, 192] };
  const B_OPEN_AT = { main: [502, 0], a: [0, 192], b: [252, 192], c: [1004, 192] };
  const at = (...ids: string[]) => Object.fromEntries((ids.length ? ids : ["main", "a", "b", "c"]).map((id) => [id, shownAt(id)]));
  const button = (name: string) => screen.getByRole("button", { name });
  const toggle = (id: string, name: string) => fireEvent.click(within(nodeEl(id)!).getByRole("button", { name }));

  /** A whole drag of card `id` by the given steps, as React Flow reports it. */
  const drag = (id: string, ...steps: { dx: number; dy: number }[]) => {
    const n = rf.props!.nodes!.find((x) => x.id === id)!;
    const start = n.position;
    const moved = (p: { x: number; y: number }, dragging: boolean) =>
      rf.props!.onNodesChange!(new NodeChangeset([{ type: "position", id, position: p, dragging }]));
    act(() => rf.props!.onNodeDragStart!(new MouseEvent("mousemove"), n, [n]));
    let p = start;
    for (const { dx, dy } of steps) {
      p = { x: start.x + dx, y: start.y + dy };
      act(() => moved(p, true));
    }
    const dropped = { ...n, position: p };
    act(() => {
      moved(p, false);
      rf.props!.onNodeDragStop!(new MouseEvent("mouseup"), dropped, [dropped]);
    });
  };

  it("arrange_makes_the_workspace_tidy", async () => {
    await renderApp(tree());
    expect(at()).toEqual({ main: [40, 700], a: [-30, 40], b: [300, 0], c: [610, 20] });
    const arrange = button("Arrange");
    expect(arrange.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(arrange);
    expect(vi.mocked(setTidy).mock.calls).toEqual([["default", true]]);
    expect(at()).toEqual(TIDY_AT);
    const arranged = button("Arranged");
    expect(arranged.getAttribute("aria-pressed")).toBe("true");
    expect(arranged.title).toBe("Keeps the tree in rows until you drag a card.");

    rf.fitView.mockClear();
    fireEvent.click(arranged);
    expect(rf.fitView).toHaveBeenCalledTimes(1);
    expect(rf.fitView).toHaveBeenCalledWith({ padding: "15%", maxZoom: 1 });
    await flush();
    expect(setTidy).toHaveBeenCalledTimes(1);
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("fit_to_view_shows_the_whole_canvas", async () => {
    await renderApp(tree());
    const before = at();
    const fit = button("Fit to view");
    expect(fit.title).toBe("Show every session on this canvas (⌘0)");
    rf.fitView.mockClear();
    fireEvent.click(fit);
    expect(rf.fitView.mock.calls).toEqual([[{ padding: "15%", maxZoom: 1 }]]);
    await flush();
    expect(at()).toEqual(before);
    expect(setTidy).not.toHaveBeenCalled();
    expect(setPosition).not.toHaveBeenCalled();
  });

  const savedLive = (ws = "default") => JSON.parse(localStorage.getItem(`cthux.live.${ws}`) ?? "[]");

  it("open_all_opens_every_session_of_this_workspace", async () => {
    const clients = trackClients();
    const other = sess("x", { workspace: "w2" });
    await renderApp([...tree(), sess("d", { done: true, position: { x: 900, y: 0 } }), other], [HOME, { ...HOME, id: "w2", name: "Shop" }]);
    fireEvent.click(button("Open all"));
    await waitFor(() => expect(clients()).toEqual(["main", "a", "b", "c", "d"]));
    expect(button("Close all")).toBeTruthy();
    expect(savedLive()).toEqual(["main", "a", "b", "c", "d"]);
    expect(savedLive("w2")).toEqual([]);
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("close_all_wins_with_some_open", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a", "c"]));
    localStorage.setItem("cthux.live.w2", JSON.stringify(["x"]));
    await renderApp([...tree(), sess("x", { workspace: "w2" })], [HOME, { ...HOME, id: "w2", name: "Shop" }]);
    await waitFor(() => expect(clients()).toEqual(["a", "c"]));
    fireEvent.click(button("Close all"));
    await waitFor(() => expect(clients()).toEqual([]));
    expect(document.querySelector(".session-live")).toBeNull();
    expect(button("Open all")).toBeTruthy();
    expect(savedLive()).toEqual([]);
    expect(savedLive("w2")).toEqual(["x"]);
  });

  it("a_remembered_terminal_of_an_ended_session_does_not_count_as_open", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["gone"]));
    await renderApp(tree());
    expect(button("Open all")).toBeTruthy();
  });

  it("open_all_gives_no_terminal_the_keyboard", async () => {
    await renderApp(tree());
    press(cardOf("a"));
    expect(nodeEl("a")!.querySelector(".selected")).not.toBeNull();
    fireEvent.click(button("Open all"));
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(4));
    await flush();
    expect(document.querySelector(".session-live.selected")).toBeNull();
    expect(termFocus).not.toHaveBeenCalled();
  });

  it("arrange_that_rlyehd_refuses_is_undone", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.mocked(setTidy).mockRejectedValueOnce("unknown request: set_tidy");
    await renderApp(tree());
    fireEvent.click(button("Arrange"));
    await waitFor(() => expect(shownAt("c")).toEqual([610, 20]));
    expect(button("Arrange")).toBeTruthy();
    expect(vi.mocked(setTidy).mock.calls).toEqual([["default", true]]);
    expect(warn).toHaveBeenCalledTimes(1);
  });

  it("opening_a_card_reflows_an_arranged_tree", async () => {
    await renderApp(tree(), [TIDY]);
    expect(at()).toEqual(TIDY_AT);
    toggle("b", "Open terminal");
    await waitFor(() => expect(at()).toEqual(B_OPEN_AT));
    toggle("b", "Close terminal");
    await waitFor(() => expect(at()).toEqual(TIDY_AT));
    await flush();
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("an_opened_card_is_centred_where_the_reflow_puts_it", async () => {
    const kids = ["x", "y", "z"].map((id, i) => sess(id, { parent: "main", position: { x: i * 300, y: 0 } }));
    await renderApp([sess("main"), ...kids], [TIDY]);
    expect(shownAt("main")).toEqual([252, 0]);
    toggle("main", "Open terminal");
    await waitFor(() => expect(shownAt("main")).toEqual([2, 0]));
    expect(rf.setCenter.mock.calls).toEqual([[2 + 360, 230, expect.objectContaining({ zoom: 1 })]]);
  });

  it.each([
    ["all cards", [], TIDY_AT],
    ["b open as a terminal", ["b"], B_OPEN_AT],
  ])("dragging_leaves_the_tidy_state: %s", async (_name, live, before) => {
    localStorage.setItem("cthux.live.default", JSON.stringify(live));
    // Each save is confirmed only when the test says so.
    const confirm: (() => void)[] = [];
    vi.mocked(setPosition).mockImplementation(() => new Promise<void>((r) => confirm.push(r)));
    try {
      await renderApp(tree(), [TIDY]);
      expect(at()).toEqual(before);
      const [cx, cy] = before.c;
      drag("c", { dx: 90, dy: 80 }, { dx: 0.4, dy: 200.3 });

      const after = { ...before, c: [cx, cy + 200] };
      expect(at()).toEqual(after);
      expect(button("Arrange").getAttribute("aria-pressed")).toBe("false");
      expect(Object.fromEntries(vi.mocked(setPosition).mock.calls.map(([id, x, y]) => [id, [x, y]]))).toEqual(after);
      expect(setPosition).toHaveBeenCalledTimes(4);

      // Only when every position is saved is the flag cleared.
      for (const c of confirm.slice(0, 3)) c();
      await flush();
      expect(setTidy).not.toHaveBeenCalled();
      confirm[3]();
      await waitFor(() => expect(vi.mocked(setTidy).mock.calls).toEqual([["default", false]]));

      // rlyehd's echoes change nothing.
      for (const s of tree()) {
        const [x, y] = after[s.id as keyof typeof after];
        act(() => fake.emit({ type: "session_updated", session: { ...s, position: { x, y } } }));
      }
      act(() => fake.emit({ type: "workspace_updated", workspace: HOME }));
      await flush();
      expect(at()).toEqual(after);
      expect(setPosition).toHaveBeenCalledTimes(4);

      // Free now: a drag saves the dragged card only.
      drag("a", { dx: -300, dy: 0 });
      expect(vi.mocked(setPosition).mock.calls.slice(4)).toEqual([["a", -300, 192]]);
      expect(setTidy).toHaveBeenCalledTimes(1);
    } finally {
      vi.mocked(setPosition).mockImplementation(async () => {});
    }
  });

  /** Saves of the given cards fail; the others succeed, a little later. */
  const failSavesOf = (...ids: string[]) =>
    vi.mocked(setPosition).mockImplementation(async (id) => {
      if (ids.includes(id)) throw "gone";
      await new Promise((r) => setTimeout(r, 20));
    });

  it("a_failed_save_keeps_the_workspace_arranged", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    failSavesOf("c", "k1");
    try {
      await renderApp([...tree(), sess("k1", { parent: "main", position: null, created_at: 5 })], [TIDY]);
      const before = at("main", "a", "b", "c", "k1");
      // Left of a: were the drop point kept, c would now come first.
      drag("c", { dx: -900, dy: 0 });
      expect(shownAt("c")).toEqual([504 - 900, 192]);
      await waitFor(() => expect(at("main", "a", "b", "c", "k1")).toEqual(before));
      expect(button("Arranged")).toBeTruthy();
      expect(warn.mock.calls).toEqual([["cthux: set_position:", "gone"], ["cthux: set_position:", "gone"]]);
      await flush();
      expect(at("main", "a", "b", "c", "k1")).toEqual(before);
      expect(before.a[0] < before.b[0] && before.b[0] < before.c[0] && before.c[0] < before.k1[0]).toBe(true);
      // Nor is a first place saved for k1, which has no position again.
      expect(setPosition).toHaveBeenCalledTimes(5);
      expect(setTidy).not.toHaveBeenCalled();
    } finally {
      vi.mocked(setPosition).mockImplementation(async () => {});
    }
  });

  it.each([["another card", "b"], ["the dragged card", "c"]])("a_session_that_ends_at_the_drop_does_not_undo_leaving: %s", async (_name, ended) => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const answers = new Map<string, { ok: () => void; fail: (e: string) => void }>();
    vi.mocked(setPosition).mockImplementation((id) => new Promise<void>((ok, fail) => answers.set(id, { ok, fail })));
    try {
      await renderApp(tree(), [TIDY]);
      drag("c", { dx: 0, dy: 200 });
      const after = { ...TIDY_AT, c: [504, 392] };
      expect(at()).toEqual(after);
      // rlyehd ended it before it handled the save.
      act(() => fake.emit({ type: "session_removed", id: ended }));
      for (const [id, { ok, fail }] of answers) id === ended ? fail("no such session") : ok();
      await waitFor(() => expect(vi.mocked(setTidy).mock.calls).toEqual([["default", false]]));
      await flush();
      expect(button("Arrange")).toBeTruthy();
      const left = ["main", "a", "b", "c"].filter((id) => id !== ended);
      expect(at(...left)).toEqual(Object.fromEntries(left.map((id) => [id, after[id as keyof typeof after]])));
      expect(nodeEl(ended)).toBeNull();
      expect(warn.mock.calls).toEqual([["cthux: set_position:", "no such session"]]);
    } finally {
      vi.mocked(setPosition).mockImplementation(async () => {});
    }
  });

  it("a_late_echo_moves_no_card_after_leaving", async () => {
    const kid = (id: string, created_at: number) => sess(id, { parent: "main", position: null, created_at });
    const list = [...tree(), kid("k1", 5), kid("k2", 6)];
    const confirm: (() => void)[] = [];
    vi.mocked(setPosition).mockImplementation(() => new Promise<void>((r) => confirm.push(r)));
    try {
      await renderApp(list, [TIDY]);
      drag("c", { dx: 0, dy: 200 });
      const ids = list.map((s) => s.id);
      const after = at(...ids);
      expect(setPosition).toHaveBeenCalledTimes(6);

      // Sent before rlyehd handled the saves: with no position, and with an old one.
      act(() => fake.emit({ type: "session_updated", session: { ...list[4], activity: "Read a.rs" } }));
      act(() => fake.emit({ type: "session_updated", session: { ...list[1], activity: "Read b.rs" } }));
      await flush();
      expect(cardOf("k1").textContent).toContain("Read a.rs");
      expect(at(...ids)).toEqual(after);

      for (const c of confirm) c();
      await waitFor(() => expect(vi.mocked(setTidy).mock.calls).toEqual([["default", false]]));
      for (const s of list) act(() => fake.emit({ type: "session_updated", session: { ...s, position: { x: after[s.id][0], y: after[s.id][1] } } }));
      act(() => fake.emit({ type: "workspace_updated", workspace: HOME }));
      await flush();
      expect(at(...ids)).toEqual(after);
      expect(setPosition).toHaveBeenCalledTimes(6);
    } finally {
      vi.mocked(setPosition).mockImplementation(async () => {});
    }
  });

  it("a_stale_echo_does_not_move_a_dragged_card_back", async () => {
    await renderApp(tree());
    const a = tree()[1];
    const echo = (x: number, y: number) => act(() => fake.emit({ type: "session_updated", session: { ...a, position: { x, y } } }));
    drag("a", { dx: -70, dy: 160 });
    expect(shownAt("a")).toEqual([-100, 200]);
    echo(-30, 40);
    await flush();
    expect(shownAt("a")).toEqual([-100, 200]);
    // Dragged on: the echo of the first drop doesn't end the second.
    drag("a", { dx: -100, dy: 0 });
    echo(-100, 200);
    await flush();
    expect(shownAt("a")).toEqual([-200, 200]);
    // Confirmed: from then on rlyehd's position is the one shown.
    echo(-200, 200);
    expect(shownAt("a")).toEqual([-200, 200]);
    echo(-300, 500);
    await waitFor(() => expect(shownAt("a")).toEqual([-300, 500]));
    expect(setPosition).toHaveBeenCalledTimes(2);
  });

  it("a_failed_free_drag_shows_rlyehds_position_again", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    await renderApp(tree());
    vi.mocked(setPosition).mockRejectedValueOnce("gone");
    drag("a", { dx: -70, dy: 160 });
    await waitFor(() => expect(shownAt("a")).toEqual([-30, 40]));
    expect(setPosition).toHaveBeenCalledTimes(1);
  });

  it("arrange_right_after_a_drag_wins", async () => {
    const confirm: (() => void)[] = [];
    await renderApp(tree(), [TIDY]);
    for (let i = 0; i < 4; i++) vi.mocked(setPosition).mockImplementationOnce(() => new Promise<void>((r) => confirm.push(r)));
    drag("c", { dx: 0, dy: 200 });
    fireEvent.click(button("Arrange"));
    for (const c of confirm) c();
    await flush();
    expect(vi.mocked(setTidy).mock.calls).toEqual([["default", true]]);
    expect(at()).toEqual(TIDY_AT);
  });

  it("a_wobble_or_a_drag_back_stays_tidy", async () => {
    await renderApp(tree(), [TIDY]);
    act(() => rf.zoomTo(1));
    drag("c");
    // Out and back to where it started, or nearly: the card returns to its place.
    drag("c", { dx: 60, dy: 40 }, { dx: 0, dy: 0 });
    drag("c", { dx: 60, dy: 40 }, { dx: 3, dy: 0 });
    await flush();
    expect(at()).toEqual(TIDY_AT);
    // The 4 px are on screen, as React Flow counts them: 6 canvas pixels at 50 % are 3.
    act(() => rf.zoomTo(0.5));
    drag("c", { dx: 60, dy: 40 }, { dx: 0, dy: 6 });
    await flush();
    expect(at()).toEqual(TIDY_AT);
    expect(button("Arranged")).toBeTruthy();
    expect(setPosition).not.toHaveBeenCalled();
    expect(setTidy).not.toHaveBeenCalled();

    drag("c", { dx: 0, dy: 10 });
    await waitFor(() => expect(setTidy).toHaveBeenCalledWith("default", false));
    expect(at()).toEqual({ ...TIDY_AT, c: [504, 202] });
  });

  it("new_sessions_in_an_arranged_workspace_have_no_position", async () => {
    await renderApp(tree(), [TIDY]);
    const pane = document.querySelector(".react-flow__pane")!;
    const create = async (made: SessionInfo) => {
      vi.mocked(createSession).mockResolvedValueOnce(made);
      const dialog = await screen.findByRole("form", { name: "New session" });
      fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: made.name } });
      fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
      await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
      await waitFor(() => expect(nodeEl(made.id)).not.toBeNull());
      return vi.mocked(createSession).mock.lastCall![3]!;
    };

    act(() => rf.props!.onConnectEnd!(...released("main", pane, 5, 5)));
    const child = await create(sess("kid", { parent: "main", position: null, created_at: 5 }));
    expect(child).toEqual({ workspace: "default", parent: "main" });
    expect(at("a", "b", "c", "kid")).toEqual({ a: [0, 192], b: [252, 192], c: [504, 192], kid: [756, 192] });

    cmd("t", "KeyT");
    const root = await create(sess("r1", { position: null, created_at: 6 }));
    fireEvent.doubleClick(pane);
    const second = await create(sess("r2", { position: null, created_at: 7 }));
    for (const opts of [root, second]) {
      expect(opts.workspace).toBe("default");
      expect(opts.parent).toBeUndefined();
      expect(opts).not.toHaveProperty("x");
      expect(opts).not.toHaveProperty("y");
    }
    // Four children: 4 × 220 + 3 × 32 wide, then 96 to each new root.
    expect(at("r1", "r2")).toEqual({ r1: [976 + 96, 0], r2: [976 + 96 + 220 + 96, 0] });
    await flush();
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("the_legend_shows_a_tapered_line", async () => {
    await renderApp(tree());
    const line = (text: string) => screen.getByText(text).closest(".legend-row")!.querySelector("svg")!;
    expect(line("parent and child").querySelector("path")!.getAttribute("d")).toMatch(/Z$/);
    expect(line("messages, fades after a minute").classList.contains("dashed")).toBe(true);
    expect(line("messages, fades after a minute").querySelector("path")).toBeNull();
  });

  it("the_legend_hides_and_comes_back", async () => {
    await renderApp(tree());
    const texts = () => [screen.queryByText("parent and child"), screen.queryByText("messages, fades after a minute")].map((e) => e !== null);
    expect(texts()).toEqual([true, true]);
    expect(screen.queryByRole("button", { name: "legend" })).toBeNull();
    fireEvent.click(button("hide"));
    expect(texts()).toEqual([false, false]);
    expect(screen.queryByRole("button", { name: "hide" })).toBeNull();
    expect(button("legend")).toBeTruthy();
    expect(localStorage.getItem(LEGEND_KEY)).toBe("hidden");

    cleanup();
    await renderApp(tree());
    expect(texts()).toEqual([false, false]);
    fireEvent.click(button("legend"));
    expect(texts()).toEqual([true, true]);
    cleanup();
    await renderApp(tree());
    expect(texts()).toEqual([true, true]);
  });

  it("an_empty_canvas_has_no_corner_buttons", async () => {
    await renderApp([sess("x", { workspace: "w2" })], [HOME, { id: "w2", name: "Shop", folder: "/shop", tidy: false }]);
    await waitFor(() => expect(document.querySelector(".canvas-empty")).not.toBeNull());
    expect(screen.queryByRole("button", { name: /Arrange/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Open all" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Fit to view" })).toBeNull();
    expect(screen.queryByText("parent and child")).toBeNull();
    act(() => fake.emit({ type: "session_added", session: sess("a") }));
    expect(button("Arrange")).toBeTruthy();
    expect(button("Fit to view")).toBeTruthy();
  });

  it("pressing_the_corner_leaves_the_keyboard_in_the_terminal", async () => {
    await renderApp(tree());
    // Default prevented: no focus change.
    expect(fireEvent.mouseDown(button("Arrange"))).toBe(false);
    expect(fireEvent.mouseDown(button("Fit to view"))).toBe(false);
    expect(fireEvent.mouseDown(button("Open all"))).toBe(false);
  });
});

describe("sliding, and what stays in place", () => {
  const TIDY: WorkspaceInfo = { ...HOME, tidy: true };
  const PANE = { w: 1600, h: 1000 };
  const kid = (id: string, x: number | null, created_at = 1) =>
    sess(id, { parent: "main", position: x === null ? null : { x, y: 0 }, created_at });
  const tree = (...kids: SessionInfo[]) => [sess("main"), ...kids];
  const abc = () => tree(kid("a", 0), kid("b", 300), kid("c", 600));
  const button = (name: string) => screen.getByRole("button", { name });
  const toggle = (id: string, name: string) => fireEvent.click(within(nodeEl(id)!).getByRole("button", { name }));
  const emit = (ev: Event) => act(() => fake.emit(ev));

  /** A card's top left on screen, from the canvas's own corner. */
  const onScreen = (id: string) => {
    const v = rf.viewport();
    const [x, y] = shownAt(id);
    return { x: x * v.zoom + v.x, y: y * v.zoom + v.y };
  };
  const expectAt = (id: string, p: { x: number; y: number }) => {
    expect(onScreen(id).x).toBeCloseTo(p.x, 6);
    expect(onScreen(id).y).toBeCloseTo(p.y, 6);
  };

  /** The app in a window-sized pane, with the view where the test wants it. */
  async function open(sessions: SessionInfo[], ws: WorkspaceInfo, view: Viewport, live: string[] = []) {
    localStorage.setItem("cthux.live.default", JSON.stringify(live));
    await renderApp(sessions, [ws]);
    Object.defineProperties(document.querySelector(".react-flow__renderer")!, {
      offsetWidth: { configurable: true, value: PANE.w },
      offsetHeight: { configurable: true, value: PANE.h },
    });
    act(() => void window.dispatchEvent(new Event("resize")));
    act(() => rf.viewTo(view));
  }
  /** Presses in a live terminal, which selects it. */
  const typeIn = (id: string) => {
    fireEvent.mouseDown(nodeEl(id)!.querySelector(".live-body")!);
    expect(nodeEl(id)!.querySelector(".session-live.selected")).not.toBeNull();
  };
  const rectsOf = (...ids: string[]) =>
    ids.map((id) => {
      const [x, y] = shownAt(id);
      return { id, x, y, ...(nodeEl(id)!.querySelector(".session-live") ? LIVE : CARD) };
    });

  /** Motion on, and a clock the test moves: call it once the app shows. */
  const slideByHand = () => {
    reduceMotion(false);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "performance", "requestAnimationFrame", "cancelAnimationFrame"] });
  };
  const advance = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
  /** The rest of a slide, however far it is. */
  const settle = () => advance(400);
  const nextFrame = () => act(() => void vi.advanceTimersToNextFrame());

  /** Asks for `made` through the dialog; the result answers the request. */
  const submitChild = async (made: SessionInfo) => {
    let answer!: (s: SessionInfo) => void;
    vi.mocked(createSession).mockReturnValueOnce(new Promise((r) => (answer = r)));
    act(() => rf.props!.onConnectEnd!(...released(made.parent!, document.querySelector(".react-flow__pane")!)));
    const dialog = await screen.findByRole("form", { name: "New session" });
    fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: made.name } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    await waitFor(() => expect(createSession).toHaveBeenCalled());
    return answer;
  };

  describe("at once, with reduced motion", () => {
    it("your_terminal_stays_put_when_a_session_ends", async () => {
      // b is left of the terminal a, c right of it.
      const list = tree(kid("b", 0), kid("a", 300), kid("c", 600));
      await open(list, TIDY, { x: 40, y: 30, zoom: 1 }, ["a"]);
      typeIn("a");
      const before = onScreen("a");
      expect(shownAt("a")).toEqual([252, 192]);
      emit({ type: "session_removed", id: "b" });
      expect(shownAt("a")).toEqual([0, 192]);
      expectAt("a", before);
      // The last one to its right: only its parent moves.
      emit({ type: "session_removed", id: "c" });
      expectAt("a", before);
      // At another zoom, too.
      act(() => rf.viewTo({ x: 100, y: 20, zoom: 0.5 }));
      const small = onScreen("a");
      emit({ type: "session_added", session: sess("r", { position: { x: -900, y: 0 } }) });
      expect(shownAt("a")).toEqual([316, 192]);
      expectAt("a", small);
    });

    it("a_card_someone_else_made_leaves_your_terminal_in_place", async () => {
      // An agent starts a worker under main, left of main's terminal sibling.
      const list = [sess("r", { position: { x: 0, y: 0 } }), sess("x", { position: { x: 900, y: 0 } }), sess("k1", { parent: "r" })];
      await open(list, TIDY, { x: 0, y: 0, zoom: 1 }, ["x"]);
      typeIn("x");
      const before = onScreen("x");
      const was = shownAt("x");
      emit({ type: "session_added", session: sess("k2", { parent: "r", position: null, created_at: 5 }) });
      expect(shownAt("x")).not.toEqual(was);
      expectAt("x", before);
    });

    it("without_a_terminal_the_parent_of_a_new_card_stays_put", async () => {
      const list = [sess("r", { position: { x: 0, y: 0 } }), sess("main", { position: { x: 900, y: 0 } }), kid("a", 900), sess("k", { parent: "r" })];
      await open(list, TIDY, { x: 0, y: 0, zoom: 0.8 });
      const before = onScreen("main");
      const was = shownAt("main");
      emit({ type: "session_added", session: kid("b", null, 5) });
      expect(shownAt("main")).not.toEqual(was);
      expectAt("main", before);
    });

    it("the_closed_card_stays_put", async () => {
      // Another terminal is open and selected: what you closed still wins.
      await open(abc(), TIDY, { x: 15, y: 25, zoom: 1 }, ["main", "c"]);
      typeIn("c");
      const before = onScreen("main");
      const was = shownAt("main");
      toggle("main", "Close terminal");
      expect(shownAt("main")).not.toEqual(was);
      expectAt("main", before);
    });

    it("otherwise_the_first_root_stays_put", async () => {
      await open(abc(), TIDY, { x: 15, y: 25, zoom: 1 });
      const before = onScreen("main");
      emit({ type: "session_removed", id: "c" });
      expect(shownAt("main")).toEqual([126, 0]);
      expectAt("main", before);
    });

    describe("when the window is resized", () => {
      let reports: (() => void)[] = [];
      beforeEach(() => {
        reports = [];
        const Stub = ResizeObserver;
        vi.stubGlobal(
          "ResizeObserver",
          class extends Stub {
            constructor(private report: ResizeObserverCallback) {
              super(report);
            }
            observe(el: Element) {
              if (el.matches(".main")) reports.push(() => this.report([], this));
              else super.observe(el);
            }
          },
        );
      });
      afterEach(() => vi.unstubAllGlobals());

      /** The window gets the size of PANE: open terminals become 1280 × 800. */
      const resize = async ({ w, h } = PANE) => {
        Object.defineProperties(document.querySelector(".main")!, {
          clientWidth: { configurable: true, value: w },
          clientHeight: { configurable: true, value: h },
        });
        reports.forEach((r) => r());
        await act(() => new Promise((r) => setTimeout(r, 200)));
      };

      it("the_terminal_in_use_stays_in_view", async () => {
        await open(abc(), HOME, { x: 700, y: 400, zoom: 1 }, ["a"]);
        typeIn("a");
        await resize();
        expect(nodeEl("a")!.style.width).toBe("1280px");
        expect(nodeEl("a")!.style.height).toBe("800px");
        expect(onScreen("a")).toEqual({ x: PANE.w - 24 - 1280, y: PANE.h - 24 - 800 });
      });

      it("the_view_goes_to_no_terminal_that_isn't_in_use", async () => {
        await open(abc(), HOME, { x: 700, y: 400, zoom: 1 }, ["a"]);
        await resize();
        expect(nodeEl("a")!.style.width).toBe("1280px");
        expect(rf.viewport()).toEqual({ x: 700, y: 400, zoom: 1 });
      });

      it("the_canvas_has_the_new_size_after_full_size", async () => {
        await open(abc(), HOME, { x: 100, y: 50, zoom: 1 }, ["a"]);
        typeIn("a");
        fireEvent.keyDown(window, { key: "Enter", code: "Enter", metaKey: true });
        expect(document.querySelector(".fullsize")).not.toBeNull();
        await resize();
        fireEvent.keyDown(window, { key: "Enter", code: "Enter", metaKey: true });
        expect(document.querySelector(".fullsize")).toBeNull();
        expect(nodeEl("a")!.style.width).toBe("1280px");
      });

      it("a_resize_while_full_size_brings_the_terminal_in_use_into_view_on_return", async () => {
        const pane = { w: 1000, h: 700 };
        await open(abc(), HOME, { x: 300, y: 50, zoom: 1 }, ["a"]);
        await resize();
        typeIn("a");
        act(() => rf.viewTo({ x: 300, y: 50, zoom: 1 }));
        const enter = () => fireEvent.keyDown(window, { key: "Enter", code: "Enter", metaKey: true });
        enter();
        await resize(pane);
        // React Flow reads the new canvas's size from its element.
        const [w, h] = ["offsetWidth", "offsetHeight"].map((k) => Object.getOwnPropertyDescriptor(HTMLElement.prototype, k)!);
        const sized = (d: PropertyDescriptor, is: number) => ({
          configurable: true,
          get(this: HTMLElement) {
            return this.matches(".react-flow__renderer") ? is : (d.get!.call(this) as number);
          },
        });
        Object.defineProperties(HTMLElement.prototype, { offsetWidth: sized(w!, pane.w), offsetHeight: sized(h!, pane.h) });
        try {
          enter();
          await waitFor(() => expect(onScreen("a").x).toBe(pane.w - 24 - 800));
          expect(nodeEl("a")!.style.width).toBe("800px");
          expect(onScreen("a").y).toBeLessThanOrEqual(pane.h - 24 - 560);
        } finally {
          Object.defineProperties(HTMLElement.prototype, { offsetWidth: w!, offsetHeight: h! });
        }
      });

      it("a_resize_behind_a_dialog_keeps_the_terminal_in_view", async () => {
        await open(abc(), HOME, { x: 700, y: 400, zoom: 1 }, ["a"]);
        typeIn("a");
        fireEvent.keyDown(window, { key: ",", code: "Comma", metaKey: true });
        await screen.findByRole("dialog", { name: "Settings" });
        await resize();
        expect(onScreen("a")).toEqual({ x: PANE.w - 24 - 1280, y: PANE.h - 24 - 800 });
      });
    });

    it("the_view_of_a_free_workspace_stays_when_nothing_is_kept", async () => {
      await open(abc(), HOME, { x: 15, y: 25, zoom: 1 });
      emit({ type: "session_removed", id: "c" });
      expect(rf.viewport()).toEqual({ x: 15, y: 25, zoom: 1 });
    });

    /** Makes a session through the dialog; rlyehd's event comes before or after the answer. */
    const createChild = async (made: SessionInfo, order: string) => {
      const answer = await submitChild(made);
      if (order === "event first") emit({ type: "session_added", session: made });
      await act(async () => answer(made));
      if (order === "answer first") emit({ type: "session_added", session: made });
      await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
    };

    it.each(["event first", "answer first"])("a_new_card_comes_into_view: %s", async (order) => {
      // c, the last child, ends 10 px before the right edge.
      await open(abc(), TIDY, { x: PANE.w - 10 - (504 + CARD.w), y: 30, zoom: 1 }, ["c"]);
      act(() => rf.viewTo({ x: PANE.w - 10 - (1004 + LIVE.w - 500), y: 30, zoom: 1 }));
      typeIn("c");
      await createChild(kid("d", null, 5), order);
      const p = onScreen("d");
      expect(p.x).toBeGreaterThanOrEqual(24);
      expect(p.x + CARD.w).toBeCloseTo(PANE.w - 24, 6);
      expect(p.y).toBeGreaterThanOrEqual(24);
      expect(p.y + CARD.h).toBeLessThanOrEqual(PANE.h - 24);
    });

    it("a_new_card_stays_clear_of_the_message_panel", async () => {
      // Its place is in the view, but where the open panel covers it.
      await open(abc(), TIDY, { x: PANE.w - 200 - (756 + CARD.w), y: 30, zoom: 1 });
      fireEvent.click(document.querySelector('.react-flow__edge[data-id="main->a"]')!);
      const panel = screen.getByRole("complementary", { name: "Messages" });
      await createChild(kid("d", null, 5), "event first");
      expect(shownAt("d")).toEqual([756, 192]);
      expect(panel.isConnected).toBe(true);
      expect(onScreen("d").x + CARD.w).toBeCloseTo(PANE.w - PANEL_WIDTH - 24, 6);
      expect(panel.style.width).toBe(`${PANEL_WIDTH}px`);

      // With the panel closed, a card may be shown there.
      fireEvent.click(within(panel).getByRole("button", { name: "close" }));
      await createChild(kid("e", null, 6), "event first");
      expect(onScreen("e").x + CARD.w).toBeGreaterThan(PANE.w - PANEL_WIDTH);
      expect(onScreen("e").x + CARD.w).toBeLessThanOrEqual(PANE.w - 24);
    });

    it("an_open_brief_leaves_room_for_the_terminal_it_opens", async () => {
      await open(abc(), TIDY, { x: 0, y: 0, zoom: 0.6 });
      emit({ type: "brief", brief: { session: "b", name: "Fix it" } });
      fireEvent.click(within(nodeEl("b")!).getByRole("button", { name: "Brief" }));
      const panel = screen.getByRole("complementary", { name: "Brief" });
      expect(panel.style.width).toBe(`${PANEL_WIDTH}px`);
      fireEvent.click(within(panel).getByRole("button", { name: "open terminal" }));
      expect(nodeEl("b")!.querySelector(".session-live.selected")).not.toBeNull();
      expect(rf.viewport().zoom).toBe(1);
      // In the middle of what the panel leaves free.
      expect(onScreen("b")).toEqual({ x: (PANE.w - PANEL_WIDTH - LIVE.w) / 2, y: (PANE.h - LIVE.h) / 2 });

      // Already open: it is brought back into view, not closed.
      const again = (w: number, h: number) => {
        Object.defineProperties(document.querySelector(".react-flow__renderer")!, {
          offsetWidth: { configurable: true, value: w },
          offsetHeight: { configurable: true, value: h },
        });
        act(() => void window.dispatchEvent(new Event("resize")));
        act(() => rf.viewTo({ x: 5000, y: 0, zoom: 0.5 }));
        fireEvent.click(within(panel).getByRole("button", { name: "open terminal" }));
        expect(nodeEl("b")!.querySelector(".session-live.selected")).not.toBeNull();
        expect(rf.viewport().zoom).toBe(1);
        return onScreen("b");
      };
      // It just fits: in the middle, however little is around it.
      expect(again(LIVE.w + PANEL_WIDTH + 20, LIVE.h + 20)).toEqual({ x: 10, y: 10 });
      // Too narrow for all of it: its left edge shows, and it stays in the middle from top to bottom.
      expect(again(LIVE.w + PANEL_WIDTH - 84, LIVE.h + 20)).toEqual({ x: 24, y: 10 });
    });

    describe("a panel that would cover its card", () => {
      /** c ends 50 px before the right edge, its top 5 px below the upper one. */
      const covered = { x: PANE.w - 50 - (504 + CARD.w), y: 5 - 192, zoom: 1 };
      const clear = { x: PANE.w - PANEL_WIDTH - 24 - CARD.w, y: 24 };
      const inCard = (id: string, name: string | RegExp) => within(nodeEl(id)!).getByRole("button", { name });
      const start = async (view: Viewport = covered, live: string[] = []) => {
        vi.mocked(listIssues).mockResolvedValue({
          workspace: "default",
          issues: [{ key: "#7", title: "Seven", url: "https://t.example/7", updated_at: "2026-12-23T10:00:00Z" }],
        });
        await open(abc(), TIDY, view, live);
        emit({ type: "brief", brief: { session: "c", issue: { key: "#7", title: "Seven", url: "https://t.example/7", open: true } } });
        emit({ type: "message", message: { id: 1, from: "c", from_name: "c", to: "main", to_name: "main", text: "hi", summary: null, at: 1, read: true } });
        await flush();
        expect(rf.viewport()).toEqual(view);
      };
      afterEach(() => void vi.mocked(listIssues).mockImplementation(async (workspace) => ({ workspace, issues: [] })));

      it.each([
        ["its ⓘ", () => fireEvent.click(inCard("c", "Brief"))],
        ["its ✉", () => fireEvent.click(inCard("c", /✉ 1/))],
        ["the issue list", () => fireEvent.click(button("in c"))],
      ])("moves_it_just_clear: %s", async (_name, openIt) => {
        await start();
        openIt();
        expect(screen.getByRole("complementary", { name: /Brief|Messages/ })).toBeTruthy();
        expectAt("c", clear);
      });

      it("a_childs_row_moves_the_child_clear", async () => {
        await start({ ...covered, x: covered.x - 200 });
        fireEvent.click(inCard("main", "Brief"));
        const view = rf.viewport();
        expect(onScreen("main").x + CARD.w).toBeLessThan(PANE.w - PANEL_WIDTH);
        fireEvent.click(within(screen.getByRole("complementary", { name: "Brief" })).getByRole("button", { name: /#7 Seven/ }));
        expect(rf.viewport()).not.toEqual(view);
        expectAt("c", clear);
      });

      it("a_card_beside_the_panel_stays_where_it_is", async () => {
        // Even right at the panel, and at the view's upper edge.
        const view = { ...covered, x: PANE.w - PANEL_WIDTH - (504 + CARD.w) };
        await start(view);
        fireEvent.click(inCard("c", "Brief"));
        expect(rf.viewport()).toEqual(view);
      });

      it("a_press_on_a_card_moves_nothing_under_the_pointer", async () => {
        await start();
        fireEvent.click(inCard("main", "Brief"));
        const view = rf.viewport();
        press(cardOf("c"));
        expect(within(screen.getByRole("complementary", { name: "Brief" })).getByRole("heading", { level: 2 }).textContent).toContain("Seven");
        expect(rf.viewport()).toEqual(view);
      });

      it.each([
        ["its ⓘ", () => fireEvent.click(inCard("c", "Brief"))],
        ["its ✉", () => fireEvent.click(inCard("c", /✉ 1/))],
        ["the issue list", () => fireEvent.click(button("in c"))],
      ])("nothing_moves_while_a_terminal_is_in_use: %s", async (_name, openIt) => {
        const view = { x: PANE.w - 50 - (1004 + CARD.w), y: 5 - 192, zoom: 1 };
        await start(view, ["b"]);
        typeIn("b");
        openIt();
        expect(screen.getByRole("complementary", { name: /Brief|Messages/ })).toBeTruthy();
        expect(rf.viewport()).toEqual(view);
      });
    });

    it.each(["event first", "answer first"])("the_parent_stays_put_when_the_new_card_is_in_view: %s", async (order) => {
      // r is the first root and a terminal is selected: neither is what is kept.
      const list = [sess("r", { position: { x: -900, y: 0 } }), ...abc()];
      await open(list, TIDY, { x: 60, y: 30, zoom: 0.5 }, ["a"]);
      act(() => rf.zoomTo(1));
      typeIn("a");
      act(() => rf.viewTo({ x: 60, y: 30, zoom: 0.5 }));
      const before = onScreen("main");
      const was = shownAt("main");
      await createChild(kid("d", null, 5), order);
      expect(shownAt("main")).not.toEqual(was);
      expectAt("main", before);
    });

    it("without_match_media_cards_jump_too", async () => {
      vi.stubGlobal("matchMedia", undefined);
      await open(abc(), TIDY, { x: 0, y: 0, zoom: 1 });
      toggle("b", "Open terminal");
      expect(shownAt("c")).toEqual([1004, 192]);
    });

    it("arrange_fits_the_tree", async () => {
      const wide = tree(...Array.from({ length: 9 }, (_, i) => kid(`k${i}`, i * 300)));
      await open(wide, HOME, { x: -700, y: 300, zoom: 1.4 });
      fireEvent.click(button("Arrange"));
      expect(shownAt("k8")).toEqual([8 * 252, 192]);
      const fit = fitViewport(rectsOf("main", ...wide.slice(1).map((s) => s.id)), PANE);
      expect(fit.zoom).toBeLessThan(1);
      expect(rf.viewport()).toEqual(fit);
      // Which is what pressing it again, or ⌘0, does.
      act(() => rf.viewTo({ x: 0, y: 0, zoom: 1 }));
      fireEvent.click(button("Arranged"));
      await waitFor(() => expect(rf.viewport()).toEqual(fit));
    });

    it.each([
      ["arranged", TIDY],
      ["hand-placed", HOME],
    ])("open_all_and_close_all_fit_the_new_sizes_%s", async (_layout, ws) => {
      await open(abc(), ws, { x: -700, y: 300, zoom: 1.4 });
      const ids = ["main", "a", "b", "c"];
      const cards = rectsOf(...ids);

      fireEvent.click(button("Open all"));
      const terminals = rectsOf(...ids);
      expect(terminals.map((r) => r.w)).toEqual(ids.map(() => LIVE.w));
      expect(rf.viewport()).toEqual(fitViewport(terminals, PANE));

      fireEvent.click(button("Close all"));
      expect(rectsOf(...ids)).toEqual(cards);
      expect(rf.viewport()).toEqual(fitViewport(cards, PANE));
      expect(fitViewport(cards, PANE)).not.toEqual(fitViewport(terminals, PANE));
    });
  });

  it("cards_slide_over_200_ms", async () => {
    await open(abc(), TIDY, { x: 0, y: 0, zoom: 0.6 });
    slideByHand();
    toggle("b", "Open terminal");
    expect(shownAt("c")).toEqual([504, 192]);
    advance(100);
    const [half] = shownAt("c");
    expect(half).toBeGreaterThan(504 + 250);
    expect(half).toBeLessThan(1004);
    // Its connector comes along.
    const line = document.querySelector('.react-flow__edge[data-id="main->c"] .react-flow__edge-path')!.getAttribute("d")!;
    expect(line).not.toContain(`${1004 + CARD.w / 2},`);

    // Something unrelated half-way neither restarts the slide nor renders any node but its own.
    emit({ type: "state_changed", id: "a", state: "working" });
    labelled.ids.length = 0;
    advance(100);
    nextFrame();
    expect(shownAt("c")).toEqual([1004, 192]);
    expect(shownAt("main")).toEqual([502, 0]);
    expect(labelled.ids).toEqual([]);
    // The opened card is in the middle, at 1:1.
    expect(rf.viewport()).toEqual({ x: PANE.w / 2 - (252 + 360), y: PANE.h / 2 - (192 + 230), zoom: 1 });

    await act(async () => void (await vi.advanceTimersByTimeAsync(500)));
    expect(vi.mocked(attach).mock.calls.map(([id]) => id)).toEqual(["b"]);
  });

  it("opening_a_terminal_leaves_another_branch_alone", async () => {
    const a1 = sess("a1", { parent: "a" });
    await open([...tree(kid("a", 0), kid("b", 300)), a1], TIDY, { x: 0, y: 0, zoom: 0.6 });
    const line = () => document.querySelector('.react-flow__edge[data-id="a->a1"] .react-flow__edge-path')!.getAttribute("d")!;
    const before = line();
    slideByHand();
    toggle("b", "Open terminal");
    for (let i = 0; i < 16; i++) {
      expect(shownAt("a1")).toEqual([0, 384]);
      expect(line()).toBe(before);
      nextFrame();
    }
    expect(shownAt("b")).toEqual([252, 192]);
  });

  it("the_kept_card_does_not_move_at_any_frame", async () => {
    await open(abc(), TIDY, { x: 13.3, y: 25, zoom: 0.7 }, ["main"]);
    slideByHand();
    const before = onScreen("main");
    const xs = new Set<number>();
    toggle("main", "Close terminal");
    for (let i = 0; i < 16; i++) {
      // Seen as the frame ends, as it is painted: not after act() has rendered the rest.
      act(() => {
        vi.advanceTimersToNextFrame();
        expectAt("main", before);
      });
      xs.add(shownAt("main")[0]);
    }
    expect(shownAt("main")).toEqual([252, 0]);
    expect(xs.size).toBeGreaterThan(8);
  });

  it("a_second_change_during_a_slide_goes_on_from_there", async () => {
    await open(abc(), TIDY, { x: 0, y: 0, zoom: 0.6 });
    slideByHand();
    toggle("b", "Open terminal");
    advance(100);
    const [half] = shownAt("c");
    // Another session ends meanwhile: the opened card still ends up centred.
    emit({ type: "session_removed", id: "a" });
    expect(shownAt("c")[0]).toBeCloseTo(half, 6);
    settle();
    expect(shownAt("b")).toEqual([0, 192]);
    expect(shownAt("c")).toEqual([752, 192]);
    expect(rf.viewport()).toEqual({ x: PANE.w / 2 - 360, y: PANE.h / 2 - (192 + 230), zoom: 1 });
  });

  it("an_answer_during_the_slide_keeps_the_same_card_in_place", async () => {
    // r, the first root, would be kept if the new card's parent were forgotten.
    await open([sess("r", { position: { x: -900, y: 0 } }), ...abc()], TIDY, { x: 60, y: 30, zoom: 0.5 });
    const made = kid("d", null, 5);
    const answer = await submitChild(made);
    slideByHand();
    const before = onScreen("main");
    const [was] = shownAt("main");
    emit({ type: "session_added", session: made });
    advance(60);
    expect(shownAt("main")[0]).toBeGreaterThan(was);
    expect(shownAt("main")[0]).toBeLessThan(was + 126);
    await act(async () => answer(made));
    settle();
    expect(shownAt("main")[0]).toBe(was + 126);
    expectAt("main", before);
  });

  it("a_pan_during_a_slide_is_yours", async () => {
    await open(abc(), TIDY, { x: 0, y: 0, zoom: 1 }, ["main"]);
    slideByHand();
    toggle("main", "Close terminal");
    advance(100);
    const yours = { x: 333, y: -44, zoom: 0.9 };
    act(() => rf.viewTo(yours));
    settle();
    expect(shownAt("main")).toEqual([252, 0]);
    expect(rf.viewport()).toEqual(yours);
  });

  it("a_pan_just_before_another_change_is_yours_too", async () => {
    await open(abc(), TIDY, { x: 0, y: 0, zoom: 0.6 });
    slideByHand();
    toggle("b", "Open terminal");
    advance(100);
    // No frame in between: the view is not taken to b after all.
    act(() => rf.viewTo({ x: 333, y: -44, zoom: 0.9 }));
    const b = onScreen("b");
    emit({ type: "session_removed", id: "a" });
    settle();
    expect(shownAt("b")).toEqual([0, 192]);
    expect(rf.viewport().zoom).toBe(0.9);
    expectAt("b", b);
  });

  it("arrange_slides_to_the_whole_tree", async () => {
    await open(tree(kid("a", 0), kid("b", 3000)), HOME, { x: 5, y: 5, zoom: 1 });
    slideByHand();
    fireEvent.click(button("Arrange"));
    advance(100);
    const [x] = shownAt("b");
    expect(x).toBeGreaterThan(252);
    expect(x).toBeLessThan(3000);
    // Pressed again on the way (a double-click): still the finished tree.
    fireEvent.click(button("Arranged"));
    settle();
    expect(shownAt("b")).toEqual([252, 192]);
    expect(rf.viewport()).toEqual(fitViewport(rectsOf("main", "a", "b"), PANE));
  });

  describe("back from full-size", () => {
    const view = { x: -840, y: -36, zoom: 1 };
    /** a and c open, c (at 1004, 192) selected and in the middle of a 1048 × 772 canvas. */
    const openC = async () => {
      await open(abc(), TIDY, view, ["a", "c"]);
      typeIn("c");
      expect(shownAt("c")).toEqual([1004, 192]);
      slideByHand();
      cmd("Enter");
      expect(document.querySelector(".fullsize")).not.toBeNull();
    };

    it.each<[string, Event, number]>([
      ["a sibling ended", { type: "session_removed", id: "a" }, 252],
      ["a sibling was created", { type: "session_added", session: kid("a0", -300) }, 1256],
    ])("your_terminal_is_where_it_was_on_screen: %s", async (_name, meanwhile, x) => {
      await openC();
      emit(meanwhile);
      settle();
      cmd("Enter");
      // From the first frame on, and nothing slides.
      for (let i = 0; i < 14; i++) {
        expect(shownAt("c")).toEqual([x, 192]);
        expect(onScreen("c")).toEqual({ x: 164, y: 156 });
        nextFrame();
      }
    });

    it("the_view_is_as_it_was_after_picking_another_session", async () => {
      await openC();
      fireEvent.click(within(screen.getByRole("group", { name: "Mini-map" })).getByRole("button", { name: "b" }));
      emit({ type: "session_removed", id: "a" });
      cmd("Enter");
      settle();
      expect(cardOf("b").classList.contains("selected")).toBe(true);
      expect(rf.viewport()).toEqual(view);
    });

    it("the_view_is_as_it_was_when_the_session_itself_ended", async () => {
      await openC();
      emit({ type: "session_removed", id: "c" });
      settle();
      expect(nodeEl("b")).not.toBeNull();
      expect(rf.viewport()).toEqual(view);
    });

    // main moves as it opens, b doesn't.
    it.each([["b", 252, 192], ["main", 2, 0]])("the_view_is_where_the_slide_was_to_end: %s", async (id, x, y) => {
      await open(abc(), TIDY, { x: 0, y: 0, zoom: 0.6 });
      slideByHand();
      toggle(id, "Open terminal");
      advance(50);
      cmd("Enter");
      settle();
      cmd("Enter");
      settle();
      expect(rf.viewport()).toEqual({ x: PANE.w / 2 - (x + 360), y: PANE.h / 2 - (y + 230), zoom: 1 });
    });
  });

  describe("a drag", () => {
    const move = (id: string, position: { x: number; y: number }, dragging: boolean) =>
      rf.props!.onNodesChange!(new NodeChangeset([{ type: "position", id, position, dragging }]));
    const node = (id: string) => rf.props!.nodes!.find((n) => n.id === id)!;
    const grab = (id: string) => act(() => rf.props!.onNodeDragStart!(new MouseEvent("mousemove"), node(id), [node(id)]));
    const drop = (id: string, position: { x: number; y: number }) => {
      const n = { ...node(id), position };
      act(() => {
        move(id, position, false);
        rf.props!.onNodeDragStop!(new MouseEvent("mouseup"), n, [n]);
      });
    };
    const all = () => Object.fromEntries(["main", "a", "b", "c"].map((id) => [id, shownAt(id)]));

    it("leaving_the_tidy_state_slides_and_pans_nothing", async () => {
      await open(abc(), TIDY, { x: 12, y: 34, zoom: 1 }, ["b"]);
      typeIn("b");
      slideByHand();
      const before = all();
      // The terminal itself, selected and live.
      grab("b");
      act(() => move("b", { x: 300, y: 400 }, true));
      drop("b", { x: 300.4, y: 400.3 });
      const after = { ...before, b: [300, 400] };
      expect(all()).toEqual(after);
      for (let i = 0; i < 14; i++) {
        nextFrame();
        expect(all()).toEqual(after);
        expect(rf.viewport()).toEqual({ x: 12, y: 34, zoom: 1 });
      }
      expect(button("Arrange")).toBeTruthy();
    });

    it("a_dragged_card_stays_under_the_pointer_when_the_rest_slides", async () => {
      await open(abc(), TIDY, { x: 12, y: 34, zoom: 1 });
      slideByHand();
      grab("c");
      act(() => move("c", { x: 700, y: 500 }, true));
      emit({ type: "session_removed", id: "a" });
      advance(100);
      expect(shownAt("b")[0]).toBeGreaterThan(0);
      expect(shownAt("b")[0]).toBeLessThan(252);
      expect(shownAt("c")).toEqual([700, 500]);
      expect(rf.viewport()).toEqual({ x: 12, y: 34, zoom: 1 });
      settle();
      expect(shownAt("b")).toEqual([0, 192]);
      expect(shownAt("c")).toEqual([700, 500]);
    });

    it("neighbours_slide_aside_for_a_dropped_card_and_the_view_stays", async () => {
      const list = [sess("t"), sess("x", { position: { x: 0, y: 900 } }), sess("y", { position: { x: 760, y: 0 } })];
      await open(list, HOME, { x: 12, y: 34, zoom: 1 }, ["t"]);
      typeIn("t");
      slideByHand();
      grab("t");
      act(() => move("t", { x: 300, y: 0 }, true));
      drop("t", { x: 300, y: 0 });
      expect(shownAt("t")).toEqual([300, 0]);
      advance(100);
      expect(shownAt("y")[0]).toBeGreaterThan(760);
      expect(shownAt("y")[0]).toBeLessThan(1052);
      settle();
      expect(shownAt("y")).toEqual([1052, 0]);
      expect(shownAt("t")).toEqual([300, 0]);
      expect(rf.viewport()).toEqual({ x: 12, y: 34, zoom: 1 });
    });

    it("a_card_grabbed_in_mid_slide_and_let_go_still_arrives", async () => {
      await open([sess("t"), sess("y", { position: { x: 252, y: 0 } })], HOME, { x: 0, y: 0, zoom: 1 });
      slideByHand();
      toggle("t", "Open terminal");
      advance(50);
      const [x, y] = shownAt("y");
      expect(x).toBeLessThan(752);
      grab("y");
      act(() => move("y", { x: x + 9, y }, true));
      settle();
      expect(shownAt("y")[0]).toBeCloseTo(x + 9, 6);
      // Let go where it was grabbed: not a move, so it goes where it belongs.
      drop("y", { x, y });
      settle();
      expect(shownAt("y")).toEqual([752, 0]);
      expect(setPosition).not.toHaveBeenCalled();
    });
  });
});

describe("many terminals at once open one per frame", () => {
  const SHOP: WorkspaceInfo = { ...HOME, id: "w2", name: "Shop" };
  const ids = ["a", "b", "c", "d"];
  const row = () => ids.map((id, i) => sess(id, { position: { x: i * 300, y: 0 } }));
  const button = (name: string) => screen.getByRole("button", { name });
  /** The sessions whose terminal is there, not only its frame. */
  const terminals = () => ids.filter((id) => nodeEl(id)?.querySelector(".term-host"));
  const now = () => act(async () => {});
  const frame = () => act(async () => void vi.advanceTimersToNextFrame());
  const pressIn = (id: string) => fireEvent.mouseDown(nodeEl(id)!.querySelector(".live-body")!);
  /** The keyboard in a's terminal; the test engine has nothing to focus. */
  const typeInto = (id: string) => {
    const keys = document.createElement("textarea");
    nodeEl(id)!.querySelector(".term-host")!.append(keys);
    keys.focus();
    expect(document.activeElement).toBe(keys);
  };

  async function openAll() {
    await renderApp([...row(), sess("x", { workspace: "w2" })], [HOME, SHOP]);
    await flush();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
    fireEvent.click(button("Open all"));
    await now();
    expect(terminals()).toEqual(["a"]);
  }

  it("the_layout_moves_only_once", async () => {
    await openAll();
    const layout = () => ids.map((id) => [shownAt(id), nodeEl(id)!.style.width, nodeEl(id)!.style.height]);
    const before = layout();
    expect(before.map(([, w]) => w)).toEqual(ids.map(() => `${LIVE.w}px`));
    const view = rf.viewport();
    for (const _ of ids) await frame();
    expect(terminals()).toEqual(ids);
    expect(layout()).toEqual(before);
    expect(rf.viewport()).toEqual(view);
    expect(termFocus).not.toHaveBeenCalled();
  });

  it("one_that_is_closed_or_ends_while_it_waits_is_skipped", async () => {
    await openAll();
    fireEvent.click(within(nodeEl("b")!).getByRole("button", { name: "Close terminal" }));
    act(() => fake.emit({ type: "session_removed", id: "c" }));
    await frame();
    expect(terminals()).toEqual(["a", "d"]);
    await frame();
    expect(vi.mocked(attach).mock.calls.map(([id]) => id)).toEqual(["a", "d"]);
  });

  it("a_press_in_a_waiting_one_makes_it_next_and_gives_it_the_keyboard", async () => {
    await openAll();
    pressIn("a");
    typeInto("a");
    termFocus.mockClear();
    pressIn("d");
    // What is typed until it is there goes to no other session.
    expect(document.activeElement).toBe(document.body);
    expect(termFocus).not.toHaveBeenCalled();
    await frame();
    expect(terminals()).toEqual(["a", "d"]);
    expect(termFocus).toHaveBeenCalledTimes(1);
    for (const _ of ids) await frame();
    expect(terminals()).toEqual(ids);
    expect(termFocus).toHaveBeenCalledTimes(1);
  });

  it("leaving_the_workspace_half_way_holds_up_nothing", async () => {
    localStorage.setItem("cthux.live.w2", JSON.stringify(["x"]));
    await openAll();
    fireEvent.click(screen.getByText("Shop"));
    await now();
    expect(nodeEl("x")!.querySelector(".term-host")).not.toBeNull();
    await frame();
    expect(vi.mocked(attach).mock.calls.map(([id]) => id)).toEqual(["a", "x"]);
    fireEvent.click(screen.getByText("Home"));
    await now();
    for (const _ of ids) await frame();
    expect(terminals()).toEqual(ids);
  });

  it("back_from_full_size_the_selected_one_comes_first", async () => {
    await openAll();
    pressIn("c");
    cmd("Enter");
    await now();
    expect(terminals()).toEqual([]);
    termFocus.mockClear();
    cmd("Enter");
    await now();
    expect(terminals()).toEqual(["c"]);
    expect(termFocus).toHaveBeenCalledTimes(1);
    for (const _ of ids) await frame();
    expect(terminals()).toEqual(ids);
  });
});

describe("notifications", () => {
  /** rlyehd's events, in its order. */
  const emit = (...evs: Event[]) => evs.forEach((ev) => act(() => fake.emit(ev)));
  /** After the render: the notices' delay runs on fake timers. */
  const fakeTimers = () => vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const advance = (ms: number) => act(() => vi.advanceTimersByTime(ms));

  it("needs_you_while_unfocused_notifies_once", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    // Already needing you at launch: no notification for that.
    await renderApp([
      sess("a", { name: "main", state: "working", activity: "Read main.rs" }),
      sess("b", { name: "kid", state: "needs_you", position: { x: 400, y: 0 } }),
      sess("d", { name: "docs", position: { x: 800, y: 0 } }),
    ]);
    fakeTimers();
    advance(1000);
    expect(notify).not.toHaveBeenCalled();

    // A permission request: rlyehd sends the new state, then the activity saying why.
    emit({ type: "state_changed", id: "a", state: "needs_you" });
    expect(notify).not.toHaveBeenCalled();
    emit({ type: "session_updated", session: sess("a", { name: "main", state: "needs_you", activity: "wants to use Bash" }) });
    expect(notify).toHaveBeenCalledTimes(1);
    expect(notify).toHaveBeenCalledWith("main needs you", "wants to use Bash");

    // The same state again, and re-announcements (as after a reconnect),
    // even of a change made while disconnected: nothing new.
    emit(
      { type: "state_changed", id: "a", state: "needs_you" },
      { type: "session_added", session: sess("a", { name: "main", state: "needs_you", activity: "wants to use Bash" }) },
      { type: "session_added", session: sess("d", { name: "docs", state: "needs_you", position: { x: 800, y: 0 } }) },
      { type: "state_changed", id: "d", state: "needs_you" },
      { type: "session_updated", session: sess("c", { name: "new", state: "needs_you" }) },
      { type: "state_changed", id: "zz", state: "needs_you" },
    );
    advance(1000);
    expect(notify).toHaveBeenCalledTimes(1);
  });

  it("needs_you_without_a_follow_up_notifies_after_the_delay", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    // An older activity is not why it needs you now (needs_you from an
    // Elicitation or Notification hook comes without a new one).
    await renderApp([
      sess("a", { name: "main", state: "working", activity: "Read main.rs" }),
      sess("b", { name: "kid", position: { x: 400, y: 0 } }),
    ]);
    fakeTimers();
    emit({ type: "state_changed", id: "a", state: "needs_you" });
    advance(249);
    expect(notify).not.toHaveBeenCalled();
    advance(1);
    expect(notify).toHaveBeenCalledTimes(1);
    expect(notify).toHaveBeenCalledWith("main needs you", "Waiting for your answer");

    // Out of needs_you, or gone, before the delay: nothing.
    emit({ type: "state_changed", id: "b", state: "needs_you" }, { type: "state_changed", id: "b", state: "working" });
    emit({ type: "state_changed", id: "b", state: "needs_you" }, { type: "session_removed", id: "b" });
    advance(1000);
    expect(notify).toHaveBeenCalledTimes(1);
  });

  it("no_notification_while_focused", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await renderApp([sess("a")]);
    fakeTimers();
    emit({ type: "state_changed", id: "a", state: "needs_you" });
    advance(1000);
    expect(notify).not.toHaveBeenCalled();
  });
});

describe("canvas fixes", () => {
  it("drop_near_a_handle_on_the_pane_still_opens_dialog", async () => {
    await renderApp([sess("p1", { name: "main" }), sess("q", { position: { x: 400, y: 0 } })]);
    // React Flow reports `toNode` whenever a handle is within its connection radius.
    act(() => rf.props!.onConnectEnd!(...released("p1", document.querySelector(".react-flow__pane")!, 300, 400, "q")));
    expect(await screen.findByRole("form", { name: "New session" })).not.toBeNull();
  });

  it("nodes_are_not_focusable_and_handles_dont_connect_on_click", async () => {
    await renderApp([sess("a")]);
    expect(rf.props!.connectOnClick).toBe(false);
    expect(rf.props!.nodesFocusable).toBe(false);
    expect(nodeEl("a")!.getAttribute("tabindex")).toBeNull();
  });

  it("pressing_a_card_selects_it", async () => {
    await renderApp([sess("a"), sess("b", { position: { x: 400, y: 0 } })]);
    press(cardOf("a"));
    expect(cardOf("a").classList.contains("selected")).toBe(true);
    press(document.querySelector(".react-flow__pane")!);
    await waitFor(() => expect(cardOf("a").classList.contains("selected")).toBe(false));
  });

  it("cmd_drag_does_not_toggle_live", async () => {
    await renderApp([sess("a")]);
    press(cardOf("a"), { metaKey: true, from: [10, 10], to: [80, 40] });
    await flush();
    expect(attach).not.toHaveBeenCalled();
    expect(localStorage.getItem("cthux.live.default")).toBeNull();

    press(cardOf("a"), { metaKey: true });
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));
    // The same on a live node's header, which is its drag handle.
    const header = nodeEl("a")!.querySelector(".live-header")!;
    press(header, { metaKey: true, from: [10, 10], to: [80, 40] });
    await flush();
    expect(nodeEl("a")!.querySelector(".session-live")).not.toBeNull();
    press(header, { metaKey: true });
    await waitFor(() => expect(nodeEl("a")!.querySelector(".session-card")).not.toBeNull());
  });

  it("a_press_under_4_px_is_a_click", async () => {
    await renderApp([sess("a")]);
    const card = cardOf("a");
    const movedBy = vi.fn();
    card.addEventListener("click", (e) => movedBy(e.clientX - 10));
    press(card, { metaKey: true, from: [10, 10], to: [14.5, 10] });
    await flush();
    expect(nodeEl("a")!.querySelector(".session-card")).not.toBeNull();
    press(card, { metaKey: true, from: [10, 10], to: [13.5, 10] });
    await waitFor(() => expect(nodeEl("a")!.querySelector(".session-live")).not.toBeNull());
    // The pointer did move by fractions of a pixel (jsdom could round them).
    expect(movedBy.mock.calls).toEqual([[4.5], [3.5]]);
  });

  it("cmd_t_avoids_a_pushed_card_and_its_home", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    // b's home sticks out left of a, which covers the rest: b is shown below.
    const home = { x: -90, y: -56 };
    await renderApp([sess("a", { position: { x: 120, y: -200 } }), sess("b", { position: home })]);
    expect(shownAt("b")).toEqual([-90, 292]);
    // The view's middle is canvas (0, 0) here: a card there would cover b's home.
    act(() => rf.zoomTo(1));
    vi.mocked(createSession).mockResolvedValue(sess("c", { name: "kid", position: { x: 2000, y: 0 } }));
    cmd("t", "KeyT");
    const dialog = await screen.findByRole("form", { name: "New session" });
    fireEvent.change(within(dialog).getByLabelText("Name"), { target: { value: "kid" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    await waitFor(() => expect(createSession).toHaveBeenCalledTimes(1));
    const { x, y } = vi.mocked(createSession).mock.calls[0][3] as { x: number; y: number };
    const covers = (at: { x: number; y: number }, w = 220, h = 112) => x < at.x + w && at.x < x + 220 && y < at.y + h && at.y < y + 112;
    expect(covers({ x: 120, y: -200 }, 720, 460)).toBe(false);
    expect(covers({ x: -90, y: 292 })).toBe(false);
    expect(covers(home), `a new root at ${x}, ${y}`).toBe(false);
    await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
  });

  it("cmd_click_live_makes_room_and_centres_without_saving", async () => {
    await renderApp([
      sess("a", { position: { x: 100, y: 50 } }),
      sess("b", { position: { x: 360, y: 50 } }),
      sess("c", { position: { x: 100, y: 1000 } }),
    ]);
    fireEvent.click(cardOf("a"), { metaKey: true });
    expect(rf.setCenter).toHaveBeenCalledTimes(1);
    expect(rf.setCenter).toHaveBeenCalledWith(100 + 360, 50 + 230, expect.objectContaining({ zoom: 1 }));
    // a grows to 720 × 460: b (overlapping) is shown to its right; a and c stay.
    await waitFor(() => expect(shownAt("b")).toEqual([852, 50]));
    expect(shownAt("a")).toEqual([100, 50]);
    expect(shownAt("c")).toEqual([100, 1000]);

    fireEvent.click(within(nodeEl("a")!).getByRole("button", { name: "Close terminal" }));
    await waitFor(() => expect(shownAt("b")).toEqual([360, 50]));
    expect(shownAt("a")).toEqual([100, 50]);
    await flush();
    expect(setPosition).not.toHaveBeenCalled();
  });

  it("press_in_a_live_terminal_off_1_to_1_zooms_instead", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a", { position: { x: 100, y: 50 } })]);
    await waitFor(() => expect(document.querySelector(".term-host")).not.toBeNull());
    const host = document.querySelector<HTMLElement>(".term-host")!;
    const terminalSaw = vi.fn();
    host.addEventListener("mousedown", terminalSaw);
    const zoom = () => Number(/scale\(([\d.]+)\)/.exec(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform)![1]);

    // As the fit on launch leaves it: below 1:1, where the terminal would
    // select at the wrong cells. The press only brings the terminal to 1:1.
    act(() => rf.zoomTo(0.7));
    expect(zoom()).toBe(0.7);
    expect(fireEvent.mouseDown(host, { button: 0, clientX: 40, clientY: 30 })).toBe(false); // default prevented
    expect(terminalSaw).not.toHaveBeenCalled();
    expect(rf.setCenter).toHaveBeenCalledTimes(1);
    expect(rf.setCenter).toHaveBeenCalledWith(100 + 360, 50 + 230, expect.objectContaining({ zoom: 1 }));
    expect(nodeEl("a")!.querySelector(".session-live.selected")).not.toBeNull();

    // At 1:1 (within rounding) the press is the terminal's.
    for (const z of [1, 1.005]) {
      act(() => rf.zoomTo(z));
      vi.mocked(rf.setCenter).mockClear();
      terminalSaw.mockClear();
      expect(fireEvent.mouseDown(host, { button: 0, clientX: 40, clientY: 30 })).toBe(true);
      expect(terminalSaw).toHaveBeenCalledTimes(1);
      expect(rf.setCenter).not.toHaveBeenCalled();
    }
  });

  it("a_swallowed_press_focuses_the_terminal", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a", { position: { x: 100, y: 50 } })]);
    await waitFor(() => expect(document.querySelector(".term-host")).not.toBeNull());
    const host = document.querySelector<HTMLElement>(".term-host")!;
    // Selected already (a press at 1:1), then the keyboard went elsewhere.
    act(() => rf.zoomTo(1));
    fireEvent.mouseDown(host, { button: 0, detail: 1 });
    await waitFor(() => expect(nodeEl("a")!.querySelector(".session-live.selected")).not.toBeNull());
    termFocus.mockClear();

    act(() => rf.zoomTo(0.7));
    expect(fireEvent.mouseDown(host, { button: 0, detail: 1, clientX: 40, clientY: 30 })).toBe(false);
    await waitFor(() => expect(termFocus).toHaveBeenCalled());
  });

  it("a_swallowed_press_swallows_the_rest_of_its_gesture", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a", { position: { x: 100, y: 50 } })]);
    await waitFor(() => expect(document.querySelector(".term-host")).not.toBeNull());
    const host = document.querySelector<HTMLElement>(".term-host")!;
    const saw: string[] = [];
    for (const t of ["mousedown", "mouseup", "click", "dblclick", "contextmenu"]) host.addEventListener(t, () => saw.push(t));
    const gesture = () => [
      fireEvent.mouseDown(host, { button: 0, detail: 1 }),
      fireEvent.mouseUp(host, { button: 0, detail: 1 }),
      fireEvent.click(host, { button: 0, detail: 1 }),
      // The second press of a double-click: by now the view may be at 1:1.
      (act(() => rf.zoomTo(1)), fireEvent.mouseDown(host, { button: 0, detail: 2 })),
      fireEvent.mouseUp(host, { button: 0, detail: 2 }),
      fireEvent.click(host, { button: 0, detail: 2 }),
      fireEvent.doubleClick(host, { button: 0, detail: 2 }),
    ];

    // Off 1:1: none of the double-click is the terminal's (ghostty-web would
    // copy the word at the wrong cell), nor a right-click's menu.
    act(() => rf.zoomTo(0.7));
    expect(gesture()).toEqual([false, false, false, false, false, false, false]);
    act(() => rf.zoomTo(0.7));
    expect(fireEvent.mouseDown(host, { button: 2, detail: 1 })).toBe(false);
    expect(fireEvent.contextMenu(host, { button: 2, detail: 1 })).toBe(false);
    expect(saw).toEqual([]);

    // At 1:1 a new gesture passes untouched.
    act(() => rf.zoomTo(1));
    expect(gesture()).toEqual([true, true, true, true, true, true, true]);
    expect(fireEvent.mouseDown(host, { button: 2, detail: 1 })).toBe(true);
    expect(fireEvent.contextMenu(host, { button: 2, detail: 1 })).toBe(true);
    expect(saw).toEqual(["mousedown", "mouseup", "click", "mousedown", "mouseup", "click", "dblclick", "mousedown", "contextmenu"]);
  });

  it("a_done_session_that_needs_you_is_not_dimmed", () => {
    const style = document.createElement("style");
    const here = decodeURIComponent(import.meta.url.replace(/^file:\/\//, ""));
    style.textContent = readFileSync(here.replace(/[^/]+$/, "styles.css"), "utf8");
    document.head.append(style);
    const node = (cls: string) => {
      const el = document.createElement("div");
      el.className = cls;
      document.body.append(el);
      return getComputedStyle(el).opacity;
    };
    expect(node("session-node session-card idle done")).toBe("0.5");
    expect(node("session-node session-card needs_you done")).toBe("1");
    expect(node("session-node session-live needs_you selected done")).toBe("1");
    style.remove();
  });

  it("list_workspaces_failing_still_shows_the_sessions_in_home", async () => {
    // E.g. a Plan-1 rlyehd that could not be replaced: no workspaces request.
    vi.mocked(listWorkspaces).mockRejectedValueOnce("unknown request: list_workspaces");
    await renderApp([sess("a", { workspace: null }), sess("b", { position: { x: 400, y: 0 } })], []);
    const nav = screen.getByRole("navigation", { name: "Workspaces and sessions" });
    const home = within(nav).getByRole("button", { name: /^Home/ });
    expect(home.getAttribute("aria-current")).toBe("true");
    expect(home.querySelector(".ws-count")!.textContent).toBe("2");
    expect(document.querySelector(".status")).toBeNull();
    // New sessions start in the home folder.
    cmd("t", "KeyT");
    const dialog = await screen.findByRole("form", { name: "New session" });
    expect((within(dialog).getByLabelText("Folder") as HTMLInputElement).value).toBe("/h");
  });

  it("detach_on_closing_live", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a")]);
    await waitFor(() => expect(clients()).toEqual(["a"]));
    fireEvent.click(nodeEl("a")!.querySelector(".live-header")!, { metaKey: true });
    await waitFor(() => expect(detach).toHaveBeenCalledWith(1));
    expect(clients()).toEqual([]);
  });

  it("detach_on_switching_workspace", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { workspace: "w2" })], [HOME, { id: "w2", name: "Shop", folder: "/shop", tidy: false }]);
    await waitFor(() => expect(clients()).toEqual(["a"]));
    cmd("2", "Digit2");
    await waitFor(() => expect(nodeEl("b")).not.toBeNull());
    await waitFor(() => expect(detach).toHaveBeenCalledWith(1));
    expect(clients()).toEqual([]);
  });

  it("detach_on_node_removal", async () => {
    const clients = trackClients();
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a"), sess("b", { position: { x: 900, y: 0 } })]);
    await waitFor(() => expect(clients()).toEqual(["a"]));
    act(() => fake.emit({ type: "session_removed", id: "a" }));
    await waitFor(() => expect(detach).toHaveBeenCalledWith(1));
    expect(nodeEl("a")).toBeNull();
    expect(clients()).toEqual([]);
  });

  it("cancel_is_disabled_while_create_is_in_flight", async () => {
    await renderApp([sess("a")]);
    let finish!: (s: SessionInfo) => void;
    vi.mocked(createSession).mockReturnValue(new Promise<SessionInfo>((r) => (finish = r)));
    cmd("t", "KeyT");
    const dialog = await screen.findByRole("form", { name: "New session" });
    const name = within(dialog).getByLabelText("Name");
    fireEvent.change(name, { target: { value: "kid" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create" }));
    const cancel = within(dialog).getByRole("button", { name: "Cancel" }) as HTMLButtonElement;
    await waitFor(() => expect(cancel.disabled).toBe(true));
    fireEvent.click(cancel);
    fireEvent.keyDown(name, { key: "Escape", code: "Escape" });
    fireEvent.mouseDown(document.querySelector(".overlay")!);
    expect(screen.queryByRole("form", { name: "New session" })).not.toBeNull();

    await act(async () => finish(sess("c1", { name: "kid", position: { x: 400, y: 0 } })));
    await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
    expect(nodeEl("c1")).not.toBeNull();
  });

  it("escape_closes_folder_candidates_first", async () => {
    await renderApp([sess("a")]);
    vi.mocked(completePath).mockResolvedValue({ completions: ["/h/pa/", "/h/pb/"], common_prefix: "/h/p" });
    cmd("t", "KeyT");
    const dialog = await screen.findByRole("form", { name: "New session" });
    const folder = within(dialog).getByLabelText("Folder");
    folder.focus();
    fireEvent.keyDown(folder, { key: "Tab", code: "Tab" });
    await screen.findByRole("listbox");
    fireEvent.keyDown(folder, { key: "Escape", code: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    fireEvent.keyDown(folder, { key: "Escape", code: "Escape", repeat: true });
    fireEvent.keyUp(folder, { key: "Escape", code: "Escape" });
    expect(screen.queryByRole("form", { name: "New session" })).not.toBeNull();
    fireEvent.keyDown(folder, { key: "Escape", code: "Escape" });
    fireEvent.keyUp(folder, { key: "Escape", code: "Escape" });
    expect(screen.queryByRole("form", { name: "New session" })).toBeNull();
  });

  describe.each([
    {
      form: "New session",
      open: () => cmd("t", "KeyT"),
      pending: () => {
        let [finish, fail] = [(_: SessionInfo) => {}, (_: CreateError) => {}];
        vi.mocked(createSession).mockReturnValueOnce(new Promise((ok, no) => ([finish, fail] = [ok, no])));
        return { finish: () => finish(sess("c1", { name: "kid" })), fail: (e: CreateError) => fail(e) };
      },
      failed: "Couldn't start kid",
    },
    {
      form: "New workspace",
      open: () => fireEvent.click(screen.getByRole("button", { name: /workspace$/ })),
      pending: () => {
        let [finish, fail] = [(_: WorkspaceInfo) => {}, (_: CreateError) => {}];
        vi.mocked(createWorkspace).mockReturnValueOnce(new Promise((ok, no) => ([finish, fail] = [ok, no])));
        return { finish: () => finish({ id: "w9", name: "kid", folder: "/h", tidy: false }), fail: (e: CreateError) => fail(e) };
      },
      failed: "Couldn't create kid",
    },
  ])("$form", ({ form, open, pending, failed }) => {
    // Taking away what has the focus makes jsdom ask for a frame, on setTimeout: never run, it would hold up those of every later test.
    afterEach(() => {
      cleanup();
      if (vi.isFakeTimers()) vi.runOnlyPendingTimers();
      vi.useRealTimers();
    });
    const dialog = () => screen.queryByRole("form", { name: form });
    const button = (name: string) => within(dialog()!).queryByRole<HTMLButtonElement>("button", { name });
    const pass = (ms: number) => act(async () => void vi.advanceTimersByTime(ms));
    const esc = (type: "keyDown" | "keyUp", repeat = false) =>
      fireEvent[type](within(dialog()!).getByLabelText("Name"), { key: "Escape", code: "Escape", repeat });
    /** Create is pressed, and no answer comes. */
    const wait = async () => {
      await renderApp([sess("a")]);
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      const answer = pending();
      open();
      fireEvent.change(within(dialog()!).getByLabelText("Name"), { target: { value: "kid" } });
      fireEvent.click(button("Create")!);
      await pass(0);
      return answer;
    };
    const current = () => screen.getByRole("navigation", { name: "Workspaces and sessions" }).querySelector('[aria-current="true"]')!.textContent;

    it("esc_closes_when_it_is_released", async () => {
      await renderApp([sess("a")]);
      open();
      // Pressed elsewhere, or held since before it opened.
      esc("keyUp");
      esc("keyDown", true);
      esc("keyUp");
      expect(dialog()).not.toBeNull();
      esc("keyDown");
      esc("keyDown", true);
      expect(dialog()).not.toBeNull();
      esc("keyUp");
      expect(dialog()).toBeNull();
    });

    it("it_can_be_hidden_after_15_seconds [session.hide]", async () => {
      const { finish } = await wait();
      const before = current();
      await pass(14_900);
      expect(button("Hide")).toBeNull();
      expect(button("Cancel")!.disabled).toBe(true);
      await pass(100);
      expect(button("Cancel")).toBeNull();
      fireEvent.click(button("Hide")!);
      expect(dialog()).toBeNull();
      // It comes as an event; you are somewhere else by now.
      await act(async () => finish());
      expect(current()).toBe(before);
      expect(document.querySelector(".react-flow__node .selected")).toBeNull();
      expect(document.querySelector(".overlay")).toBeNull();
    });

    it.each([
      ["Esc", () => (esc("keyDown"), esc("keyUp"))],
      ["a click outside", () => fireEvent.mouseDown(document.querySelector(".overlay")!)],
    ])("then_it_closes_with: %s", async (_name, close) => {
      await wait();
      close();
      expect(dialog()).not.toBeNull();
      await pass(15_000);
      close();
      expect(dialog()).toBeNull();
    });

    it("a_failure_after_hiding_is_told [session.hide-failed]", async () => {
      const { fail } = await wait();
      await pass(15_000);
      fireEvent.click(button("Hide")!);
      await act(async () => fail({ code: "spawn_failed", message: "No room.", suggestion: null }));
      const told = screen.getByRole("dialog", { name: failed });
      expect(told.textContent).toContain("No room.");
      fireEvent.click(within(told).getByRole("button", { name: "Close" }));
      expect(document.querySelector(".overlay")).toBeNull();
    });

    it("each_try_waits_15_seconds_again", async () => {
      const { fail } = await wait();
      await pass(15_000);
      await act(async () => fail({ code: "spawn_failed", message: "No room.", suggestion: null }));
      expect(button("Cancel")!.disabled).toBe(false);
      pending();
      fireEvent.click(button("Create")!);
      await pass(14_900);
      expect(button("Hide")).toBeNull();
    });
  });
});

describe("FolderField", () => {
  function Harness({ start }: { start: string }) {
    const [v, setV] = useState(start);
    return <FolderField value={v} onChange={setV} base="/w" />;
  }

  it("empty_completion_moves_focus_on_only_from_the_field", async () => {
    render(
      <>
        <Harness start="/w/none" />
        <button type="button">elsewhere</button>
      </>,
    );
    const input = screen.getByLabelText("Folder") as HTMLInputElement;
    const choose = screen.getByRole("button", { name: "Choose…" });
    const elsewhere = screen.getByRole("button", { name: "elsewhere" });

    vi.mocked(completePath).mockResolvedValueOnce({ completions: [], common_prefix: "/w/none" });
    input.focus();
    fireEvent.keyDown(input, { key: "Tab", code: "Tab" });
    await waitFor(() => expect(document.activeElement).toBe(choose));

    let answer!: (r: { completions: string[]; common_prefix: string }) => void;
    vi.mocked(completePath).mockReturnValueOnce(new Promise((r) => (answer = r)));
    input.focus();
    fireEvent.keyDown(input, { key: "Tab", code: "Tab" });
    elsewhere.focus();
    await act(async () => answer({ completions: [], common_prefix: "/w/none" }));
    expect(document.activeElement).toBe(elsewhere);
  });

  it("choose_passes_only_an_absolute_default_path", async () => {
    render(<Harness start="~/x" />);
    const choose = screen.getByRole("button", { name: "Choose…" });
    fireEvent.click(choose);
    await waitFor(() => expect(pickFolder).toHaveBeenCalledTimes(1));
    expect(pickFolder).toHaveBeenLastCalledWith("/h/x");

    vi.mocked(homeDir).mockRejectedValueOnce(new Error("no home"));
    fireEvent.click(choose);
    await waitFor(() => expect(pickFolder).toHaveBeenCalledTimes(2));
    expect(pickFolder).toHaveBeenLastCalledWith(undefined);
  });

  it("tab_completes_in_folder_field", async () => {
    render(<Harness start="/w/x" />);
    vi.mocked(completePath).mockResolvedValue({ completions: ["/w/xyz/"], common_prefix: "/w/xyz/" });
    const input = screen.getByLabelText("Folder") as HTMLInputElement;
    input.focus();
    expect(fireEvent.keyDown(input, { key: "Tab", code: "Tab" })).toBe(false); // default prevented: focus stays
    await waitFor(() => expect(input.value).toBe("/w/xyz/"));
    expect(completePath).toHaveBeenCalledWith("/w/x", "/w");
    expect(document.activeElement).toBe(input);
  });

  it("lists several candidates and keeps Tab while they show", async () => {
    render(<Harness start="/w/p" />);
    vi.mocked(completePath).mockResolvedValue({ completions: ["/w/pa/", "/w/pb/"], common_prefix: "/w/p" });
    const input = screen.getByLabelText("Folder") as HTMLInputElement;
    input.focus();
    fireEvent.keyDown(input, { key: "Tab", code: "Tab" });
    const list = await screen.findByRole("listbox");
    expect(within(list).getAllByRole("option")).toHaveLength(2);
    expect(fireEvent.keyDown(input, { key: "Tab", code: "Tab" })).toBe(false);
    fireEvent.click(within(list).getByText("pb/"));
    expect(input.value).toBe("/w/pb/");
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});

describe("messages", () => {
  const msg = (id: number, from: string, to: string, over: Partial<MessageInfo> = {}): MessageInfo => ({
    id,
    from,
    from_name: from,
    to,
    to_name: to,
    text: `text ${id}`,
    summary: null,
    at: Date.now(),
    read: false,
    ...over,
  });
  /** Each message in its own callback, as the Tauri channel delivers them. */
  const deliver = (...ms: MessageInfo[]) => ms.forEach((message) => act(() => fake.emit({ type: "message", message })));
  /** The next animation frame (and what ran in it) has passed. */
  const frame = () => act(() => new Promise<void>((r) => requestAnimationFrame(() => r())));
  const emit = async (...ms: MessageInfo[]) => {
    deliver(...ms);
    await frame();
  };
  const pair = [sess("p", { position: { x: 0, y: 0 } }), sess("c", { parent: "p", position: { x: 0, y: 200 } })];
  const siblings = [
    sess("p", { position: { x: 0, y: 0 } }),
    sess("a", { parent: "p", position: { x: 0, y: 200 } }),
    sess("b", { parent: "p", position: { x: 300, y: 200 } }),
  ];
  const badge = (re: RegExp | string) => screen.findByRole("button", { name: re });

  it("connector_labels_show_count_and_time", async () => {
    await renderApp(pair);
    // Two messages from the last seconds: today, at the clock time built from their local parts.
    const t = new Date(Date.now() - 5000);
    const clock = `${String(t.getHours()).padStart(2, "0")}:${String(t.getMinutes()).padStart(2, "0")}`;
    const day = new Date();
    // Just after midnight "5 s ago" was yesterday: the label is then a date.
    const expected = t.getDate() === day.getDate() ? clock : /^\d{1,2} \w{3}$/;
    await emit(msg(1, "p", "c", { at: t.getTime() }), msg(2, "c", "p", { at: t.getTime() }));
    const b = await badge("Messages between p and c");
    if (typeof expected === "string") expect(b.textContent).toBe(`✉ 2 · ${expected}`);
    else expect(b.textContent).toMatch(/^✉ 2 · \d{1,2} \w{3}$/);
    fireEvent.click(b);
    expect(within(screen.getByRole("complementary", { name: "Messages" })).getByText("p ⇄ c")).toBeTruthy();
  });

  it("a_time_label_turns_into_a_date_at_midnight", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"], shouldAdvanceTime: true });
    try {
      vi.setSystemTime(new Date(2026, 11, 22, 23, 59, 0));
      await renderApp(pair);
      await emit(msg(1, "p", "c", { at: new Date(2026, 11, 22, 23, 50).getTime() }));
      expect((await badge("Messages between p and c")).textContent).toBe("✉ 1 · 23:50");
      // No new message: the clock itself moves past midnight.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(62_000);
      });
      await waitFor(() => expect(screen.getByRole("button", { name: "Messages between p and c" }).textContent).toBe("✉ 1 · 22 Dec"));
    } finally {
      vi.useRealTimers();
    }
  });

  it("edge_badge_opens_pair_history", async () => {
    await renderApp([...pair, sess("x", { position: { x: 600, y: 0 } })]);
    await emit(msg(1, "p", "c", { text: "first" }), msg(2, "c", "p", { text: "second", read: true }), msg(3, "p", "x"));
    const b = await badge("Messages between p and c");
    expect(b.textContent).toMatch(/^✉ 2 · /);
    fireEvent.click(b);
    const panel = screen.getByRole("complementary", { name: "Messages" });
    expect(within(panel).getByText("p ⇄ c")).toBeTruthy();
    const items = panel.querySelectorAll(".msg-item");
    expect(items).toHaveLength(2);
    expect(items[0].textContent).toContain("p → c");
    expect(items[0].textContent).toContain("first");
    expect(items[1].textContent).toContain("c → p");
    expect(items[1].textContent).toContain("· read");
    fireEvent.click(within(panel).getByRole("button", { name: "close" }));
    expect(screen.queryByRole("complementary", { name: "Messages" })).toBeNull();
  });

  it("a_red_line_opens_the_files_two_sessions_conflict_in", async () => {
    const files = ["src/x.rs", "y"];
    const clash = (other: string) => ({ clashes: [{ with: other, files, count: 7 }] });
    const [p, b, c] = [pair[0]!, sess("b", { position: { x: 300, y: 200 }, ...clash("p") }), sess("c", { position: { x: 600, y: 0 } })];
    await renderApp([{ ...p, ...clash("b") }, b, c]);
    await emit(msg(1, "p", "b"));
    expect(document.querySelectorAll('.react-flow__edge[data-id^="clash:"]')).toHaveLength(1);
    // The line itself, also where a message line runs beside it.
    fireEvent.click(document.querySelector('.react-flow__edge[data-id^="clash:"]')!);
    const panel = () => screen.getByRole("complementary", { name: "Conflict" });
    expect(panel().querySelectorAll("li")).toHaveLength(2);
    fireEvent.click(await badge(/^Messages between/));
    expect(screen.queryByRole("complementary", { name: "Conflict" })).toBeNull();
    fireEvent.click(await badge("⚡ 7 files"));
    expect(screen.queryByRole("complementary", { name: "Messages" })).toBeNull();
    expect(within(panel()).getByText("and 5 more")).toBeTruthy();
    await act(async () => {
      for (const session of [p, b]) fake.emit({ type: "session_updated", session: { ...session, clashes: [] } });
    });
    expect(document.querySelector('.react-flow__edge[data-id^="clash:"]')).toBeNull();
    expect(within(panel()).getByText("They don't conflict any more.")).toBeTruthy();
  });

  it("card_shows_latest_report", async () => {
    await renderApp(pair);
    await emit(msg(1, "c", "p", { summary: "4/9 tests pass" }));
    await waitFor(() => expect(cardOf("c").querySelector(".node-report")?.textContent).toBe("→ p: 4/9 tests pass"));
    await emit(msg(2, "c", "p", { text: "\n  first line\nsecond" }));
    await waitFor(() => expect(cardOf("c").querySelector(".node-report")?.textContent).toBe("→ p: first line"));
    expect(cardOf("p").querySelector(".node-report")).toBeNull();
  });

  it("ghost_line_for_siblings_fades", async () => {
    await renderApp(siblings);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date", "requestAnimationFrame", "cancelAnimationFrame"] });
    deliver(msg(1, "a", "b"));
    act(() => void vi.advanceTimersToNextFrame());
    expect(document.querySelector('.react-flow__edge[data-id="ghost:a|b"]')).not.toBeNull();
    expect(screen.getByRole("button", { name: "Messages between a and b" })).toBeTruthy();
    act(() => void vi.advanceTimersByTime(59_000));
    expect(document.querySelector('.react-flow__edge[data-id="ghost:a|b"]')).not.toBeNull();
    act(() => void vi.advanceTimersByTime(2_000));
    expect(document.querySelector('.react-flow__edge[data-id="ghost:a|b"]')).toBeNull();
    const mine = within(nodeEl("a")!).getByRole("button", { name: /✉ 1/ });
    fireEvent.click(mine);
    const panel = screen.getByRole("complementary", { name: "Messages" });
    expect(within(panel).getByText("a · messages")).toBeTruthy();
    expect(panel.querySelectorAll(".msg-item")).toHaveLength(1);
  });

  it("a_connector_is_a_tendril", async () => {
    await renderApp(pair);
    await waitFor(() => expect(document.querySelector('.react-flow__edge[data-id="p->c"]')).not.toBeNull());
    const edge = document.querySelector('.react-flow__edge[data-id="p->c"]')!;
    expect(edge.querySelectorAll("path.tendril")).toHaveLength(1);
    expect(edge.querySelector("path.tendril")!.getAttribute("d")).toMatch(/Z$/);
    expect(edge.querySelectorAll("circle.sucker").length).toBeGreaterThanOrEqual(2);
    // The centre line is there for the clicks and the pulse, not to be seen.
    expect(edge.querySelector<SVGPathElement>(".react-flow__edge-path")!.style.stroke).toBe("none");
  });

  describe("summon and banish", () => {
    const edge = (id: string) => document.querySelector(`.react-flow__edge[data-id="${id}"]`);
    const summoned = () => [...document.querySelectorAll(".session-node.summoned")].map((n) => n.closest(".react-flow__node")!.getAttribute("data-id"));
    const banished = () => [...document.querySelectorAll(".banished .node-name")].map((n) => n.textContent);
    const later = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));
    const fakeEmit = (...evs: Event[]) => act(() => evs.forEach((ev) => fake.emit(ev)));

    it("a_new_child_is_summoned_for_a_moment", async () => {
      reduceMotion(false);
      await renderApp(pair);
      expect(summoned()).toEqual([]);
      fakeEmit({ type: "session_added", session: sess("d", { parent: "p", position: { x: 300, y: 200 } }) });
      expect(summoned()).toEqual(["d"]);
      await waitFor(() => expect(edge("p->d")!.querySelector("mask .grow-out")).not.toBeNull());
      expect(edge("p->c")!.querySelector("mask")).toBeNull();
      await later(600);
      expect(summoned()).toEqual([]);
      expect(edge("p->d")!.querySelector("mask")).toBeNull();
    });

    it("news_of_a_known_session_summons_nothing", async () => {
      reduceMotion(false);
      await renderApp(pair);
      fakeEmit({ type: "session_added", session: pair[1] }, { type: "state_changed", id: "c", state: "working" });
      expect(summoned()).toEqual([]);
    });

    it("an_ended_child_is_banished_for_a_moment", async () => {
      reduceMotion(false);
      await renderApp(pair);
      fakeEmit({ type: "session_removed", id: "c" });
      expect(nodeEl("c")).toBeNull();
      expect(banished()).toEqual(["c"]);
      const layer = document.querySelector(".banished")!;
      expect(layer.getAttribute("aria-hidden")).toBe("true");
      expect(layer.querySelector(".eye.idle")).not.toBeNull();
      expect(layer.querySelector("mask .grow-back")).not.toBeNull();
      expect(layer.querySelector("button")).toBeNull();
      expect(layer.querySelector<HTMLElement>(".session-node")!.style.transform).toBe("translate(0px, 200px)");
      await later(500);
      expect(banished()).toEqual([]);
    });

    it("a_family_that_ends_together_is_banished_together", async () => {
      reduceMotion(false);
      await renderApp(pair);
      fakeEmit({ type: "session_removed", id: "p" }, { type: "session_removed", id: "c" });
      expect(banished().sort()).toEqual(["c", "p"]);
      expect(document.querySelectorAll(".banished mask .grow-back")).toHaveLength(1);
    });

    it("a_banished_card_goes_along_with_its_parent", async () => {
      reduceMotion(false);
      await renderApp(pair);
      fakeEmit({ type: "session_removed", id: "c" });
      fakeEmit({ type: "session_updated", session: sess("p", { position: { x: 60, y: 10 } }) });
      const at = () => document.querySelector<HTMLElement>(".banished .session-node")!.style.transform;
      await waitFor(() => expect(at()).toBe("translate(60px, 210px)"));
    });

    it("one_that_comes_back_is_no_longer_banished", async () => {
      reduceMotion(false);
      await renderApp(pair);
      fakeEmit({ type: "session_removed", id: "c" });
      fakeEmit({ type: "session_added", session: pair[1] });
      expect(banished()).toEqual([]);
      expect(nodeEl("c")).not.toBeNull();
    });

    it("with_reduce_motion_both_are_at_once", async () => {
      await renderApp(pair);
      fakeEmit({ type: "session_added", session: sess("d", { parent: "p", position: { x: 300, y: 200 } }) });
      expect(summoned()).toEqual([]);
      fakeEmit({ type: "session_removed", id: "d" });
      expect(banished()).toEqual([]);
    });
  });

  it("two_working_sessions_glance_at_each_other", async () => {
    reduceMotion(false);
    await renderApp(pair.map((s) => ({ ...s, state: "working" as const })));
    const pupil = (id: string) => nodeEl(id)!.querySelector<SVGElement>(".pupil")!.style.transform;
    expect(pupil("p")).toBe("");
    await emit(msg(1, "p", "c", { at: Date.now() - 3000 }));
    await waitFor(() => expect(pupil("p")).toBe("translate(0px, 1.8px)"));
    expect(pupil("c")).toBe("translate(0px, -1.8px)");
    // Not in the sidebar.
    expect(document.querySelectorAll("nav [style*=translate]")).toHaveLength(0);
    await waitFor(() => expect(pupil("p")).toBe(""), { timeout: 2000 });
    expect(pupil("c")).toBe("");
  });

  it("an_eye_that_opens_during_a_glance_looks_at_once", async () => {
    reduceMotion(false);
    await renderApp(pair);
    await emit(msg(1, "p", "c"));
    expect(nodeEl("c")!.querySelector(".pupil")).toBeNull();
    act(() => fake.emit({ type: "state_changed", id: "c", state: "working" }));
    await waitFor(() => expect(nodeEl("c")!.querySelector<SVGElement>(".pupil")?.style.transform).toBe("translate(0px, -1.8px)"));
  });

  it("with_reduce_motion_no_eye_turns", async () => {
    await renderApp(pair.map((s) => ({ ...s, state: "working" as const })));
    await emit(msg(1, "p", "c"));
    await badge("Messages between p and c");
    expect(nodeEl("p")!.querySelector<SVGElement>(".pupil")!.style.transform).toBe("");
  });

  it("a_tendril_shows_the_state_of_its_child", async () => {
    await renderApp(pair);
    await waitFor(() => expect(document.querySelector('.react-flow__edge[data-id="p->c"]')).not.toBeNull());
    const edge = document.querySelector('.react-flow__edge[data-id="p->c"]')!;
    const end = () => edge.querySelector(".tendril-end")!.getAttribute("class");
    const gradient = edge.querySelector("linearGradient")!;
    expect(edge.querySelector<SVGPathElement>("path.tendril")!.getAttribute("fill")).toBe(`url(#${gradient.id})`);
    for (const state of ["working", "needs_you", "idle", "unknown"] as const) {
      act(() => fake.emit({ type: "state_changed", id: "c", state }));
      await waitFor(() => expect(end()).toBe(`tendril-end ${state}`));
    }
    act(() => fake.emit({ type: "state_changed", id: "p", state: "needs_you" }));
    await waitFor(() => expect(nodeEl("p")!.querySelector(".eye.needs_you")).not.toBeNull());
    expect(end()).toBe("tendril-end unknown");
  });

  it("a_faint_line_stays_a_dashed_line", async () => {
    await renderApp(siblings);
    await emit(msg(1, "a", "b"));
    await badge("Messages between a and b");
    const edge = document.querySelector('.react-flow__edge[data-id="ghost:a|b"]')!;
    expect(edge.querySelector(".tendril")).toBeNull();
    expect(edge.querySelector<SVGPathElement>(".react-flow__edge-path")!.style.strokeDasharray).toBe("6 4");
  });

  it("pulse_only_for_new_messages", async () => {
    await renderApp(pair);
    await emit(msg(1, "p", "c", { at: Date.now() - 5000 }));
    await badge(/Messages between/);
    expect(document.querySelector(".msg-pulse")).toBeNull();
    await emit(msg(2, "p", "c", { at: Date.now() }));
    await waitFor(() => expect(document.querySelector(".msg-pulse")).not.toBeNull());
  });

  it("the_clock_ticks_once_per_change_and_once_per_expiry", async () => {
    await renderApp(pair);
    const before = rf.renders;
    await emit(msg(1, "p", "c"));
    await flush();
    const afterMessage = rf.renders;
    expect(afterMessage - before).toBeLessThanOrEqual(4);
    expect(document.querySelector(".msg-pulse")).not.toBeNull();
    // Idle: no re-render until the pulse ends.
    await act(() => new Promise((r) => setTimeout(r, 300)));
    expect(rf.renders).toBe(afterMessage);
    await waitFor(() => expect(document.querySelector(".msg-pulse")).toBeNull(), { timeout: 2000 });
    expect(rf.renders - afterMessage).toBeLessThanOrEqual(3);
  });

  it("clicking_the_edge_line_opens_the_pair_history", async () => {
    await renderApp(pair);
    await emit(msg(1, "p", "c"));
    await badge(/Messages between/);
    const hit = document.querySelector<SVGPathElement>(".react-flow__edge-interaction")!;
    expect(hit.getAttribute("stroke-width")).toBe("16");
    fireEvent.click(hit);
    expect(within(screen.getByRole("complementary", { name: "Messages" })).getByText("p ⇄ c")).toBeTruthy();
  });

  it("the_badge_uses_session_names", async () => {
    await renderApp([sess("p", { name: "main" }), sess("c", { name: "kid", parent: "p", position: { x: 0, y: 200 } })]);
    await emit(msg(1, "p", "c", { from_name: "main", to_name: "kid" }));
    expect(await badge("Messages between main and kid")).toBeTruthy();
  });

  it("no_ghost_across_workspaces", async () => {
    const other: WorkspaceInfo = { id: "w2", name: "Two", folder: "/w2", tidy: false };
    await renderApp([sess("a"), sess("b", { workspace: "w2" })], [HOME, other]);
    await emit(msg(1, "a", "b"));
    await flush();
    expect(document.querySelector(".react-flow__edge")).toBeNull();
    expect(screen.queryByRole("button", { name: /Messages between/ })).toBeNull();
  });

  it("a_pulse_starts_its_animation_once", async () => {
    // jsdom runs no SMIL: the start call is what there is to see.
    const begin = vi.fn();
    Object.defineProperty(SVGElement.prototype, "beginElement", { value: begin, configurable: true, writable: true });
    try {
      await renderApp(pair);
      await emit(msg(1, "p", "c", { at: Date.now() - 5000 }));
      await badge(/Messages between/);
      expect(begin).not.toHaveBeenCalled();
      // A new message on the edge already drawn: its own timeline began at
      // mount, so the pulse is started now, by hand.
      await emit(msg(2, "p", "c", { at: Date.now() }));
      await waitFor(() => expect(document.querySelector(".msg-pulse")).not.toBeNull());
      const anim = document.querySelector(".msg-pulse")!.firstElementChild!;
      expect(anim.getAttribute("begin")).toBe("indefinite");
      expect(begin).toHaveBeenCalledTimes(1);
      expect(begin.mock.contexts[0]).toBe(anim);
      // A re-render of the edge does not start it again; a newer message does.
      act(() => fake.emit({ type: "state_changed", id: "p", state: "working" }));
      await flush();
      expect(begin).toHaveBeenCalledTimes(1);
      await emit(msg(3, "c", "p", { at: Date.now() + 1 }));
      await waitFor(() => expect(begin).toHaveBeenCalledTimes(2));
      expect(document.querySelector(".msg-pulse")!.firstElementChild!.getAttribute("keyPoints")).toBe("1;0");
    } finally {
      delete (SVGElement.prototype as { beginElement?: unknown }).beginElement;
    }
  });

  it("a_replay_of_500_messages_is_one_update", async () => {
    await renderApp(pair);
    await flush();
    const before = rf.renders;
    const old = Date.now() - 120_000;
    deliver(...Array.from({ length: 500 }, (_, i) => msg(i + 1, i % 2 ? "c" : "p", i % 2 ? "p" : "c", { at: old })));
    expect(rf.renders).toBe(before);
    await frame();
    expect((await badge(/Messages between/)).textContent).toMatch(/^✉ 500 · (\d\d:\d\d|\d{1,2} \w{3})$/);
    // One change of the messages (and the clock set for it), not 500.
    expect(rf.renders - before).toBeLessThanOrEqual(2);
    // A later message still comes in.
    await emit(msg(501, "p", "c", { at: old }));
    expect((await badge(/Messages between/)).textContent).toMatch(/^✉ 501 · (\d\d:\d\d|\d{1,2} \w{3})$/);
  });

  it("an_edge_without_messages_titles_its_history_with_session_names", async () => {
    await renderApp([sess("ab12cd34", { name: "p" }), sess("ef56ab78", { name: "c", parent: "ab12cd34", position: { x: 0, y: 200 } })]);
    await waitFor(() => expect(document.querySelector(".react-flow__edge-interaction")).not.toBeNull());
    fireEvent.click(document.querySelector(".react-flow__edge-interaction")!);
    const panel = screen.getByRole("complementary", { name: "Messages" });
    expect(within(panel).getByText("p ⇄ c")).toBeTruthy();
    expect(within(panel).getByText("No messages yet.")).toBeTruthy();
  });

  it("msgs_button_does_not_open_the_card", async () => {
    await renderApp(pair);
    await emit(msg(1, "p", "c"));
    const b = await within(nodeEl("p")!).findByRole("button", { name: /✉ 1/ });
    expect(b.className).toContain("nodrag");
    fireEvent.mouseDown(b);
    fireEvent.click(b, { metaKey: true });
    fireEvent.doubleClick(b);
    expect(attach).not.toHaveBeenCalled();
    expect(nodeEl("p")!.querySelector(".session-card")).not.toBeNull();
    expect(nodeEl("p")!.querySelector(".selected")).toBeNull();
    expect(screen.getByRole("complementary", { name: "Messages" })).toBeTruthy();
  });
});

describe("briefs", () => {
  const ref = (n: number, over = {}) => ({ key: `#${n}`, title: `The whole title of ${n}`, url: "https://t.example/1", open: true, ...over });
  const tell = (brief: BriefInfo) => act(() => fake.emit({ type: "brief", brief }));
  const emit = (ev: Event) => act(() => fake.emit(ev));
  const panel = () => screen.queryByRole("complementary", { name: "Brief" });
  const info = (id: string) => within(nodeEl(id)!).queryByRole("button", { name: "Brief" });
  const who = () => panel()!.querySelector("header")!.textContent;
  const message = async (id: number, from: string, to: string) => {
    act(() => fake.emit({ type: "message", message: { id, from, from_name: from, to, to_name: to, text: "hi", summary: null, at: Date.now(), read: true } }));
    await act(() => new Promise<void>((r) => requestAnimationFrame(() => r())));
  };
  /** main over landing and orders, and fixes on its own. */
  const team = () => [
    sess("main", { agent: "claude" }),
    sess("landing", { agent: "claude", parent: "main", position: { x: 0, y: 200 } }),
    sess("orders", { agent: "claude", parent: "main", position: { x: 300, y: 200 } }),
    sess("fixes", { position: { x: 600, y: 0 } }),
  ];
  const live = (...ids: string[]) => localStorage.setItem("cthux.live.default", JSON.stringify(ids));

  it("info_button_only_with_a_brief", async () => {
    live("orders");
    await renderApp(team());
    for (const id of ["main", "landing", "orders", "fixes"]) expect(info(id), id).toBeNull();
    tell({ session: "landing", name: "Landing page" });
    expect(info("landing")).not.toBeNull();
    // A parent has one with its children's, a sibling hasn't.
    expect(info("main")).not.toBeNull();
    expect(info("fixes")).toBeNull();
    expect(info("orders")).toBeNull();
    tell({ session: "orders", name: "Orders page" });
    // Before open/close, on cards and live headers.
    const names = (id: string) => within(nodeEl(id)!).getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(names("landing")).toEqual(["Brief", "Open terminal", "Orchestrator", "✓"]);
    expect(names("orders")).toEqual(["Rename orders", "Brief", "Close terminal", "Orchestrator", "✓"]);
    tell({ session: "landing" });
    expect(info("landing")).toBeNull();
  });

  it("a_card_shows_its_issue_and_the_question", async () => {
    await renderApp([sess("a", { activity: "wants to use Write", state: "needs_you" })]);
    const lines = () => [...cardOf("a").children].filter((c) => !c.classList.contains("react-flow__handle")).map((c) => c.textContent);
    const activity = () => cardOf("a").querySelector(".node-activity")!;
    expect(lines()).toEqual(["aopen✓", "Shell · needs you", "wants to use Write"]);
    expect(activity().classList.contains("needs-you")).toBe(true);

    tell({ session: "a", issue: ref(799), name: "Landing page", questions: [{ text: "\nAsk them at login?\nOr not?", choices: ["Yes"] }] });
    await message(1, "a", "main");
    // ✉ is on the second line, the issue on the third.
    expect(lines()).toEqual(["aⓘopen✓", "Shell · needs you✉ 1", "#799 Landing page", "Ask them at login?", "→ main: hi"]);
    const issue = () => cardOf("a").querySelector<HTMLElement>(".node-issue")!;
    expect(issue().title).toBe("The whole title of 799");
    expect(issue().querySelector(".needs-you")).toBeNull();

    // Only the issue it may have moved on to is amber.
    tell({ session: "a", issue: ref(799), suggestion: { issue: ref(803), switch: true } });
    expect(issue().textContent).toBe("#799 The whole title of 799 → #803?");
    expect(issue().querySelector(".needs-you")!.textContent).toBe(" → #803?");

    // Without an issue, the name; without either, no line.
    tell({ session: "a", name: "Fix the tests" });
    expect(issue().textContent).toBe("Fix the tests");
    tell({ session: "a", writing: true });
    expect(issue()).toBeNull();
    emit({ type: "session_updated", session: sess("a", { activity: "Bash npm test", state: "working" }) });
    expect(activity().textContent).toBe("Bash npm test");
    expect(activity().classList.contains("needs-you")).toBe(false);
  });

  it("info_opens_the_panel_and_closes_messages", async () => {
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    await message(1, "landing", "main");
    const messages = () => screen.queryByRole("complementary", { name: "Messages" });
    const mail = () => within(nodeEl("landing")!).getByRole("button", { name: /✉ 1/ });
    fireEvent.click(mail());
    expect(messages()).not.toBeNull();

    expect(info("landing")!.getAttribute("aria-pressed")).toBe("false");
    press(info("landing")!);
    expect(who()).toContain("landing · idle");
    expect(messages()).toBeNull();
    expect(info("landing")!.getAttribute("aria-pressed")).toBe("true");
    // It selects its session, and opens no terminal.
    expect(cardOf("landing").classList.contains("selected")).toBe(true);
    fireEvent.doubleClick(info("landing")!);
    expect(attach).not.toHaveBeenCalled();

    // The other way round, from a card and from a connector.
    fireEvent.click(mail());
    expect(messages()).not.toBeNull();
    expect(panel()).toBeNull();
    press(info("landing")!);
    fireEvent.click(await screen.findByRole("button", { name: "Messages between main and landing" }));
    expect(messages()).not.toBeNull();
    expect(panel()).toBeNull();

    // Pressed again, or with close, the panel goes; the messages don't come back.
    press(info("landing")!);
    press(info("landing")!);
    expect(panel()).toBeNull();
    press(info("landing")!);
    fireEvent.click(within(panel()!).getByRole("button", { name: "close" }));
    expect(panel()).toBeNull();
    expect(messages()).toBeNull();
  });

  it("the_open_brief_follows_the_selection", async () => {
    live("orders");
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    // Selecting opens nothing by itself.
    press(cardOf("landing"));
    expect(panel()).toBeNull();
    press(info("landing")!);
    press(cardOf("fixes"));
    expect(who()).toContain("fixes");
    expect(within(panel()!).getByText("No task yet.")).toBeTruthy();
    // The empty canvas leaves it.
    fireEvent.click(document.querySelector(".react-flow__pane")!);
    expect(document.querySelector(".react-flow .session-node.selected")).toBeNull();
    expect(who()).toContain("fixes");
    fireEvent.mouseDown(nodeEl("orders")!.querySelector(".live-body")!);
    expect(who()).toContain("orders");
    // Straight to another one's ⓘ: open, not closed.
    press(info("landing")!);
    expect(who()).toContain("landing");
  });

  it("the_brief_closes_with_its_workspace", async () => {
    await renderApp(team(), [HOME, { id: "w2", name: "Two", folder: "/w2", tidy: false }]);
    tell({ session: "landing", name: "Landing page" });
    press(info("landing")!);
    cmd("2", "Digit2");
    await waitFor(() => expect(nodeEl("landing")).toBeNull());
    expect(panel()).toBeNull();
    cmd("1", "Digit1");
    await waitFor(() => expect(nodeEl("landing")).not.toBeNull());
    expect(panel()).toBeNull();
  });

  it("a_parent_lists_its_children", async () => {
    await renderApp(team());
    tell({ session: "landing", issue: ref(799), name: "Landing page" });
    press(info("main")!);
    const rows = () => within(within(panel()!).getByRole("heading", { name: "Sessions" }).parentElement!).getAllByRole("button");
    expect(rows().map((r) => r.textContent)).toEqual(["#799 Landing pagelanding", "orders"]);
    // Their news shows at once.
    emit({ type: "session_updated", session: { ...team()[2], activity: "Bash npm test", state: "working" } });
    expect(rows()[1].textContent).toContain("Bash npm test");
    // It shows that one's brief; what is selected (and may have the keyboard) stays.
    fireEvent.click(rows()[0]);
    expect(who()).toContain("landing");
    expect(info("landing")!.getAttribute("aria-pressed")).toBe("true");
    expect(cardOf("main").classList.contains("selected")).toBe(true);
  });

  it("the_brief_closes_with_its_session", async () => {
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    press(info("landing")!);
    emit({ type: "session_removed", id: "orders" });
    expect(panel()).not.toBeNull();
    emit({ type: "session_removed", id: "landing" });
    expect(panel()).toBeNull();
  });

  it("info_in_full_size", async () => {
    const clients = trackClients();
    await renderApp(team());
    tell({ session: "landing", issue: ref(799), name: "Landing page" });
    press(cardOf("fixes"));
    cmd("Enter");
    const map = await screen.findByRole("group", { name: "Mini-map" });
    const header = () => document.querySelector<HTMLElement>(".full-header")!;
    const button = () => within(header()).queryByRole("button", { name: "Brief" });
    const pick = (name: string) => fireEvent.click(within(map).getByRole("button", { name }));
    expect(button()).toBeNull();
    pick("landing");
    // Before the switch and the hint; it opens beside the mini-map, over the terminal.
    expect(button()!.nextElementSibling!.nextElementSibling!.classList.contains("full-hint")).toBe(true);
    expect(map.classList.contains("beside-panel")).toBe(false);
    await waitFor(() => expect(clients()).toEqual(["landing"]));
    fireEvent.click(button()!);
    expect(who()).toContain("landing");
    expect(button()!.getAttribute("aria-pressed")).toBe("true");
    expect(map.classList.contains("beside-panel")).toBe(true);
    // The mini-map switches both.
    pick("main");
    expect(who()).toContain("main");
    // A child's brief shows beside the terminal you are in; its terminal opens on request.
    fireEvent.click(within(panel()!).getByRole("button", { name: /#799 Landing page/ }));
    expect(who()).toContain("landing");
    expect(header().textContent).toContain("Home › main");
    expect(button()!.getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(within(panel()!).getByRole("button", { name: "open terminal" }));
    expect(header().textContent).toContain("Home › main › landing");
    await waitFor(() => expect(clients()).toEqual(["landing"]));
    // Its terminal is what the panel lies on: out of the way.
    fireEvent.click(within(panel()!).getByRole("button", { name: "open terminal" }));
    expect(panel()).toBeNull();
    // An open brief stays open on the way back to the canvas.
    fireEvent.click(button()!);
    cmd("Enter");
    await waitFor(() => expect(nodeEl("landing")).not.toBeNull());
    expect(who()).toContain("landing");
  });

  it("a_brief_renders_only_its_card_and_its_parent", async () => {
    live("orders");
    await renderApp(team());
    await flush();
    const rendered = (f: () => void) => {
      labelled.ids.length = 0;
      f();
      return [...new Set(labelled.ids)].sort();
    };
    expect(rendered(() => tell({ session: "landing", issue: ref(799), name: "Landing page" }))).toEqual(["landing", "main"]);
    // main's card shows nothing of it.
    expect(rendered(() => tell({ session: "landing", issue: ref(799), name: "The landing page" }))).toEqual(["landing"]);
    // A live header shows only that there is one: its terminal's node stays as it is.
    expect(rendered(() => tell({ session: "orders", issue: ref(803), name: "Orders page" }))).toEqual(["orders"]);
    expect(rendered(() => tell({ session: "orders", issue: ref(803), name: "The orders page" }))).toEqual([]);
    // Opening it: the buttons that change, and the selection.
    expect(rendered(() => press(info("landing")!))).not.toContain("orders");
    expect(rendered(() => tell({ session: "landing", issue: ref(799), name: "Landing" }))).toEqual(["landing"]);
    expect(rendered(() => press(info("main")!))).not.toContain("orders");
    expect(rendered(() => tell({ session: "landing", issue: ref(799), name: "Landing page" }))).toEqual(["landing"]);
  });

  /** Presses in live terminal `id`, and puts the focus into it as an engine would. */
  const typeIn = (id: string) => {
    fireEvent.mouseDown(nodeEl(id)!.querySelector(".live-body")!);
    const keys = document.createElement("textarea");
    nodeEl(id)!.querySelector(".term-host")!.append(keys);
    keys.focus();
    termFocus.mockClear();
    return keys;
  };
  const selected = () => [...document.querySelectorAll(".react-flow__node")].filter((n) => n.querySelector(".selected")).map((n) => n.getAttribute("data-id"));

  it("the_panel_leaves_the_keyboard_in_the_terminal", async () => {
    live("landing");
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    const keys = typeIn("landing");
    // False: the default, which would move the focus, is prevented.
    expect(fireEvent.mouseDown(info("landing")!)).toBe(false);
    fireEvent.click(info("landing")!);
    expect(panel()).not.toBeNull();
    expect(document.activeElement).toBe(keys);
    fireEvent.click(within(panel()!).getByRole("button", { name: "close" }));
    // It never left, so nothing had to bring it back.
    expect(document.activeElement).toBe(keys);
    expect(termFocus).not.toHaveBeenCalled();

    cmd("Enter");
    const header = await waitFor(() => document.querySelector<HTMLElement>(".full-header")!);
    expect(fireEvent.mouseDown(within(header).getByRole("button", { name: "Brief" }))).toBe(false);
  });

  it.each([["a card", "orders", ["landing"]], ["a live header", "orders", ["landing", "orders"]]])(
    "looking_at_another_brief_never_takes_the_keyboard: %s",
    async (_name, other, open) => {
      live(...open);
      await renderApp(team());
      tell({ session: other, name: "Orders page" });
      const keys = typeIn("landing");
      press(info(other)!);
      expect(who()).toContain(other);
      expect(info(other)!.getAttribute("aria-pressed")).toBe("true");
      expect(selected()).toEqual(["landing"]);
      expect(document.activeElement).toBe(keys);
      // Nor does closing it the same way.
      press(info(other)!);
      expect(panel()).toBeNull();
      expect(selected()).toEqual(["landing"]);
      expect(document.activeElement).toBe(keys);
      // With no terminal in use, it selects its session.
      fireEvent.click(document.querySelector(".react-flow__pane")!);
      press(info(other)!);
      expect(selected()).toEqual([other]);
    },
  );

  it("a_press_in_the_terminal_in_use_leaves_the_open_brief", async () => {
    live("landing");
    await renderApp(team());
    tell({ session: "orders", name: "Orders page" });
    const keys = typeIn("landing");
    press(info("orders")!);
    expect(who()).toContain("orders");
    // The selection stays, and so does the brief.
    fireEvent.mouseDown(nodeEl("landing")!.querySelector(".live-body")!);
    press(nodeEl("landing")!.querySelector(".live-header")!);
    expect(who()).toContain("orders");
    expect(selected()).toEqual(["landing"]);
    expect(document.activeElement).toBe(keys);
    // Another selection: it follows.
    press(cardOf("fixes"));
    expect(who()).toContain("fixes");
    fireEvent.mouseDown(nodeEl("landing")!.querySelector(".live-body")!);
    expect(who()).toContain("landing");
  });

  it("open_terminal_gives_the_keyboard_back", async () => {
    live("landing");
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    const keys = typeIn("landing");
    fireEvent.click(info("landing")!);
    // Selecting the panel's text took the focus.
    keys.blur();
    fireEvent.click(within(panel()!).getByRole("button", { name: "open terminal" }));
    expect(termFocus).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["close", () => within(panel()!).getByRole("button", { name: "close" })],
    ["open terminal", () => within(panel()!).getByRole("button", { name: "open terminal" })],
    ["ⓘ", () => within(document.querySelector<HTMLElement>(".full-header")!).getByRole("button", { name: "Brief" })],
  ])("closing_in_full_size_gives_the_keyboard_back: %s", async (_name, button) => {
    await renderApp(team());
    tell({ session: "landing", name: "Landing page" });
    press(info("landing")!);
    cmd("Enter");
    await waitFor(() => expect(document.querySelector(".fullsize .term-host")).not.toBeNull());
    await flush();
    termFocus.mockClear();
    fireEvent.click(button());
    expect(panel()).toBeNull();
    expect(termFocus).toHaveBeenCalledTimes(1);
  });
});

describe("warnings", () => {
  it("warnings_banner_dismisses [restart.failed, restart.dismiss]", async () => {
    await renderApp([]);
    const warn = (warnings: string[]) => act(() => fake.emit({ type: "warnings", warnings }));
    const rows = () => document.querySelectorAll(".warnings .warning");
    warn(["one", "two"]);
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(screen.getByRole("status")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss: one" }));
    expect(rows()).toHaveLength(1);
    warn(["one", "two"]);
    expect(rows()).toHaveLength(1);
    warn(["two"]);
    warn(["one", "two"]);
    await waitFor(() => expect(rows()).toHaveLength(2));
  });
});
