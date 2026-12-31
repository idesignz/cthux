// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { attach, createForIssue, dropSubBriefs, listIssues, listSubIssues, setTidy, startIssue } from "./bridge";
import type { Blocked, BriefInfo, Event, IssueInfo, SessionInfo, SessionState, SubIssueList, WorkspaceInfo } from "./protocol";
import { dropPending, forgetSession, hasUnsent, markInput } from "./unsent";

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
  listIssues: vi.fn(),
  startIssue: vi.fn(),
  createForIssue: vi.fn(),
  listSubIssues: vi.fn(),
  dropSubBriefs: vi.fn(async () => {}),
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
const TWO: WorkspaceInfo = { id: "w2", name: "Two", folder: "/w2", tidy: false };
const sess = (id: string, over: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default", parent: null,
  position: { x: 0, y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...over,
});
const LONG = "Checkout page: disable Next while the price is being recalculated";
const issue = (n: number, title: string): IssueInfo => ({ key: `#${n}`, title, url: `https://t.example/${n}`, parent: null, subs: null, updated_at: "2026-12-01T00:00:00Z" });
const ref = (n: number, title: string) => ({ key: `#${n}`, title, url: `https://t.example/${n}`, open: true });

const nodeEl = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`);
const node = (id: string) => nodeEl(id)!.querySelector<HTMLElement>(".session-node")!;
const live = (...ids: string[]) => localStorage.setItem("cthux.live.default", JSON.stringify(ids));
const emit = (ev: Event) => act(() => fake.emit(ev));
const tell = (brief: BriefInfo) => emit({ type: "brief", brief });
const cmd = (key: string, code = key) => fireEvent.keyDown(document.body, { key, code, metaKey: true });

async function renderApp(sessions: SessionInfo[] = [sess("landing"), sess("orders", { position: { x: 300, y: 0 } })], workspaces = [HOME]) {
  fake.sessions = sessions;
  fake.workspaces = workspaces;
  const r = render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".react-flow__node").length).toBeGreaterThan(0));
  await screen.findByText(LONG);
  return r;
}

// jsdom lays nothing out: a test says what is under the pointer.
let under: Element | null = null;
const capture = vi.fn();

const AT = { x: 300, y: 200 };
const mouse = (x: number, y: number) => ({ clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, isPrimary: true });
/** The dragged issue's title in the list; the image has it, too. */
const title = () => screen.getByText(LONG, { selector: ".issue-title" });
const row = () => title().closest("li")!;
// While it has the pointer, the row gets every event of it.
const press = (from = { x: 50, y: 400 }) => fireEvent.pointerDown(title(), mouse(from.x, from.y));
const moveTo = (el: Element | null, { x, y } = AT, buttons = 1) => {
  under = el;
  fireEvent.pointerMove(row(), { ...mouse(x, y), button: -1, buttons });
};
const release = ({ x, y } = AT) => fireEvent.pointerUp(row(), { ...mouse(x, y), buttons: 0 });
const drop = (el: Element) => {
  press();
  moveTo(el);
  release();
};
const image = () => document.querySelector<HTMLElement>(".drag-image");
const lit = () => [...document.querySelectorAll("[data-drop-over]")];
/** Nothing of a drag is left, and nothing was started. */
const nothingLeft = () => {
  expect(image()).toBeNull();
  expect(lit()).toEqual([]);
  expect(startIssue).not.toHaveBeenCalled();
  expect(createForIssue).not.toHaveBeenCalled();
};
/** The empty canvas. */
const pane = () => document.querySelector<HTMLElement>(".react-flow__pane")!;
/** The answers to the drops on the empty canvas so far, for the test to give. */
let made: { answer: (a: { session: SessionInfo } | { blocked: Blocked }) => Promise<void>; fail: (e: unknown) => Promise<void> }[] = [];

/** The answers to the drops so far, for the test to give. */
let asked: { answer: (a: Blocked | null) => Promise<void>; fail: (e: unknown) => Promise<void> }[] = [];
const panel = () => screen.queryByRole("complementary", { name: "Brief" });
const briefOf = () => panel()?.querySelector(".brief-name")?.textContent ?? null;
const dialog = () => screen.queryByRole("dialog");
const says = () => [...dialog()!.querySelectorAll("p")].map((p) => p.textContent);
const buttons = () => within(dialog()!).getAllByRole("button").map((b) => b.textContent);
const click = (name: string) => fireEvent.click(within(dialog()!).getByRole("button", { name }));

/** Added to the clock. */
let skew = 0;
/** The dialog has been open long enough to be read. */
const read = () => void (skew += 800);
/** A key as a browser sends it: to what has the focus then, with what a button does by itself. */
const key = {
  armed: null as Element | null,
  down(k: string, repeat = false) {
    const el = document.activeElement!;
    const isButton = fireEvent.keyDown(el, { key: k, code: k === " " ? "Space" : k, repeat }) && el instanceof HTMLButtonElement;
    if (isButton && k === "Enter") fireEvent.click(el);
    if (isButton && k === " ") key.armed = el;
  },
  up(k: string) {
    const el = document.activeElement!;
    const armed = k === " " && key.armed === el;
    if (k === " ") key.armed = null;
    if (fireEvent.keyUp(el, { key: k, code: k === " " ? "Space" : k }) && armed) fireEvent.click(el);
  },
  press(k: string) {
    key.down(k);
    key.up(k);
  },
};

/** Selects a card with a press, as WebKit delivers it: with a `view`, which React Flow's drag handler reads. */
const select = (id: string) => {
  const down = createEvent.mouseDown(node(id));
  Object.defineProperty(down, "view", { value: window });
  fireEvent(node(id), down);
};

/** Presses in live terminal `id`, and puts the focus into it as an engine would. */
const typeIn = (id: string) => {
  fireEvent.mouseDown(node(id).querySelector(".live-body")!);
  const keys = document.createElement("textarea");
  node(id).querySelector(".term-host")!.append(keys);
  keys.focus();
  termFocus.mockReset();
  return keys;
};
/** Puts the focus into live terminal `id`, gives it back there when the app does, and tells the keys it gets. */
const keysOf = (id: string) => {
  const keys = typeIn(id);
  termFocus.mockImplementation(() => keys.focus());
  const got: string[] = [];
  for (const type of ["keydown", "keyup"] as const) keys.addEventListener(type, (e) => got.push(`${type} ${e.key}`));
  return got;
};

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.stubGlobal("matchMedia", () => ({ matches: true }));
  skew = 0;
  const now = performance.now.bind(performance);
  vi.spyOn(performance, "now").mockImplementation(() => now() + skew);
  termFocus.mockReset();
  under = null;
  document.elementFromPoint = () => under;
  Element.prototype.setPointerCapture = capture;
  vi.mocked(listIssues).mockImplementation(async (workspace) => ({ workspace, issues: workspace === "default" ? [issue(858, LONG), issue(745, "Data protection")] : [] }));
  made = [];
  vi.mocked(createForIssue).mockImplementation(
    () =>
      new Promise((yes, no) => {
        made.push({ answer: (a) => act(async () => yes(a)), fail: (e) => act(async () => no(e)) });
      }),
  );
  asked = [];
  vi.mocked(startIssue).mockImplementation(
    () =>
      new Promise((yes, no) => {
        asked.push({ answer: (a) => act(async () => yes(a)), fail: (e) => act(async () => no(e)) });
      }),
  );
});
afterEach(() => {
  cleanup();
  for (const id of ["landing", "orders"]) forgetSession(id);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("dragging an issue", () => {
  it("drop_on_a_card_starts_the_issue", async () => {
    await renderApp();
    press();
    expect(capture.mock.calls).toEqual([[1]]);
    expect(capture.mock.contexts[0]).toBe(row());
    expect(image()).toBeNull();
    // Over a part of the card: the card is the target.
    moveTo(node("landing").querySelector(".node-name"));
    expect(image()!.textContent).toBe(`#858 ${LONG}`);
    expect(lit()).toEqual([node("landing")]);
    moveTo(node("orders"));
    expect(lit()).toEqual([node("orders")]);
    moveTo(document.querySelector(".sidebar"));
    expect(lit()).toEqual([]);
    moveTo(node("landing"));
    expect(startIssue).not.toHaveBeenCalled();
    release();
    expect(vi.mocked(startIssue).mock.calls).toEqual([["landing", "#858", false, undefined]]);
    // Reading the issue takes seconds: the image says so, where it was dropped.
    expect(image()!.textContent).toBe("Starting #858…");
    expect(image()!.style.transform).toBe(`translate(${AT.x + 12}px, ${AT.y + 12}px)`);
    expect(lit()).toEqual([]);
    expect(dropPending.has("landing")).toBe(true);
    expect(briefOf()).toBeNull();

    tell({ session: "landing", issue: ref(858, LONG), writing: true });
    await asked[0]!.answer(null);
    expect(image()).toBeNull();
    expect(dialog()).toBeNull();
    expect(dropPending.has("landing")).toBe(false);
    expect(briefOf()).toBe("landing");
    expect(within(panel()!).getByText("Reading the issue…")).toBeTruthy();
    expect(node("landing").classList.contains("selected")).toBe(true);
  });

  it("drop_on_a_live_terminal_and_in_full_size", async () => {
    live("landing");
    await renderApp();
    await waitFor(() => expect(attach).toHaveBeenCalled());
    const keys = typeIn("landing");
    press();
    moveTo(keys);
    expect(lit()).toEqual([node("landing")]);
    release();
    expect(vi.mocked(startIssue).mock.calls).toEqual([["landing", "#858", false, undefined]]);
    // The prompt is empty now, whatever was typed before.
    markInput("landing", "x");
    await asked[0]!.answer(null);
    expect(hasUnsent("landing")).toBe(false);
    // On another one than the terminal in use: that one keeps the keyboard.
    drop(node("orders"));
    await asked[1]!.answer(null);
    expect(briefOf()).toBe("orders");
    expect(document.activeElement).toBe(keys);
    expect(node("landing").classList.contains("selected")).toBe(true);

    cmd("Enter");
    const full = await waitFor(() => document.querySelector(".fullsize")!);
    press();
    moveTo(full.querySelector(".term-host"));
    expect(lit()).toEqual([full]);
    release();
    expect(vi.mocked(startIssue).mock.calls[2]).toEqual(["landing", "#858", false, undefined]);
    await asked[2]!.answer(null);
    expect(briefOf()).toBe("landing");
  });

  it("what_lies_over_a_terminal_is_no_target", async () => {
    await renderApp();
    tell({ session: "landing", name: "Landing page" });
    fireEvent.click(within(nodeEl("landing")!).getByRole("button", { name: "Brief" }));
    press();
    moveTo(panel()!.querySelector(".brief-body"));
    expect(lit()).toEqual([]);
    moveTo(document.querySelector(".corner-button"));
    expect(lit()).toEqual([]);
    release();
    nothingLeft();
    // In full-size they are inside the terminal's section.
    cmd("Enter");
    await waitFor(() => expect(document.querySelector(".fullsize")).not.toBeNull());
    press();
    for (const over of [panel()!.querySelector(".brief-body"), document.querySelector(".minimap svg")]) {
      moveTo(document.querySelector(".full-header"));
      expect(lit()).toHaveLength(1);
      moveTo(over);
      expect(over).not.toBeNull();
      expect(lit()).toEqual([]);
    }
    release();
    nothingLeft();
  });

  it("a_wobble_is_no_drag", async () => {
    await renderApp();
    press({ x: 50, y: 400 });
    moveTo(node("landing"), { x: 54, y: 400 });
    expect(image()).toBeNull();
    release({ x: 54, y: 400 });
    // Nor does the next move, without a button, begin one.
    moveTo(node("landing"), AT, 0);
    nothingLeft();
    // Only the main button drags.
    fireEvent.pointerDown(row(), { ...mouse(50, 400), button: 2, buttons: 2 });
    moveTo(node("landing"), AT, 2);
    fireEvent.pointerUp(row(), { ...mouse(AT.x, AT.y), button: 2, buttons: 0 });
    fireEvent.pointerDown(row(), { ...mouse(50, 400), ctrlKey: true });
    moveTo(node("landing"));
    release();
    nothingLeft();
  });

  it.each<[string, () => unknown]>([
    ["Esc", () => fireEvent.keyDown(document.body, { key: "Escape" })],
    ["the system", () => fireEvent.pointerCancel(row(), mouse(AT.x, AT.y))],
    ["another window", () => fireEvent.blur(window)],
    // Its issue was closed, or another workspace's list is shown: the browser tells the document.
    ["the row going away", () => fireEvent.lostPointerCapture(document, { pointerId: 1 })],
    ["Esc over the canvas", () => (moveTo(pane()), fireEvent.keyDown(document.body, { key: "Escape" }))],
    ["a release over the sidebar", () => (moveTo(document.querySelector(".sidebar")), release())],
    ["a release outside the window", () => (moveTo(null), release())],
  ])("esc_or_release_elsewhere_cancels_and_cleans_up: %s", async (_name, cancel) => {
    await renderApp();
    press();
    moveTo(node("landing"));
    expect(image()).not.toBeNull();
    expect(lit()).toHaveLength(1);
    cancel();
    nothingLeft();
    // The button is still down, or the pointer moves on: over for good.
    moveTo(node("landing"));
    release();
    nothingLeft();
    // The next one works.
    drop(node("landing"));
    expect(startIssue).toHaveBeenCalledTimes(1);
  });

  it("nothing_is_left_when_the_app_goes", async () => {
    const { unmount } = await renderApp();
    const card = node("landing");
    press();
    moveTo(card);
    unmount();
    expect(card.hasAttribute("data-drop-over")).toBe(false);
    fireEvent.pointerUp(window, mouse(AT.x, AT.y));
    expect(startIssue).not.toHaveBeenCalled();
  });

  it("without_the_button_there_is_no_drag", async () => {
    await renderApp();
    const clickOn = (el: Element) => {
      under = el;
      fireEvent.pointerDown(el, mouse(AT.x, AT.y));
      fireEvent.pointerUp(el, { ...mouse(AT.x, AT.y), buttons: 0 });
    };
    // The release got lost: the next move says so.
    press();
    moveTo(node("orders"));
    expect(image()).not.toBeNull();
    moveTo(node("landing"), AT, 0);
    nothingLeft();
    clickOn(node("landing"));
    nothingLeft();
    // Lost before it was a drag.
    press();
    moveTo(node("landing"), AT, 0);
    nothingLeft();
    clickOn(node("landing"));
    nothingLeft();
    // Released while another button is down.
    press();
    moveTo(node("landing"), AT, 3);
    expect(lit()).toEqual([node("landing")]);
    moveTo(node("landing"), AT, 2);
    nothingLeft();
    // Not even a move in between: the next press says so.
    press();
    moveTo(node("landing"));
    clickOn(node("landing"));
    nothingLeft();
  });

  it("a_lost_release_does_not_block_the_next_drag", async () => {
    await renderApp();
    press();
    moveTo(node("orders"));
    press();
    expect(image()).toBeNull();
    expect(lit()).toEqual([]);
    moveTo(node("landing"));
    release();
    expect(vi.mocked(startIssue).mock.calls).toEqual([["landing", "#858", false, undefined]]);
  });

  it("only_what_was_lit_is_dropped_on", async () => {
    await renderApp();
    press();
    moveTo(node("landing"));
    // The cards slide under a pointer that keeps still.
    under = node("orders");
    release();
    nothingLeft();
  });

  it("esc_during_a_drag_reaches_nobody_else", async () => {
    live("landing");
    await renderApp();
    const keys = typeIn("landing");
    const terminal = vi.fn();
    const app = vi.fn();
    for (const type of ["keydown", "keyup"] as const) {
      keys.addEventListener(type, terminal);
      window.addEventListener(type, app);
    }
    const esc = (repeat = false) => {
      const e = createEvent.keyDown(keys, { key: "Escape", repeat });
      fireEvent(keys, e);
      return e.defaultPrevented;
    };
    // A press alone is no drag yet, and neither is no press.
    expect(esc()).toBe(false);
    press();
    expect(esc()).toBe(false);
    expect(terminal).toHaveBeenCalledTimes(2);
    expect(app).toHaveBeenCalledTimes(2);
    moveTo(node("landing"));
    // Other keys go where they always go.
    fireEvent.keyDown(keys, { key: "a" });
    expect(terminal).toHaveBeenCalledTimes(3);
    expect(esc()).toBe(true);
    expect(image()).toBeNull();
    // Held a little too long: the repeats are the same press, and would interrupt Claude.
    expect(esc(true)).toBe(true);
    fireEvent.keyUp(keys, { key: "Escape" });
    expect(terminal).toHaveBeenCalledTimes(3);
    expect(app).toHaveBeenCalledTimes(3);
    expect(esc()).toBe(false);
    expect(terminal).toHaveBeenCalledTimes(4);
    for (const type of ["keydown", "keyup"] as const) window.removeEventListener(type, app);
  });

  it("a_press_on_a_row_moves_no_focus_and_selects_no_text", async () => {
    await renderApp([sess("landing")]);
    tell({ session: "landing", issue: ref(858, LONG) });
    // False: the default is prevented.
    expect(fireEvent.mouseDown(title())).toBe(false);
    expect(fireEvent.mouseDown(screen.getByRole("searchbox", { name: "Search issues" }))).toBe(true);
  });

  it("a_drag_renders_no_card", async () => {
    live("orders");
    await renderApp();
    await act(async () => {});
    labelled.ids.length = 0;
    press();
    moveTo(node("landing"));
    moveTo(node("landing"), { x: 310, y: 210 });
    moveTo(node("orders"));
    moveTo(null);
    expect(image()).not.toBeNull();
    release();
    expect(labelled.ids).toEqual([]);
  });

  it("one_drop_at_a_time", async () => {
    await renderApp();
    drop(node("landing"));
    drop(node("orders"));
    expect(startIssue).toHaveBeenCalledTimes(1);
    expect(image()!.textContent).toBe("Starting #858…");
    expect(lit()).toEqual([]);
    await asked[0]!.answer(null);
    drop(node("orders"));
    expect(vi.mocked(startIssue).mock.calls[1]).toEqual(["orders", "#858", false, undefined]);
  });
});

