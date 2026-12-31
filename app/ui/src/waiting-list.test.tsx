// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { attach, dismissQuestion, listSessions, subscribe } from "./bridge";
import type { AskedQuestion, Event, SessionInfo, WorkspaceInfo } from "./protocol";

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
  getLinear: vi.fn(async () => ({ state: "not_connected" })),
  getBriefSettings: vi.fn(async () => ({ writer: "apple", apple_problem: null })),
  setBriefWriter: vi.fn(async () => {}),
  acceptSuggestion: vi.fn(async () => {}),
  dismissSuggestion: vi.fn(async () => {}),
  refreshBrief: vi.fn(async () => {}),
  unlinkIssue: vi.fn(async () => {}),
  dismissQuestion: vi.fn(async () => {}),
}));

/** Every mounted test terminal's focus(), and the key handler of the last one. */
const termFocus = vi.hoisted(() => vi.fn());
const term = vi.hoisted(() => ({ key: (_e: unknown): unknown => undefined }));
/** The keys that reached a terminal, as `j` or, repeated, `j…`. */
const typed = vi.hoisted(() => [] as string[]);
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
    open(host: HTMLElement) {
      host.addEventListener("keydown", (e) => {
        typed.push(e.repeat ? `${e.key}…` : e.key);
        if (term.key(e) === "handled") e.preventDefault();
      });
    },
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
    setKeyHandler(fn: (e: unknown) => unknown) {
      term.key = fn;
    },
    setLinkHandler() {},
    dispose() {},
  }),
}));

