// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import { listIssues, sendNotice } from "./bridge";
import type { CanvasView } from "./Canvas";
import type { Event, SessionInfo, WorkspaceInfo } from "./protocol";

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
  isCreateError: () => false,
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
  removeWorkspace: vi.fn(async () => {}),
  setPosition: vi.fn(async () => {}),
  setDone: vi.fn(async () => {}),
  setTitle: vi.fn(async () => {}),
  setUnsent: vi.fn(async () => {}),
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
  getBriefSettings: vi.fn(async () => ({ writer: "apple", apple_problem: null })),
  sendNotice: vi.fn(async () => null),
  setBriefWriter: vi.fn(async () => {}),
  acceptSuggestion: vi.fn(async () => {}),
  dismissSuggestion: vi.fn(async () => {}),
  refreshBrief: vi.fn(async () => {}),
  unlinkIssue: vi.fn(async () => {}),
  dismissQuestion: vi.fn(async () => {}),
}));

/** The hosts whose terminal took the focus, in turn. */
const focused = vi.hoisted(() => [] as (string | null)[]);
vi.mock("./engine", () => ({
  savedEngine: () => "xterm",
  saveEngine: () => {},
  prepareEngine: () => Promise.resolve(),
  termOptions: () => ({ fontSize: 13, fontFamily: "Menlo", theme: { background: "#000", foreground: "#fff", cursor: "#0f0", selectionBackground: "#333" }, scrollback: 100, cursorBlink: false }),
  createTerminal: () => {
    let host: HTMLElement;
    return {
      engine: "xterm",
      cols: 80,
      rows: 24,
      open(h: HTMLElement) {
        host = h;
        h.append(document.createElement("textarea"));
      },
      fit() {},
      write(_d: Uint8Array, parsed?: () => void) {
        parsed?.();
      },
      paste() {},
      focus() {
        focused.push(host.closest("[data-session-drop]")!.getAttribute("data-session-drop"));
        host.querySelector("textarea")!.focus();
      },
      hasSelection: () => false,
      getSelection: () => "",
      onData: () => ({ dispose() {} }),
      onResize: () => ({ dispose() {} }),
      setKeyHandler() {},
      setLinkHandler() {},
      dispose() {},
    };
  },
}));


/** The view each canvas was opened at. */
const views = vi.hoisted(() => [] as (CanvasView | undefined)[]);
vi.mock("./Canvas", async (original) => {
  const { useState } = await import("react");
  const real = await original<typeof import("./Canvas")>();
  return {
    ...real,
    Canvas: (p: Parameters<typeof real.Canvas>[0]) => {
      useState(() => views.push(p.back));
      return <real.Canvas {...p} />;
    },
  };
});

const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };
const BETA: WorkspaceInfo = { id: "b", name: "beta", folder: "/b", tidy: false };
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});

const settle = () => act(async () => {});
const emit = (ev: Event) => act(async () => fake.emit(ev));
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const click = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await settle();
};
const cmd = async (key: string) => {
  fireEvent.keyDown(document.activeElement ?? document.body, { key, metaKey: true });
  await settle();
};
const canvas = () => document.querySelector(".react-flow");
const full = () => document.querySelector(".fullsize");
const tile = (id: string) => document.querySelector<HTMLElement>(`.grid-tile[data-session-drop="${id}"]`);
const tiles = () => [...document.querySelectorAll(".grid-tile")].map((t) => t.getAttribute("data-session-drop"));
const selected = () => document.querySelector(".grid-tile.selected")?.getAttribute("data-session-drop") ?? null;
const press = async (el: Element) => {
  const e = createEvent.mouseDown(el);
  // React Flow's drag reads it, and jsdom leaves it out.
  Object.defineProperty(e, "view", { value: window });
  fireEvent(el, e);
  await settle();
};

async function open(...sessions: SessionInfo[]) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(document.querySelector(".session-node")).not.toBeNull());
  await settle();
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  focused.length = 0;
  views.length = 0;
  vi.stubGlobal("IntersectionObserver", class { observe() {} unobserve() {} disconnect() {} });
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("the_button_replaces_the_canvas_and_back_returns_to_it", async () => {
  localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
  await open(sess("a"), sess("b"), sess("far", { workspace: "b" }));
  await click("Grid");
  expect(canvas()).toBeNull();
  expect(tiles()).toEqual(["a", "b"]);
  await click("Back to canvas");
  expect(tiles()).toEqual([]);
  expect(canvas()).not.toBeNull();
  expect(JSON.parse(localStorage.getItem("cthux.live.default")!)).toEqual(["a"]);
});

it("the_canvas_comes_back_at_its_view", async () => {
  await open(sess("a"), sess("b"));
  expect(views).toEqual([undefined]);
  await click("Grid");
  await click("Back to canvas");
  expect(views[1]).toBeDefined();
  await click("Grid");
  await press(tile("a")!.querySelector(".live-header")!);
  await cmd("Enter");
  await cmd("Enter");
  await click("Back to canvas");
  expect(views[2]).toEqual(views[1]);
});