describe("dropping an issue on the empty canvas", () => {
  const NEW = sess("new", { name: "home-858", state: "unknown", position: { x: 200, y: 400 } });

  it.each([["before", true], ["after", false]])("drop_on_the_canvas_creates_a_session: its event %s the answer", async (_name, first) => {
    await renderApp();
    press();
    moveTo(node("landing"));
    expect(image()!.hasAttribute("data-new-session")).toBe(false);
    moveTo(pane());
    expect(lit()).toEqual([pane()]);
    expect(image()!.hasAttribute("data-new-session")).toBe(true);
    moveTo(node("landing"));
    expect(image()!.hasAttribute("data-new-session")).toBe(false);
    moveTo(pane());
    release();
    expect(startIssue).not.toHaveBeenCalled();
    expect(createForIssue).toHaveBeenCalledTimes(1);
    const [ws, key, at] = vi.mocked(createForIssue).mock.calls[0]!;
    expect([ws, key]).toEqual(["default", "#858"]);
    expect(at).toEqual({ x: expect.any(Number), y: expect.any(Number) });
    expect(image()!.textContent).toBe("Starting #858…");
    expect(image()!.hasAttribute("data-new-session")).toBe(false);
    expect(lit()).toEqual([]);

    if (first) emit({ type: "session_added", session: NEW });
    await made[0]!.answer({ session: NEW });
    if (!first) emit({ type: "session_added", session: NEW });
    expect(image()).toBeNull();
    expect(dialog()).toBeNull();
    expect(document.querySelectorAll('.react-flow__node[data-id="new"]')).toHaveLength(1);
    expect(node("new").classList.contains("selected")).toBe(true);
    expect(briefOf()).toBe("home-858");
  });

  it("the_card_is_centred_on_the_pointer", async () => {
    await renderApp();
    const dropAt = (x: number, y: number) => {
      press();
      moveTo(pane(), { x, y });
      release({ x, y });
    };
    dropAt(300, 200);
    await made[0]!.answer({ blocked: { reason: "not_open" } });
    click("OK");
    // A double-click there opens the dialog for a card at the same place: 220 × 112, around the pointer.
    dropAt(410, 256);
    const [a, b] = vi.mocked(createForIssue).mock.calls.map((c) => c[2]!);
    const zoom = Number(/scale\(([\d.]+)\)/.exec(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform)![1]);
    expect(b!.x - a!.x).toBeCloseTo(110 / zoom);
    expect(b!.y - a!.y).toBeCloseTo(56 / zoom);
  });

  it("an_arranged_workspace_places_the_card_itself", async () => {
    await renderApp(undefined, [{ ...HOME, tidy: true }]);
    drop(pane());
    expect(vi.mocked(createForIssue).mock.calls).toEqual([["default", "#858", null, undefined]]);
    await made[0]!.answer({ session: { ...NEW, position: null } });
    expect(node("new").classList.contains("selected")).toBe(true);
    expect(setTidy).not.toHaveBeenCalled();
  });

  it("panels_and_buttons_are_not_the_canvas", async () => {
    await renderApp();
    tell({ session: "landing", issue: ref(799, "Other") });
    fireEvent.click(within(node("landing")).getByRole("button", { name: /brief/i }));
    for (const el of [panel(), screen.getByRole("button", { name: "Arrange" }), document.querySelector(".sidebar")]) {
      expect(el).not.toBeNull();
      press();
      moveTo(el);
      expect(lit()).toEqual([]);
      release();
      nothingLeft();
    }
  });

  it("a_canvas_drop_leaves_you_where_you_are: a terminal in use", async () => {
    live("landing");
    await renderApp();
    await waitFor(() => expect(attach).toHaveBeenCalled());
    const keys = typeIn("landing");
    drop(pane());
    await made[0]!.answer({ session: NEW });
    expect(document.activeElement).toBe(keys);
    expect(node("landing").classList.contains("selected")).toBe(true);
    expect(node("new").classList.contains("selected")).toBe(false);
    expect(briefOf()).toBe("home-858");
  });

  it("a_canvas_drop_leaves_you_where_you_are: another workspace", async () => {
    await renderApp(undefined, [HOME, TWO]);
    drop(pane());
    fireEvent.click(screen.getByRole("button", { name: /Two/ }));
    await made[0]!.answer({ session: NEW });
    expect(vi.mocked(createForIssue).mock.calls[0]![0]).toBe("default");
    expect(panel()).toBeNull();
    expect(nodeEl("new")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^Home/ }));
    await waitFor(() => expect(nodeEl("new")).not.toBeNull());
  });

  it("a_failed_canvas_drop_says_why", async () => {
    await renderApp();
    drop(pane());
    await made[0]!.answer({ blocked: { reason: "not_open" } });
    expect(image()).toBeNull();
    expect(says()).toEqual(["#858 is already closed."]);
    expect(buttons()).toEqual(["OK"]);
    read();
    key.press("Escape");
    expect(dialog()).toBeNull();

    drop(pane());
    await made[1]!.fail({ code: "bad_request", message: "Couldn't read #858.", suggestion: null });
    expect(says()).toEqual(["Couldn't start #858.", "Couldn't read #858."]);
    expect(buttons()).toEqual(["OK"]);
    click("OK");
    expect(dialog()).toBeNull();
    expect(document.querySelectorAll(".react-flow__node")).toHaveLength(2);
  });
});