const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };
const BETA: WorkspaceInfo = { id: "b", name: "beta", folder: "/b", tidy: false };
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: { x: 0, y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
/** In the order of their waiting: lead (for kid), a, b. */
const lead = sess("lead", { workspace: "b", orchestrator: true, asked: [q(1, { about: "kid", about_name: "kid", text: "Is the icon fine?" })] });
const ALL = [
  sess("a", { asked: [q(3)] }),
  sess("b", { question: { line: "Which?", text: "Well. Which?", context: null }, waiting_since: 4, position: { x: 300, y: 0 } }),
  sess("quiet", { position: { x: 600, y: 0 } }),
  lead,
  sess("kid", { workspace: "b", parent: "lead", position: { x: 300, y: 0 } }),
];
const settle = () => act(async () => {});
async function renderApp(sessions = ALL) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  const r = render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(2));
  await settle();
  return r;
}
const section = () => screen.getByRole("region", { name: "Waiting for you" });
const heading = () => section().querySelector<HTMLButtonElement>(".section-fold")!;
const rows = () => [...section().querySelectorAll<HTMLButtonElement>(".wait")];
const row = (text: string) => rows().find((r) => r.textContent!.includes(text))!;
const next = () => section().querySelector<HTMLButtonElement>(".next-waiting");
const nextFull = () => document.querySelector<HTMLButtonElement>(".full-header .next-waiting");
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};
const press = async (key: string, at: Element = document.body) => {
  fireEvent.keyDown(at, { key, metaKey: true });
  await settle();
};
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
/** The session whose panel is open. */
const panel = () => document.querySelector(".session-panel")?.getAttribute("aria-label")?.replace("Panel of ", "") ?? null;
/** Opens a session's terminal, from the list of sessions. */
const goTo = (name: string) => click([...document.querySelectorAll<HTMLElement>(".sess")].find((e) => e.querySelector(".sess-name")!.textContent === name)!);
const full = () => document.querySelector(".fullsize")?.getAttribute("data-session-drop") ?? null;
const isLive = (id: string) => document.querySelector(`.react-flow__node[data-id="${id}"] .live-body`) !== null;
/** The session and workspace marked in the list below. */
const at = () => [...document.querySelectorAll(".sess[aria-current] .sess-name, .ws[aria-current] .ws-name")].map((e) => e.textContent);

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  typed.length = 0;
});
afterEach(() => {
  // No key is held into the next test.
  fireEvent.blur(window);
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("the list", () => {
  it("shows_every_question_under_the_session_it_is_about", async () => {
    await renderApp();
    expect(heading().textContent).toBe("Waiting for you3");
    expect([...section().querySelectorAll(".wait-name")].map((e) => e.textContent)).toEqual(["kid", "a", "b"]);
    expect(row("Is the icon fine?").textContent).toContain("asked by lead");
    expect(row("Question 3?").textContent).not.toContain("asked by");
    expect(row("Which?").querySelector(".wait-text")!.textContent).toBe("Which?");
    expect(row("Which?").title).toBe("Well. Which?");
    expect(section().compareDocumentPosition(screen.getByRole("navigation", { name: "Workspaces and sessions" })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("names_the_session_a_question_is_about_once_that_is_gone", async () => {
    await renderApp([lead]);
    expect(section().querySelector(".wait-name")!.textContent).toBe("lead");
    expect(row("Is the icon fine?").querySelector(".wait-by")!.textContent).toBe("about kid");
  });

  it("is_only_its_heading_with_nothing_waiting", async () => {
    await renderApp([sess("quiet")]);
    expect(heading().textContent).toBe("Nothing is waiting for you");
    expect(next()).toBeNull();
    expect(rows()).toEqual([]);
  });

  it("says_why_a_dim_row_doesn't_wait_and_doesn't_count_it", async () => {
    await renderApp([sess("a", { asked: [q(1, { stage: "writing" }), q(2, { stage: "replied" })] })]);
    expect(heading().textContent).toBe("Waiting for you");
    expect(next()!.disabled).toBe(true);
    expect(rows().map((r) => r.querySelector(".wait-time")!.textContent)).toEqual(["still writing", "replied"]);
    expect(rows().every((r) => r.classList.contains("dim"))).toBe(true);
  });

  it("shows_how_long_it_waits_and_keeps_that_up_to_date", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    const now = Date.now();
    await renderApp([sess("a", { asked: [q(1, { at: now - 45_000 })] }), sess("old", { state: "needs_you", dialog: 3 })]);
    const time = (text: string) => row(text).querySelector(".wait-time")?.textContent;
    expect(time("Question 1?")).toBe("now");
    // Without a known start it says none.
    expect(time("needs you")).toBeUndefined();
    expect(row("needs you").textContent).toContain("+2");
    act(() => void vi.advanceTimersByTime(30_000));
    expect(time("Question 1?")).toBe("1m");
  });

  it("closes_a_question_but_not_a_dialog", async () => {
    await renderApp([sess("a", { asked: [q(3)] }), sess("b", { question: { line: "Which?", text: "Which?", context: null } }), sess("c", { state: "needs_you", activity: "wants Bash" })]);
    await click(screen.getByRole("button", { name: "Answered: Question 3?" }));
    await click(screen.getByRole("button", { name: "Answered: Which?" }));
    expect(vi.mocked(dismissQuestion).mock.calls).toEqual([["a", 3], ["b", null]]);
    expect(row("wants Bash")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Answered: wants Bash" })).toBeNull();
    expect(at()).toEqual(["Home"]);
  });

  it("keeps_a_row_that_couldn't_be_closed", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await renderApp();
    vi.mocked(dismissQuestion).mockRejectedValueOnce("gone");
    await click(screen.getByRole("button", { name: "Answered: Question 3?" }));
    expect(warn).toHaveBeenCalledWith("cthux: dismiss_question:", "gone");
    expect(row("Question 3?")).toBeTruthy();
  });

  it("remembers_its_fold_and_keeps_count_and_next", async () => {
    const first = await renderApp();
    await click(heading());
    expect(rows()).toEqual([]);
    first.unmount();
    await renderApp();
    expect(rows()).toEqual([]);
    expect(heading().getAttribute("aria-expanded")).toBe("false");
    expect(heading().textContent).toBe("Waiting for you3");
    expect(next()!.disabled).toBe(false);
    await click(heading());
    expect(rows()).toHaveLength(3);
  });

  it("a_press_moves_no_focus", async () => {
    await renderApp();
    const controls = [heading(), next()!, row("Question 3?"), screen.getByRole("button", { name: "Answered: Question 3?" })];
    for (const el of controls) expect(fireEvent.mouseDown(el)).toBe(false);
    await goTo("a");
    await press("Enter");
    expect(fireEvent.mouseDown(nextFull()!)).toBe(false);
  });
});

describe("before the list is known", () => {
  const unknown = () => {
    expect(heading().textContent).toBe("Waiting for you");
    expect(next()!.disabled).toBe(true);
  };

  it("doesn't_say_that_nothing_waits_until_the_first_sync", async () => {
    let connect = (_: SessionInfo[]) => {};
    vi.mocked(listSessions).mockReturnValueOnce(new Promise((ok) => (connect = ok)));
    fake.sessions = [];
    fake.workspaces = [HOME];
    render(<App />);
    await settle();
    unknown();
    await act(async () => connect([]));
    expect(heading().textContent).toBe("Nothing is waiting for you");
    expect(next()).toBeNull();
  });

  it("counts_nothing_and_goes_nowhere_while_sessions_still_come_in", async () => {
    vi.mocked(subscribe).mockImplementationOnce(async (on) => {
      fake.emit = on;
      on({ type: "session_added", session: ALL[0]! });
    });
    fake.sessions = ALL;
    fake.workspaces = [HOME, BETA];
    render(<App />);
    await settle();
    unknown();
    await press("j");
    expect(at()).toEqual(["Home"]);
    await act(async () => ALL.forEach((session) => fake.emit({ type: "session_added", session })));
    expect(heading().textContent).toBe("Waiting for you3");
    expect(next()!.disabled).toBe(false);
  });

  it("doesn't_say_it_while_the_service_can't_be_reached", async () => {
    vi.mocked(listSessions).mockRejectedValueOnce("no socket");
    const first = render(<App />);
    await settle();
    expect(screen.getByText(/Can't reach the session service/)).toBeTruthy();
    unknown();
    first.unmount();
    // The list came, the events didn't.
    fake.sessions = [];
    vi.mocked(subscribe).mockRejectedValueOnce("gone");
    render(<App />);
    await settle();
    expect(screen.getByText(/Can't reach the session service/)).toBeTruthy();
    unknown();
  });
});

describe("the focus when a row goes", () => {
  const abc = [1, 2, 3].map((n) => sess(`s${n}`, { asked: [q(n)], position: { x: 300 * n, y: 0 } }));
  const close = (n: number) => screen.getByRole("button", { name: `Answered: Question ${n}?` });
  const gone = (n: number) => update({ ...abc[n - 1]!, asked: [] });
  const focused = () => document.activeElement;

  it("goes_to_the_next_then_the_previous_then_the_heading", async () => {
    await renderApp(abc);
    close(2).focus();
    await click(close(2));
    // Not before the row really goes.
    expect(focused()).toBe(close(2));
    await gone(2);
    expect(focused()).toBe(close(3));
    await gone(3);
    expect(focused()).toBe(close(1));
    await gone(1);
    expect(focused()).toBe(heading());
  });

  it("does_so_from_the_text_button_too_and_passes_over_a_dialog", async () => {
    const dialog = sess("dialog", { state: "needs_you", activity: "wants Bash", waiting_since: 2 });
    await renderApp([abc[0]!, dialog, abc[2]!]);
    row("Question 1?").focus();
    await gone(1);
    expect(focused()).toBe(close(3));
    row("wants Bash").focus();
    await update({ ...dialog, state: "working" });
    expect(focused()).toBe(close(3));
  });

  it("also_goes_on_while_the_window_is_in_the_background", async () => {
    await renderApp(abc);
    close(1).focus();
    // The window's blur: the element stays the document's active one.
    fireEvent.blur(close(1));
    await gone(1);
    expect(focused()).toBe(close(2));
  });

  it("stays_on_a_row_that_only_moves_to_another_group", async () => {
    const kid = sess("kid", { parent: "top", asked: [q(2)] });
    const top = sess("top", { orchestrator: true, asked: [q(1)] });
    await renderApp([top, kid]);
    row("Question 2?").focus();
    await update({ ...top, asked: [] });
    expect(focused()).toBe(row("Question 2?"));
  });

  it("is_left_alone_when_it_is_elsewhere", async () => {
    await renderApp(abc);
    // A mouse press on it.
    await click(close(1));
    await gone(1);
    expect(focused()).toBe(document.body);
    // It was on the row, and left it.
    close(2).focus();
    const search = screen.getByRole("searchbox", { name: "Search issues" });
    search.focus();
    await gone(2);
    expect(focused()).toBe(search);
    close(3).focus();
    close(3).blur();
    await gone(3);
    expect(focused()).toBe(document.body);
    expect(termFocus).not.toHaveBeenCalled();
  });

  it("is_left_alone_after_a_render_that_found_it_elsewhere", async () => {
    await renderApp(abc);
    const search = screen.getByRole("searchbox", { name: "Search issues" });
    close(1).focus();
    // As in a window in the background, which sends no focus events.
    const drop = (e: globalThis.Event) => e.stopImmediatePropagation();
    const events = ["focus", "blur", "focusin", "focusout"];
    for (const e of events) window.addEventListener(e, drop, true);
    search.focus();
    await gone(2);
    expect(focused()).toBe(search);
    search.blur();
    for (const e of events) window.removeEventListener(e, drop, true);
    await gone(1);
    expect(focused()).toBe(document.body);
  });

  it("a_key_held_down_closes_no_further_question", async () => {
    await renderApp(abc);
    expect(fireEvent.keyDown(close(1), { key: "Enter" })).toBe(true);
    expect(fireEvent.keyDown(close(2), { key: "Enter", repeat: true })).toBe(false);
  });
});

describe("going there", () => {
  it("a_row_opens_the_panel_of_the_one_it_is_about", async () => {
    await renderApp();
    await click(row("Is the icon fine?"));
    expect(panel()).toBe("kid");
    // Nothing else moves.
    expect(at()).toEqual(["Home"]);
    expect(document.querySelector(".live-body")).toBeNull();
    await click(row("Question 3?"));
    expect(panel()).toBe("a");
  });

  it("stays_in_full_size", async () => {
    await renderApp();
    await goTo("a");
    await press("Enter");
    await click(row("Is the icon fine?"));
    expect([full(), panel()]).toEqual(["a", "kid"]);
  });

  it("next_walks_through_all_panels", async () => {
    await renderApp();
    const seen: unknown[] = [];
    for (let i = 0; i < 4; i++) {
      await click(next()!);
      seen.push(panel());
    }
    expect(seen).toEqual(["kid", "a", "b", "kid"]);
    expect(at()).toEqual(["Home"]);
  });

  it("next_in_the_full_size_header_is_there_only_with_somewhere_to_go", async () => {
    await renderApp();
    await goTo("a");
    await press("Enter");
    expect(nextFull()!.textContent).toContain("3");
    await click(nextFull()!);
    expect([full(), panel()]).toEqual(["a", "kid"]);
    await update({ ...ALL[0]!, asked: [] });
    await update({ ...ALL[1]!, question: null });
    // Only what the open panel shows waits.
    expect(nextFull()).toBeNull();
    expect(next()!.disabled).toBe(true);
    await click(document.querySelector<HTMLElement>('.session-panel [aria-label="Close panel"]')!);
    expect(next()!.disabled).toBe(false);
  });

  it("command_j_goes_there_from_the_canvas_and_from_full_size", async () => {
    await renderApp();
    await press("j");
    expect(panel()).toBe("kid");
    // From the panel's own field, too.
    await press("j", document.activeElement!);
    expect(panel()).toBe("a");
    await goTo("a");
    await press("Enter");
    await press("j");
    expect([full(), panel()]).toEqual(["a", "b"]);
  });

  it("command_j_goes_there_from_inside_a_terminal", async () => {
    await renderApp();
    await goTo("a");
    await waitFor(() => expect(isLive("a")).toBe(true));
    const key = { type: "keydown", key: "j", code: "KeyJ", metaKey: true, altKey: false, ctrlKey: false, shiftKey: false };
    let verdict: unknown;
    await act(async () => void (verdict = term.key(key)));
    expect(verdict).toBe("handled");
    expect(panel()).toBe("kid");
    expect(document.activeElement!.closest(".session-panel")).not.toBeNull();
  });

  it("command_j_does_nothing_with_a_dialog_open_wherever_the_focus_is", async () => {
    await renderApp();
    await press(",");
    expect(document.querySelector(".overlay")).not.toBeNull();
    await press("j");
    await press("j", document.querySelector(".overlay button")!);
    expect(panel()).toBeNull();
  });

  it("command_j_does_nothing_with_nobody_waiting", async () => {
    await renderApp([sess("quiet")]);
    await press("j");
    expect(panel()).toBeNull();
  });

  it("nothing_jumps_by_itself_after_an_answer", async () => {
    await renderApp();
    await click(row("Question 3?"));
    vi.mocked(attach).mockClear();
    await update({ ...ALL[0]!, state: "working", asked: [q(3, { stage: "replied" })] });
    await update({ ...ALL[0]!, asked: [] });
    expect(panel()).toBe("a");
    expect(at()).toEqual(["Home"]);
    expect(attach).not.toHaveBeenCalled();
    // The oldest is next then.
    await click(next()!);
    expect(panel()).toBe("kid");
  });
});

describe("a key held down while going there", () => {
  const host = () => document.querySelector(".fullsize .term-host")!;
  const down = async (el: Element, key: string, init: KeyboardEventInit = {}) => {
    const passed = fireEvent.keyDown(el, { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, ...init });
    await settle();
    return passed;
  };
  const held = { repeat: true };
  const cmd = { metaKey: true };
  const field = () => {
    expect(document.activeElement!.matches(".session-panel textarea")).toBe(true);
    return document.activeElement!;
  };
  /** Full-size with a, and nothing typed yet. */
  const inFull = async () => {
    await renderApp();
    await goTo("a");
    await press("Enter");
    expect(full()).toBe("a");
    typed.length = 0;
  };

  it.each([
    ["a row", () => row("Which?"), "b"],
    ["Next in the list", () => next()!, "kid"],
    ["Next in the header", () => nextFull()!, "kid"],
  ])("isn't_typed_into_the_answer: %s", async (_, button, opens) => {
    await inFull();
    expect(await down(button(), "Enter")).toBe(true);
    await click(button());
    expect(panel()).toBe(opens);
    expect(await down(field(), "Enter", held)).toBe(false);
    fireEvent.keyUp(field(), { key: "Enter", code: "Enter" });
    expect(await down(field(), "Enter")).toBe(true);
  });

  it("next_goes_on_only_once", async () => {
    await inFull();
    await down(nextFull()!, "Enter");
    expect(await down(nextFull()!, "Enter", held)).toBe(false);
  });

  it("command_j_goes_on_only_once_from_outside_a_terminal", async () => {
    await renderApp();
    await down(document.body, "j", cmd);
    expect(panel()).toBe("kid");
    await down(field(), "j", { ...cmd, ...held });
    await down(field(), "j", { ...cmd, ...held });
    expect(panel()).toBe("kid");
  });

  it("command_j_goes_on_only_once_from_inside_a_terminal_and_types_nothing_after_it", async () => {
    await inFull();
    await down(host(), "j", cmd);
    expect(panel()).toBe("kid");
    await down(host(), "j", { ...cmd, ...held });
    // ⌘ came up first.
    fireEvent.keyUp(host(), { key: "Meta", code: "MetaLeft" });
    await down(host(), "j", held);
    expect(await down(field(), "j", held)).toBe(false);
    expect(panel()).toBe("kid");
    expect(typed).toEqual(["j"]);
  });

  it("the_next_real_press_counts_though_the_release_never_came", async () => {
    await inFull();
    await down(host(), "j", cmd);
    await down(host(), "j", cmd);
    expect(panel()).toBe("a");
    typed.length = 0;
    await down(host(), "x");
    await down(host(), "x", held);
    await down(host(), "j");
    await down(host(), "j", held);
    expect(typed).toEqual(["x", "x…", "j", "j…"]);
  });

  it("nothing_is_held_any_more_once_the_window_lost_the_focus", async () => {
    await inFull();
    await down(host(), "j", cmd);
    typed.length = 0;
    // The focus moving within the window is not that.
    fireEvent.blur(host());
    await down(host(), "j", held);
    expect(typed).toEqual([]);
    fireEvent.blur(window);
    await down(host(), "j", held);
    expect(typed).toEqual(["j…"]);
  });
});