it("a_selected_card_does_not_get_the_keyboard", async () => {
  await open(sess("a"), sess("b"));
  await press(document.querySelector('.react-flow__node[data-id="a"] .session-node')!);
  await click("Grid");
  expect([selected(), focused]).toEqual([null, []]);
});

it("the_terminal_in_use_stays_in_use", async () => {
  localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
  await open(sess("a"), sess("b"));
  await press(document.querySelector('.react-flow__node[data-id="a"] .live-body')!);
  focused.length = 0;
  await click("Grid");
  expect([selected(), focused]).toEqual(["a", ["a"]]);
});

it("cmd_enter_goes_full_size_and_back_to_the_grid", async () => {
  await open(sess("a"), sess("b"));
  await click("Grid");
  await cmd("Enter");
  expect(full()).toBeNull();
  await press(tile("b")!.querySelector(".live-header")!);
  await cmd("Enter");
  expect(full()!.getAttribute("aria-label")).toBe("b, full size");
  expect(document.querySelector(".full-hint")!.textContent).toContain("back to grid");
  await cmd("Enter");
  expect(full()).toBeNull();
  expect(selected()).toBe("b");
});

it("cmd_t_leaves_the_grid_for_the_new_session_dialog", async () => {
  await open(sess("a"), sess("b"));
  await click("Grid");
  await cmd("t");
  expect(tiles()).toEqual([]);
  expect(document.querySelector(".react-flow")).not.toBeNull();
  expect(screen.queryByRole("form", { name: "New session" })).not.toBeNull();
});

it("cmd_t_in_full_size_goes_to_the_canvas_even_from_the_grid", async () => {
  await open(sess("a"), sess("b"));
  await click("Grid");
  await press(tile("b")!.querySelector(".live-header")!);
  await cmd("Enter");
  expect(full()).not.toBeNull();
  await cmd("t");
  expect(full()).toBeNull();
  expect(document.querySelector(".react-flow")).not.toBeNull();
  expect(screen.queryByRole("form", { name: "New session" })).not.toBeNull();
});

it("a_session_that_ends_full_size_leads_back_to_the_grid", async () => {
  await open(sess("a"), sess("b"));
  await click("Grid");
  fireEvent.doubleClick(tile("b")!.querySelector(".live-header")!);
  await settle();
  expect(full()).not.toBeNull();
  await emit({ type: "session_removed", id: "b" });
  expect(full()).toBeNull();
  expect(tiles()).toEqual(["a"]);
});

it("the_left_menu_goes_to_a_tile", async () => {
  await open(sess("a"), sess("b"));
  await click("Grid");
  await click("b idle");
  expect(selected()).toBe("b");
  expect(focused).toEqual(["b"]);
});

it("next_opens_the_panel_over_the_grid", async () => {
  await open(sess("a"), sess("b", { agent: "claude", state: "needs_you", waiting_since: 1, question: { line: "Which?", text: "Which?", context: null } }));
  await click("Grid");
  await cmd("j");
  expect(document.querySelector(".session-panel")!.getAttribute("aria-label")).toBe("Panel of b");
  expect(tiles()).toEqual(["a", "b"]);
  expect(selected()).not.toBe("b");
});

it("another_workspace_leaves_the_grid", async () => {
  await open(sess("a"), sess("far", { workspace: "b" }));
  await click("Grid");
  await cmd("2");
  expect(canvas()).not.toBeNull();
  await cmd("1");
  expect(canvas()).not.toBeNull();
  await click("Grid");
  await click("far idle");
  expect(tiles()).toEqual([]);
  expect(document.querySelector('.react-flow__node[data-id="far"] .session-live')).not.toBeNull();
});

it("a_brief_from_the_menu_takes_no_keyboard", async () => {
  const issue = { key: "#7", title: "Cart", url: "https://t.example/7" };
  vi.mocked(listIssues).mockImplementation(async (workspace: string) => ({ workspace, issues: [{ ...issue, parent: null, subs: null, updated_at: "2026-12-01T00:00:00Z" }] }));
  await open(sess("a"), sess("b"));
  await emit({ type: "brief", brief: { session: "a", issue: { ...issue, open: true } } });
  await click("Grid");
  fireEvent.click(await screen.findByRole("button", { name: "in a" }));
  await settle();
  expect(screen.getByRole("complementary", { name: "Brief" })).toBeTruthy();
  expect([selected(), focused]).toEqual([null, []]);
});

it("a_notice_is_not_typed_into_the_tile_in_use", async () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const lead = (notice: boolean) => sess("lead", { agent: "claude", orchestrator: true, notice });
  await open(lead(false), sess("b"));
  await click("Grid");
  await press(tile("lead")!.querySelector(".live-body")!);
  await emit({ type: "session_updated", session: lead(true) });
  expect(sendNotice).not.toHaveBeenCalled();
  await press(document.querySelector(".grid-tiles")!);
  expect(vi.mocked(sendNotice).mock.calls).toEqual([["lead", false]]);
});

it("cmd_0_does_nothing", async () => {
  await open(sess("a"));
  await click("Grid");
  await cmd("0");
  expect(tiles()).toEqual(["a"]);
});