describe("dropping an issue on an orchestrator", () => {
  const LEAD = { name: "lead-92", orchestrator: true };
  const KID = sess("kid", { name: "home-858", state: "unknown", parent: "lead", position: { x: 1000, y: 344 } });
  const lead = (over: Partial<SessionInfo> = {}) => [sess("lead", { ...LEAD, position: { x: 1000, y: 200 }, ...over }), sess("orders", { position: { x: 300, y: 0 } })];
  const label = () => image()!.getAttribute("data-new-session");
  const toFull = async () => {
    select("lead");
    cmd("Enter");
    return waitFor(() => document.querySelector(".fullsize")!);
  };

  it("the_image_says_what_a_drop_makes", async () => {
    live("lead");
    await renderApp([...lead(), sess("two", { orchestrator: true, position: { x: 0, y: 900 } })]);
    press();
    for (const [el, says] of [
      [node("two"), "New child of two"],
      [node("lead").querySelector(".live-body"), "New child of lead-92"],
      [node("orders"), null],
      [pane(), "New session"],
      [document.querySelector(".sidebar"), null],
    ] as const) {
      moveTo(el);
      expect(label()).toBe(says);
    }
    // Switched off and on under a pointer that keeps still.
    moveTo(node("two"));
    for (const orchestrator of [false, true]) {
      emit({ type: "session_updated", session: sess("two", { orchestrator, position: { x: 0, y: 900 } }) });
      expect(label()).toBe(orchestrator ? "New child of two" : null);
    }
    fireEvent.keyDown(document.body, { key: "Escape" });
    const full = await toFull();
    press();
    moveTo(full);
    expect(label()).toBe("New child of lead-92");
  });

  it.each<[string, Partial<SessionInfo>, boolean]>([
    ["idle", {}, false],
    ["working", { state: "working" }, false],
    ["with unsent text", {}, true],
  ])("a_drop_makes_a_child: %s", async (_name, over, unsent) => {
    await renderApp(lead(over));
    if (unsent) markInput("lead", "half a prom");
    drop(node("lead"));
    expect(vi.mocked(createForIssue).mock.calls).toEqual([["default", "#858", { x: 1000, y: 344 }, { parent: "lead", anyway: false }]]);
    expect(image()!.textContent).toBe("Starting #858…");
    await made[0]!.answer({ session: KID });
    expect(startIssue).not.toHaveBeenCalled();
    expect(hasUnsent("lead")).toBe(unsent);
    expect(node("kid").classList.contains("selected")).toBe(true);
    expect(briefOf()).toBe("home-858");
    // The next one goes beside it.
    drop(node("lead"));
    expect(vi.mocked(createForIssue).mock.calls[1]![2]).toEqual({ x: 1252, y: 344 });
    forgetSession("lead");
  });

  it("from_full_size_you_stay_there", async () => {
    await renderApp(lead());
    const full = await toFull();
    drop(full);
    expect(vi.mocked(createForIssue).mock.calls).toEqual([["default", "#858", { x: 1000, y: 344 }, { parent: "lead", anyway: false }]]);
    await made[0]!.answer({ session: KID });
    expect(document.querySelector(".fullsize")!.getAttribute("aria-label")).toBe("lead-92, full size");
    expect(panel()).toBeNull();
    expect(startIssue).not.toHaveBeenCalled();
  });

  it("an_arranged_workspace_places_the_child_itself", async () => {
    await renderApp(lead(), [{ ...HOME, tidy: true }]);
    drop(node("lead"));
    expect(vi.mocked(createForIssue).mock.calls[0]![2]).toBeNull();
  });

  it("a_fourth_child_starts_a_new_line_in_an_arranged_workspace", async () => {
    await renderApp([...lead(), ...["a", "b", "c"].map((id, i) => sess(id, { parent: "lead", position: null, created_at: i }))], [{ ...HOME, tidy: true }]);
    drop(node("lead"));
    await made[0]!.answer({ session: { ...KID, position: null, created_at: 9 } });
    const y = (id: string) => Number(/translate\([^,]+, ?([-\d.]+)px/.exec(node(id).closest<HTMLElement>(".react-flow__node")!.style.transform)![1]);
    // Cards are 112 high, lines 80 apart.
    await waitFor(() => expect(["a", "b", "c", "kid"].map(y)).toEqual([192, 192, 192, 384]));
    expect(node("kid").classList.contains("selected")).toBe(true);
    expect(briefOf()).toBe("home-858");
  });

  it("it_ends_meanwhile", async () => {
    await renderApp(lead());
    drop(node("lead"));
    emit({ type: "session_removed", id: "lead" });
    await made[0]!.fail({ code: "bad_request", message: "lead-92 has ended.", suggestion: null });
    expect(says()).toEqual(["Couldn't start #858.", "lead-92 has ended."]);
    expect(startIssue).not.toHaveBeenCalled();
  });

  const ON: Blocked = { reason: "already_on", session: "web", name: "web-858", issue: ref(858, LONG) };
  const withOther = () => [...lead(), sess("web", { name: "web-858", parent: "lead", position: { x: 1000, y: 344 } })];

  it("already_on_offers_that_session", async () => {
    await renderApp(withOther());
    drop(node("lead"));
    await made[0]!.answer({ blocked: ON });
    expect(says()).toEqual(["web-858 is already working on #858"]);
    expect(buttons()).toEqual(["Show that session", "New child anyway", "Cancel"]);
    expect(document.activeElement!.textContent).toBe("Show that session");
    expect(document.activeElement!.className).toBe("primary");
    read();
    key.press("Escape");
    expect(dialog()).toBeNull();
    expect(panel()).toBeNull();

    drop(node("lead"));
    await made[1]!.answer({ blocked: ON });
    read();
    key.press("Enter");
    expect(dialog()).toBeNull();
    expect(briefOf()).toBe("web-858");
    expect(node("web").classList.contains("selected")).toBe(true);
    expect(createForIssue).toHaveBeenCalledTimes(2);

    // From full-size as from the issue list: its brief opens there.
    const full = await toFull();
    drop(full);
    await made[2]!.answer({ blocked: ON });
    click("Show that session");
    expect(document.querySelector(".fullsize")).not.toBeNull();
    expect(briefOf()).toBe("web-858");
  });

  it("that_session_comes_into_view", async () => {
    const size = { w: 1000, h: 700 };
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(size.w);
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(size.h);
    live("lead");
    // To the left, where an opening brief moves nothing.
    const far = { x: -30000, y: 20000 };
    await renderApp([...lead(), sess("web", { name: "web-858", parent: "lead", position: far })]);
    // Also when a terminal was in use.
    typeIn("lead");
    drop(node("lead"));
    await made[0]!.answer({ blocked: ON });
    click("Show that session");
    expect(node("web").classList.contains("selected")).toBe(true);
    expect(briefOf()).toBe("web-858");
    const [x, y, zoom] = /translate\((.+)px, (.+)px\) scale\((.+)\)/.exec(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform)!.slice(1).map(Number);
    const [left, top] = [far.x * zoom! + x!, far.y * zoom! + y!];
    expect(left >= 0 && left <= size.w && top >= 0 && top <= size.h).toBe(true);
  });

  it("already_on_can_make_another_one", async () => {
    await renderApp(withOther());
    drop(node("lead"));
    await made[0]!.answer({ blocked: ON });
    emit({ type: "session_removed", id: "web" });
    // Nothing to show any more.
    click("Show that session");
    expect(dialog()!.textContent).toContain("web-858 has ended.");
    click("New child anyway");
    expect(dialog()).toBeNull();
    expect(vi.mocked(createForIssue).mock.calls[1]).toEqual(["default", "#858", { x: 1000, y: 344 }, { parent: "lead", anyway: true }]);
    expect(image()!.textContent).toBe("Starting #858…");
  });
});

describe("dropping an issue on a session that has another one", () => {
  const OTHER: Blocked = { reason: "has_issue", issue: ref(799, "Export as CSV") };
  const KID = sess("kid", { name: "home-858", state: "unknown", parent: "landing", position: { x: 0, y: 144 } });
  const button = (name: string) => within(dialog()!).getByRole("button", { name });
  const refuse = async () => {
    drop(node("landing"));
    await asked[asked.length - 1]!.answer(OTHER);
  };

  it("a_new_child_is_the_first_choice", async () => {
    await renderApp();
    await refuse();
    expect(says()).toEqual(["landing is already working on #799 Export as CSV"]);
    expect(buttons()).toEqual(["New child session", "Switch to #858", "Cancel"]);
    expect(document.activeElement).toBe(button("New child session"));
    read();
    key.press("Enter");
    expect(dialog()).toBeNull();
    expect(vi.mocked(createForIssue).mock.calls).toEqual([["default", "#858", { x: 0, y: 144 }, { parent: "landing", anyway: false }]]);
    await made[0]!.answer({ session: KID });
    expect(node("kid").classList.contains("selected")).toBe(true);
    expect(startIssue).toHaveBeenCalledTimes(1);
  });

  it("switching_replaces_its_issue", async () => {
    await renderApp();
    await refuse();
    click("Switch to #858");
    expect(dialog()).toBeNull();
    expect(vi.mocked(startIssue).mock.calls[1]).toEqual(["landing", "#858", false, "#799"]);
    expect(dropPending.has("landing")).toBe(true);
    // Typed into meanwhile: sending it along still switches.
    await asked[1]!.answer({ reason: "unsent_text" });
    click("Send anyway");
    expect(vi.mocked(startIssue).mock.calls[2]).toEqual(["landing", "#858", false, "#799"]);
    // It has yet another one by now: the user sees that one first.
    await asked[2]!.answer({ reason: "has_issue", issue: ref(804, "Customer types") });
    expect(says()).toEqual(["landing is already working on #804 Customer types"]);
    click("Switch to #858");
    expect(vi.mocked(startIssue).mock.calls[3]).toEqual(["landing", "#858", false, "#804"]);
    await asked[3]!.answer(null);
    expect(briefOf()).toBe("landing");
    expect(createForIssue).not.toHaveBeenCalled();
  });

  it("switching_is_off_unless_it_could_take_a_drop", async () => {
    await renderApp();
    await refuse();
    const off = (over: Partial<SessionInfo>) => {
      emit({ type: "session_updated", session: sess("landing", over) });
      const b = button("Switch to #858");
      const why = document.getElementById(b.getAttribute("aria-describedby") ?? "")?.textContent ?? null;
      expect(b.getAttribute("aria-disabled")).toBe(String(why !== null));
      if (why !== null) fireEvent.click(b);
      expect(startIssue).toHaveBeenCalledTimes(1);
      return why;
    };
    expect(off({ state: "working" })).toBe("landing is working right now. Switch when it's idle.");
    expect(off({ state: "needs_you" })).toBe("landing is waiting for your answer. Answer it first.");
    expect(off({ state: "unknown" })).toBe("landing is still starting. Try again in a moment.");
    expect(off({ running: "shell" })).toBe("landing isn't running an AI.");
    expect(off({ orchestrator: true })).toBe("landing is an orchestrator now.");
    markInput("landing", "half a prom");
    expect(off({})).toBe("You typed something in landing that isn't sent yet.");
    // A restart empties its prompt.
    expect(off({ run: 1 })).toBeNull();
    // A plain question blocks no drop.
    expect(off({ run: 1, question: { line: "Go on?", text: "Go on?", context: null } })).toBeNull();
    // Making a child works all the while.
    expect(off({ run: 1, state: "working" })).not.toBeNull();
    click("New child session");
    expect(createForIssue).toHaveBeenCalledTimes(1);
  });

  it.each(["Cancel", "Esc"])("doing_nothing: %s", async (how) => {
    await renderApp();
    await refuse();
    read();
    if (how === "Esc") key.press("Escape");
    else click("Cancel");
    expect(dialog()).toBeNull();
    expect(panel()).toBeNull();
    expect(startIssue).toHaveBeenCalledTimes(1);
    expect(createForIssue).not.toHaveBeenCalled();
  });

  it("a_held_or_early_return_starts_nothing", async () => {
    live("landing");
    await renderApp();
    const got = keysOf("landing");
    drop(node("landing"));
    // Held since before the dialog opened.
    key.down("Enter");
    await asked[0]!.answer(OTHER);
    key.down("Enter", true);
    read();
    key.down("Enter", true);
    key.up("Enter");
    expect(dialog()).not.toBeNull();
    key.press("Escape");
    // Pressed too early.
    await refuse();
    key.press("Enter");
    key.down("Enter");
    read();
    key.up("Enter");
    expect(dialog()).not.toBeNull();
    expect(createForIssue).not.toHaveBeenCalled();
    expect(startIssue).toHaveBeenCalledTimes(2);
    expect(got).toEqual(["keydown Enter"]);
  });
});

describe("a drop that can't be", () => {
  const TITLE = "New public landing page /partners with login";
  it.each<[string, SessionState, Blocked, string[], string[]]>([
    [
      "has_issue, the same", "idle", { reason: "has_issue", issue: ref(858, TITLE) },
      [`landing is already working on #858 ${TITLE}`],
      ["OK", "Show brief"],
    ],
    ["no_agent", "idle", { reason: "no_agent" }, ["landing isn't running an AI, so it can't work on an issue."], ["OK"]],
    ["needs_you", "needs_you", { reason: "needs_you" }, ["landing is waiting for your answer. Answer it first."], ["OK", "Answer"]],
    [
      "needs_you, maybe", "idle", { reason: "needs_you" },
      ["landing may still have a question open. Check its terminal first."],
      ["OK", "Open terminal"],
    ],
    ["starting", "unknown", { reason: "starting" }, ["landing is still starting. Try again in a moment."], ["OK"]],
    ["working", "working", { reason: "working" }, ["landing is working right now. Drop the issue again when it's done."], ["OK"]],
    [
      "unsent_text", "idle", { reason: "unsent_text" },
      ["You typed something in landing that isn't sent yet. The issue would be added to it."],
      ["Cancel", "Send anyway"],
    ],
    ["not_open", "idle", { reason: "not_open" }, ["#858 is already closed."], ["OK"]],
  ])("each_blocked_reason_has_its_dialog: %s", async (_name, state, blocked, texts, names) => {
    await renderApp([sess("landing", { state })]);
    drop(node("landing"));
    await asked[0]!.answer(blocked);
    expect(image()).toBeNull();
    expect(says()).toEqual(texts);
    expect(buttons()).toEqual(names);
    // Return closes it, and never sends anything.
    expect(document.activeElement!.textContent).toBe(names[0]);
    expect(dropPending.has("landing")).toBe(false);
    expect(briefOf()).toBeNull();
    click(names[0]!);
    expect(dialog()).toBeNull();
    expect(startIssue).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["the service's", { code: "bad_request", message: "Couldn't read #858.", suggestion: null }, "Couldn't read #858."],
    ["any other", "rlyehd is gone", "rlyehd is gone"],
  ])("an_error_has_its_dialog: %s", async (_name, error, message) => {
    await renderApp();
    drop(node("landing"));
    await asked[0]!.fail(error);
    expect(image()).toBeNull();
    expect(says()).toEqual(["Couldn't start #858.", message]);
    expect(buttons()).toEqual(["OK"]);
    expect(dropPending.has("landing")).toBe(false);
  });

  it("answer_opens_the_panel_of_the_one_that_asks", async () => {
    await renderApp([sess("landing", { state: "needs_you" })]);
    drop(node("landing"));
    await asked[0]!.answer({ reason: "needs_you" });
    click("Answer");
    expect(dialog()).toBeNull();
    expect(document.querySelector(".session-panel")!.getAttribute("aria-label")).toBe("Panel of landing");
  });

  it("unsent_text_asks_then_sends", async () => {
    await renderApp();
    markInput("landing", "half a prom");
    drop(node("landing"));
    expect(vi.mocked(startIssue).mock.calls).toEqual([["landing", "#858", true, undefined]]);
    await asked[0]!.answer({ reason: "unsent_text" });
    click("Cancel");
    expect(dialog()).toBeNull();
    expect(startIssue).toHaveBeenCalledTimes(1);
    expect(hasUnsent("landing")).toBe(true);

    drop(node("landing"));
    await asked[1]!.answer({ reason: "unsent_text" });
    expect(dropPending.has("landing")).toBe(false);
    click("Send anyway");
    expect(vi.mocked(startIssue).mock.calls[2]).toEqual(["landing", "#858", false, undefined]);
    // Another request like the first: it can be typed into meanwhile, and takes as long.
    expect(dialog()).toBeNull();
    expect(dropPending.has("landing")).toBe(true);
    expect(image()!.textContent).toBe("Starting #858…");
    await asked[2]!.answer({ reason: "unsent_text" });
    expect(buttons()).toEqual(["Cancel", "Send anyway"]);
    click("Send anyway");
    await asked[3]!.answer(null);
    expect(dialog()).toBeNull();
    expect(image()).toBeNull();
    expect(dropPending.has("landing")).toBe(false);
    expect(hasUnsent("landing")).toBe(false);
    expect(briefOf()).toBe("landing");
  });

  it("the_dialog_has_the_keyboard_until_it_closes", async () => {
    live("landing");
    await renderApp();
    const keys = typeIn("landing");
    drop(node("landing"));
    expect(document.activeElement).toBe(keys);
    await asked[0]!.answer({ reason: "working" });
    expect(document.activeElement!.textContent).toBe("OK");
    expect(termFocus).not.toHaveBeenCalled();
    read();
    // The app's keys do nothing behind it, nor in it.
    fireEvent.keyDown(document.activeElement!, { key: "Enter", code: "Enter", metaKey: true });
    key.up("Enter");
    expect(document.querySelector(".fullsize")).toBeNull();
    // A press on its text leaves the focus, so Esc still closes it.
    expect(fireEvent.mouseDown(within(dialog()!).getByText(/working right now/))).toBe(false);
    expect(dialog()).not.toBeNull();
    key.press("Escape");
    expect(dialog()).toBeNull();
    expect(termFocus).toHaveBeenCalledTimes(1);
    // A click beside it closes it, too; in full-size as well.
    cmd("Enter");
    await waitFor(() => expect(document.querySelector(".fullsize .term-host")).not.toBeNull());
    document.querySelector(".fullsize .term-host")!.append(keys);
    keys.focus();
    drop(document.querySelector(".fullsize")!);
    await asked[1]!.answer({ reason: "working" });
    termFocus.mockClear();
    fireEvent.mouseDown(document.querySelector(".overlay")!);
    expect(dialog()).toBeNull();
    // The terminal takes the focus itself; the dialog doesn't put it there.
    expect(termFocus).toHaveBeenCalledTimes(1);
    expect(document.activeElement).not.toBe(keys);
  });

  it.each(["Enter", "Escape", " "])("a_held_key_never_reaches_the_terminal: '%s'", async (k) => {
    live("landing");
    await renderApp();
    const got = keysOf("landing");
    drop(node("landing"));
    await asked[0]!.answer({ reason: "working" });
    read();
    key.down(k);
    key.down(k, true);
    key.down(k, true);
    expect(got).toEqual([]);
    expect(dialog()).not.toBeNull();
    // It acts on the release, which stays in the dialog as well.
    key.up(k);
    expect(dialog()).toBeNull();
    expect(got).toEqual([]);
    key.press("a");
    expect(got).toEqual(["keydown a", "keyup a"]);
  });

  it.each(["Enter", "Escape", " "])("a_key_already_down_does_nothing: '%s'", async (k) => {
    live("landing");
    await renderApp();
    const got = keysOf("landing");
    drop(node("landing"));
    key.down(k);
    expect(got).toEqual([`keydown ${k}`]);
    await asked[0]!.answer({ reason: "unsent_text" });
    key.down(k, true);
    read();
    key.down(k, true);
    key.up(k);
    expect(buttons()).toEqual(["Cancel", "Send anyway"]);
    expect(document.activeElement!.textContent).toBe("Cancel");
    key.press(k);
    expect(dialog()).toBeNull();
    expect(got).toEqual([`keydown ${k}`]);
    expect(startIssue).toHaveBeenCalledTimes(1);
  });

  it.each(["Enter", "Escape", " "])("nothing_is_dismissed_unread: '%s'", async (k) => {
    await renderApp();
    drop(node("landing"));
    await asked[0]!.answer({ reason: "working" });
    key.press(k);
    expect(dialog()).not.toBeNull();
    // What begins too early doesn't count later either.
    key.down(k);
    read();
    key.up(k);
    expect(dialog()).not.toBeNull();
    key.press(k);
    expect(dialog()).toBeNull();
    // A click works at once.
    drop(node("landing"));
    await asked[1]!.answer({ reason: "working" });
    click("OK");
    expect(dialog()).toBeNull();
  });

  it("tab_goes_both_ways", async () => {
    await renderApp();
    drop(node("landing"));
    await asked[0]!.answer({ reason: "unsent_text" });
    read();
    const tab = (shiftKey: boolean) => {
      fireEvent.keyDown(document.activeElement!, { key: "Tab", code: "Tab", shiftKey });
      return document.activeElement!.textContent;
    };
    expect([tab(false), tab(false), tab(true), tab(true), tab(true)]).toEqual(["Send anyway", "Cancel", "Send anyway", "Cancel", "Send anyway"]);
    // From the text, which has no focus of its own: the last one.
    fireEvent.keyDown(dialog()!, { key: "Tab", code: "Tab", shiftKey: true });
    expect(document.activeElement!.textContent).toBe("Send anyway");
    fireEvent.keyDown(dialog()!, { key: "Tab", code: "Tab" });
    expect(document.activeElement!.textContent).toBe("Cancel");
    // With three buttons, one way isn't the other.
    const third = document.createElement("button");
    third.textContent = "third";
    dialog()!.append(third);
    expect([tab(false), tab(false), tab(true), tab(true), tab(true)]).toEqual(["Send anyway", "third", "Send anyway", "Cancel", "third"]);
  });

  it("its_other_button_by_keyboard", async () => {
    live("landing");
    await renderApp();
    const got = keysOf("landing");
    const other = () => within(dialog()!).getAllByRole("button")[1]!;
    drop(node("landing"));
    await asked[0]!.answer({ reason: "unsent_text" });
    read();
    // Pressed on Cancel and released on the other one: neither.
    key.down("Enter");
    key.press("Tab");
    expect(document.activeElement).toBe(other());
    key.up("Enter");
    expect(dialog()).not.toBeNull();
    key.down("Enter");
    key.down("Enter", true);
    expect(startIssue).toHaveBeenCalledTimes(1);
    key.up("Enter");
    expect(dialog()).toBeNull();
    expect(vi.mocked(startIssue).mock.calls[1]).toEqual(["landing", "#858", false, undefined]);
    await asked[1]!.answer({ reason: "needs_you" });
    read();
    key.press("Tab");
    key.press("Tab");
    expect(document.activeElement!.textContent).toBe("OK");
    key.press("Tab");
    key.down("Enter");
    key.down("Enter", true);
    key.up("Enter");
    expect(dialog()).toBeNull();
    expect(termFocus).toHaveBeenCalled();
    expect(got).toEqual([]);
  });

  it.each([
    ["new session", () => cmd("t", "KeyT"), () => screen.getByRole<HTMLInputElement>("textbox", { name: "Name" })],
    ["new workspace", () => fireEvent.click(screen.getByRole("button", { name: /workspace$/ })), () => screen.getByRole<HTMLInputElement>("textbox", { name: "Name" })],
  ])("another_dialog_gets_its_focus_back: %s", async (_name, open, field) => {
    live("landing");
    await renderApp();
    typeIn("landing");
    drop(node("orders"));
    open();
    fireEvent.change(field(), { target: { value: "ship" } });
    expect(document.activeElement).toBe(field());
    await asked[0]!.answer({ reason: "working" });
    expect(document.activeElement!.textContent).toBe("OK");
    read();
    key.press("Escape");
    expect(dialog()).toBeNull();
    expect(document.activeElement).toBe(field());
    expect(field().value).toBe("ship");
    expect(termFocus).not.toHaveBeenCalled();
  });

  const HAS_ISSUE: Blocked = { reason: "has_issue", issue: ref(858, TITLE) };

  it("show_brief_and_open_terminal", async () => {
    await renderApp();
    tell({ session: "landing", issue: ref(858, TITLE) });
    drop(node("landing"));
    await asked[0]!.answer(HAS_ISSUE);
    click("Show brief");
    expect(dialog()).toBeNull();
    expect(briefOf()).toBe("landing");

    drop(node("orders"));
    await asked[1]!.answer({ reason: "needs_you" });
    click("Open terminal");
    expect(dialog()).toBeNull();
    expect(node("orders").classList.contains("session-live")).toBe(true);
    expect(node("orders").classList.contains("selected")).toBe(true);
    await waitFor(() => expect(termFocus).toHaveBeenCalled());

    // In full-size its terminal is there already: the panel over it gives way.
    cmd("Enter");
    const full = await waitFor(() => document.querySelector(".fullsize")!);
    expect(briefOf()).toBe("orders");
    drop(full);
    await asked[2]!.answer({ reason: "needs_you" });
    termFocus.mockClear();
    click("Open terminal");
    expect(panel()).toBeNull();
    expect(document.querySelector(".fullsize")!.getAttribute("aria-label")).toBe("orders, full size");
    expect(termFocus).toHaveBeenCalled();
    // Its answer comes after the mini-map showed another one: back to it.
    drop(document.querySelector(".fullsize")!);
    fireEvent.click(within(screen.getByRole("group", { name: "Mini-map" })).getByRole("button", { name: "landing" }));
    await asked[3]!.answer({ reason: "needs_you" });
    click("Open terminal");
    expect(document.querySelector(".fullsize")!.getAttribute("aria-label")).toBe("orders, full size");
  });

  it("the_session_ends_meanwhile", async () => {
    await renderApp();
    // While it is asked,
    drop(node("landing"));
    emit({ type: "session_removed", id: "landing" });
    expect(image()).not.toBeNull();
    await asked[0]!.fail({ code: "bad_request", message: 'no session "landing"', suggestion: null });
    expect(image()).toBeNull();
    expect(dialog()).toBeNull();
    expect(dropPending.has("landing")).toBe(false);
    // accepted at the last moment,
    emit({ type: "session_added", session: sess("landing") });
    drop(node("landing"));
    emit({ type: "session_removed", id: "landing" });
    await asked[1]!.answer(null);
    expect(briefOf()).toBeNull();
    // or while the dialog is open.
    live("orders");
    drop(node("orders"));
    await asked[2]!.answer({ reason: "unsent_text" });
    expect(dialog()).not.toBeNull();
    emit({ type: "session_removed", id: "orders" });
    expect(dialog()).toBeNull();
    // Nor does it come back with the session, say after a reconnect.
    emit({ type: "session_added", session: sess("orders") });
    expect(dialog()).toBeNull();
  });

  it("the_workspace_is_switched_meanwhile", async () => {
    await renderApp([sess("landing"), sess("other", { workspace: "w2" })], [HOME, TWO]);
    tell({ session: "landing", issue: ref(858, TITLE) });
    const leave = async () => {
      drop(node("landing"));
      cmd("2", "Digit2");
      await waitFor(() => expect(nodeEl("other")).not.toBeNull());
      select("other");
      expect(image()!.textContent).toBe("Starting #858…");
    };
    // Accepted: nothing changes in the workspace you are in now.
    await leave();
    await asked[0]!.answer(null);
    expect(image()).toBeNull();
    expect(briefOf()).toBeNull();
    expect(node("other").classList.contains("selected")).toBe(true);
    cmd("1", "Digit1");
    await waitFor(() => expect(nodeEl("landing")).not.toBeNull());
    await screen.findByText(LONG);

    // Refused: its buttons go to the session's own workspace.
    await leave();
    await asked[1]!.answer(HAS_ISSUE);
    expect(says()[0]).toContain("landing is already working on #858");
    click("Show brief");
    expect(briefOf()).toBe("landing");
    expect(node("landing").classList.contains("selected")).toBe(true);
    await screen.findByText(LONG);

    await leave();
    await asked[2]!.answer({ reason: "needs_you" });
    click("Open terminal");
    expect(node("landing").classList.contains("session-live")).toBe(true);
    expect(JSON.parse(localStorage.getItem("cthux.live.default")!)).toEqual(["landing"]);
    expect(localStorage.getItem("cthux.live.w2")).toBeNull();
    await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));
    // At 1:1, as if opened from its brief, not with the whole tree in view.
    expect(document.querySelector<HTMLElement>(".react-flow__viewport")!.style.transform).toContain("scale(1)");
  });
});

describe("dropping an issue with sub-issues", () => {
  const LEAD = sess("new", { name: "home-858", state: "unknown", orchestrator: true, position: { x: 200, y: 400 } });
  const kid = (n: number, parent = "new") => sess(`kid${n}`, { name: `home-${n}`, state: "unknown", parent, position: { x: 0, y: 900 } });
  const SUBS: SubIssueList = { issues: [{ issue: issue(12, "Links"), writing: true }, { issue: issue(14, "Search"), writing: true }], elsewhere: 0 };
  let answer: (l: SubIssueList) => Promise<void>;
  let fail: (e: unknown) => Promise<void>;

  beforeEach(() => {
    vi.mocked(listIssues).mockImplementation(async (workspace) => ({ workspace, issues: workspace === "default" ? [{ ...issue(858, LONG), subs: { done: 0, total: 2 } }] : [] }));
    vi.mocked(listSubIssues).mockImplementation(
      () =>
        new Promise((yes, no) => {
          answer = (l) => act(async () => yes(l));
          fail = (e) => act(async () => no(e));
        }),
    );
  });

  const chooser = () => screen.queryByRole("dialog", { name: "Start sub-issues of #858" });
  const tick = (key: string) => fireEvent.click(within(chooser()!).getByRole("checkbox", { name: new RegExp(key) }));
  const calls = () => vi.mocked(createForIssue).mock.calls;
  const open = async (on: Element) => {
    drop(on);
    await answer(SUBS);
  };
  const lead = () => [sess("lead", { orchestrator: true, position: { x: 1000, y: 200 } }), sess("orders")];

  it("without_open_ones_there_is_no_dialog", async () => {
    vi.mocked(listIssues).mockImplementation(async (workspace) => ({ workspace, issues: [{ ...issue(858, LONG), subs: { done: 2, total: 2 } }] }));
    await renderApp();
    drop(pane());
    expect(listSubIssues).not.toHaveBeenCalled();
    expect(calls()).toHaveLength(1);
  });

  it("on_the_canvas_it_starts_an_orchestrator_and_its_children", async () => {
    await renderApp();
    drop(pane());
    expect(vi.mocked(listSubIssues).mock.calls).toEqual([["default", "#858"]]);
    expect(image()!.textContent).toBe("Starting #858…");
    await answer(SUBS);
    expect(image()).toBeNull();
    expect(calls()).toEqual([]);
    within(chooser()!).getByText("Below a new orchestrator");
    tick("#12");
    tick("#14");
    click("Start 2 sessions");
    expect(calls()[0]).toEqual(["default", "#858", { x: expect.any(Number), y: expect.any(Number) }, { lead: ["#12", "#14"] }]);
    await made[0]!.answer({ session: LEAD });
    expect(calls()[1]).toEqual(["default", "#12", { x: 200, y: 544 }, { parent: "new", anyway: false }]);
    await made[1]!.answer({ session: { ...kid(12), position: { x: 200, y: 544 } } });
    // Beside the first one, whose event hasn't come.
    expect(calls()[2]).toEqual(["default", "#14", { x: 452, y: 544 }, { parent: "new", anyway: false }]);
    await made[2]!.answer({ session: kid(14) });
    expect(chooser()).toBeNull();
    expect(node("new").classList.contains("selected")).toBe(true);
    expect(dropSubBriefs).toHaveBeenCalledWith("default");
  });

  it("on_an_orchestrator_they_go_below_it", async () => {
    await renderApp(lead());
    await open(node("lead"));
    within(chooser()!).getByText("Below lead");
    tick("#12");
    click("Start 1 session");
    expect(calls()).toEqual([["default", "#12", { x: 1000, y: 344 }, { parent: "lead", anyway: false }]]);
  });

  it("the_next_drop_finds_the_orchestrator_of_the_issue", async () => {
    await renderApp(lead());
    tell({ session: "lead", issue: ref(858, LONG) });
    tell({ session: "orders", issue: ref(14, "Search") });
    await open(pane());
    within(chooser()!).getByText("Below lead");
    within(chooser()!).getByText("in orders");
  });

  it("on_another_session_nothing_changes", async () => {
    await renderApp();
    drop(node("landing"));
    expect(startIssue).toHaveBeenCalledTimes(1);
    expect(listSubIssues).not.toHaveBeenCalled();
  });

  it.each<[string, () => Element, unknown]>([
    ["canvas", pane, undefined],
    ["orchestrator", () => node("lead"), { parent: "lead", anyway: false }],
  ])("all_closed_meanwhile_it_goes_on_as_before: %s", async (_name, on, opts) => {
    await renderApp(lead());
    drop(on());
    await answer({ issues: [], elsewhere: 0 });
    expect(chooser()).toBeNull();
    expect(calls().map((c) => [c[1], c[3]])).toEqual([["#858", opts]]);
  });

  it("says_why_they_cannot_be_read", async () => {
    await renderApp();
    drop(pane());
    await fail({ code: "bad_request", message: "Couldn't read #858.", suggestion: null });
    expect(screen.getByRole("dialog").textContent).toContain("Couldn't start #858.Couldn't read #858.");
    expect(calls()).toEqual([]);
  });

  it("briefs_come_before_and_after_the_answer", async () => {
    await renderApp();
    drop(pane());
    emit({ type: "sub_brief", workspace: "default", key: "#12", about: "Early." });
    await answer(SUBS);
    within(chooser()!).getByText("Early.");
    emit({ type: "sub_brief", workspace: "w2", key: "#14", about: "Elsewhere." });
    within(chooser()!).getByText("Writing…");
    emit({ type: "sub_brief", workspace: "default", key: "#99", about: "Of another parent." });
    expect(chooser()!.textContent).not.toContain("another parent");
    emit({ type: "sub_brief", workspace: "default", key: "#14", about: null });
    expect(chooser()!.textContent).not.toContain("Writing…");
  });

  it("cancel_starts_nothing", async () => {
    await renderApp();
    await open(pane());
    click("Cancel");
    expect(chooser()).toBeNull();
    expect(calls()).toEqual([]);
    expect(vi.mocked(dropSubBriefs).mock.calls).toEqual([["default"]]);
  });

  it("the_terminal_gets_the_keyboard_back", async () => {
    live("landing");
    await renderApp();
    typeIn("landing");
    await open(pane());
    expect(termFocus).not.toHaveBeenCalled();
    click("Cancel");
    expect(termFocus).toHaveBeenCalled();
  });

  it("hidden_it_names_all_that_failed", async () => {
    await renderApp(lead());
    await open(node("lead"));
    tick("#12");
    tick("#14");
    vi.useFakeTimers();
    try {
      click("Start 2 sessions");
      act(() => void vi.advanceTimersByTime(15_000));
      click("Hide");
      await made[0]!.fail({ code: "bad_request", message: "No room.", suggestion: null });
      await made[1]!.fail({ code: "bad_request", message: "Too late.", suggestion: null });
    } finally {
      vi.useRealTimers();
    }
    expect(dialog()!.textContent).toContain("Couldn't start #12, #14");
    expect(dialog()!.textContent).toContain("#12: No room. #14: Too late.");
  });

  it("one_session_for_all_is_as_before", async () => {
    await renderApp();
    await open(pane());
    click("One session for all");
    expect(chooser()).toBeNull();
    expect(calls()).toEqual([["default", "#858", { x: expect.any(Number), y: expect.any(Number) }, undefined]]);
    expect(dropSubBriefs).toHaveBeenCalledTimes(1);
  });

  it("a_child_that_is_refused_says_why", async () => {
    await renderApp(lead());
    await open(node("lead"));
    tick("#12");
    click("Start 1 session");
    await made[0]!.answer({ blocked: { reason: "not_open" } });
    within(chooser()!).getByText("#12 is already closed.");
    click("Start 1 session");
    await made[1]!.answer({ blocked: { reason: "already_on", session: "x", name: "home-12", issue: ref(12, "Links") } });
    within(chooser()!).getByText("home-12 is already working on #12");
  });

  it("goes_with_its_workspace_and_its_orchestrator", async () => {
    await renderApp(lead(), [HOME, TWO]);
    await open(node("lead"));
    emit({ type: "session_removed", id: "lead" });
    within(chooser()!).getByText("Below a new orchestrator");
    emit({ type: "workspace_removed", id: "default" });
    expect(chooser()).toBeNull();
  });
});
