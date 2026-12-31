// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { AskedBar } from "./AskedBar";
import { PanelContext } from "./panel";
import { attach, detach, dismissQuestion, termResize } from "./bridge";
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
  getBriefSettings: vi.fn(async () => ({ writer: "apple", apple_problem: null })),
  setBriefWriter: vi.fn(async () => {}),
  acceptSuggestion: vi.fn(async () => {}),
  dismissSuggestion: vi.fn(async () => {}),
  refreshBrief: vi.fn(async () => {}),
  unlinkIssue: vi.fn(async () => {}),
  dismissQuestion: vi.fn(async () => {}),
}));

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
const BETA: WorkspaceInfo = { id: "b", name: "beta", folder: "/b", tidy: false };
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: { x: 0, y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
const settle = () => act(async () => {});
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};
const nodeEl = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)!;
const full = () => document.querySelector<HTMLElement>(".fullsize")!;
const bar = (el: HTMLElement) => within(el).queryByRole("region", { name: "Open questions" });
const close = (el: HTMLElement, n: number) => within(el).getByRole("button", { name: `Answered: Question ${n}?` });
const current = () => document.querySelector(".sess[aria-current] .sess-name")?.textContent ?? null;

/** The app with the terminals of `open` on the canvas. */
async function renderApp(sessions: SessionInfo[], ...open: string[]) {
  localStorage.setItem("cthux.live.default", JSON.stringify(open));
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(attach).toHaveBeenCalledTimes(open.length));
  await settle();
}
/** Full-size with `id`, whose terminal is open. */
async function goFull(id: string) {
  await click([...document.querySelectorAll<HTMLElement>(".sess")].find((e) => e.querySelector(".sess-name")?.textContent === id)!);
  fireEvent.keyDown(document.body, { key: "Enter", metaKey: true });
  await settle();
  expect(full().dataset.sessionDrop).toBe(id);
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(() => {
  // No key is held into the next test.
  fireEvent.blur(window);
  cleanup();
  vi.restoreAllMocks();
});

describe("what the bar shows", () => {
  const show = (session: SessionInfo, ...others: SessionInfo[]) => {
    const open = vi.fn();
    render(
      <PanelContext value={{ open, answer: vi.fn() }}>
        <AskedBar session={session} sessions={[...others, session]} focusTerminal={() => {}} />
      </PanelContext>,
    );
    return { open, rows: () => screen.queryAllByRole("listitem").map((r) => r.textContent) };
  };

  it("its_own_questions_by_number_but_not_one_still_being_written", () => {
    const { rows } = show(sess("a", { asked: [q(1, { stage: "replied" }), q(3), q(4, { stage: "writing" })] }));
    expect(rows()).toEqual(["1Question 1?replied✓", "3Question 3?✓"]);
    expect(screen.getAllByRole("listitem").map((r) => r.classList.contains("dim"))).toEqual([true, false]);
  });

  it("below_them_those_about_it_by_who_asked_without_a_tick", () => {
    const { open, rows } = show(
      sess("kid", { asked: [q(9)] }),
      sess("late", { asked: [q(8, { about: "kid" })] }),
      sess("l92", { name: "lead-92", asked: [q(2, { about: "kid" }), q(3, { about: "other" }), q(4, { about: "kid", stage: "writing" }), q(5, { about: "kid", stage: "replied" })] }),
    );
    expect(rows()).toEqual(["9Question 9?✓", "2Question 2?asked by lead-92", "5Question 5?asked by lead-92replied", "8Question 8?asked by late"]);
    expect(screen.getAllByRole("button", { name: /^Answered/ })).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: /Question 2.*asked by lead-92/ }));
    fireEvent.click(screen.getByRole("button", { name: /^9/ }), { detail: 1 });
    // Its own panel holds both.
    expect(open.mock.calls).toEqual([["kid", true], ["kid", false]]);
  });

  it("its_question_about_another_one_opens_that_one's_panel_while_it_is_there", () => {
    const { open } = show(sess("lead", { asked: [q(1, { about: "kid" }), q(2, { about: "gone", steps: ["Open it"] })] }), sess("kid"));
    fireEvent.click(screen.getByRole("button", { name: /^1/ }));
    fireEvent.click(screen.getByRole("button", { name: "Try it: Question 2?" }));
    expect(open.mock.calls).toEqual([["kid", true], ["lead", true]]);
  });

  it("nothing_without_a_registered_question_to_show", () => {
    const { rows } = show(sess("a", { state: "needs_you", dialog: 2, question: { line: "Which?", text: "Which?", context: null }, asked: [q(1, { stage: "writing" })] }), sess("b", { asked: [q(2)] }));
    expect(rows()).toEqual([]);
    expect(screen.queryByRole("region")).toBeNull();
  });
});

describe("the tick", () => {
  it("closes_the_question_and_keeps_the_row_if_that_fails", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await renderApp([sess("a", { asked: [q(1), q(2)] })], "a");
    vi.mocked(dismissQuestion).mockRejectedValueOnce("gone");
    await click(close(nodeEl("a"), 2));
    expect(vi.mocked(dismissQuestion).mock.calls).toEqual([["a", 2]]);
    expect(warn).toHaveBeenCalledWith("cthux: dismiss_question:", "gone");
    expect(close(nodeEl("a"), 2)).toBeTruthy();
  });

  it("a_key_held_down_does_nothing_more_wherever_the_focus_goes", async () => {
    const a = sess("a", { asked: [q(1), q(2)] });
    await renderApp([a], "a");
    const key = (el: Element, repeat: boolean) => fireEvent.keyDown(el, { key: "Enter", repeat });
    expect(key(close(nodeEl("a"), 1), false)).toBe(true);
    expect(key(close(nodeEl("a"), 2), true)).toBe(false);
    await update({ ...a, asked: [] });
    // Its repeats would be typed into the terminal.
    const host = nodeEl("a").querySelector(".term-host")!;
    const typed = vi.fn();
    host.addEventListener("keydown", typed);
    expect(key(host, true)).toBe(false);
    expect(typed).not.toHaveBeenCalled();
    fireEvent.keyUp(host, { key: "Enter" });
    expect(key(host, true)).toBe(true);
    expect(typed).toHaveBeenCalledTimes(1);
  });

  it("another_key_coming_up_doesn't_let_the_held_one_through", async () => {
    const a = sess("a", { asked: [q(1), q(2)] });
    await renderApp([a], "a");
    // Tab is still down when Enter goes down.
    fireEvent.keyDown(close(nodeEl("a"), 1), { key: "Enter" });
    fireEvent.keyUp(close(nodeEl("a"), 1), { key: "Tab" });
    expect(fireEvent.keyDown(close(nodeEl("a"), 2), { key: "Enter", repeat: true })).toBe(false);
    const host = nodeEl("a").querySelector(".term-host")!;
    expect(fireEvent.keyDown(host, { key: "Enter", repeat: true })).toBe(false);
  });

  it("a_key_already_down_when_the_focus_arrives_does_nothing", async () => {
    await renderApp([sess("a", { asked: [q(1)] })], "a");
    expect(fireEvent.keyDown(close(nodeEl("a"), 1), { key: "Enter", repeat: true })).toBe(false);
  });
});

describe("the terminal below", () => {
  const a = sess("a");
  const lead = sess("lead", { workspace: "b" });
  const comesAndGoes = async (where: () => HTMLElement) => {
    expect(bar(where())).toBeNull();
    const host = where().querySelector(".term-host");
    vi.mocked(attach).mockClear();
    vi.mocked(detach).mockClear();
    vi.mocked(termResize).mockClear();
    await update({ ...a, asked: [q(1)] });
    expect(bar(where())!.nextElementSibling!.contains(host)).toBe(true);
    await update(a);
    expect(bar(where())).toBeNull();
    // Another session's news alone.
    await update({ ...lead, asked: [q(2, { about: "a" })] });
    expect(bar(where())!.textContent).toContain("asked by lead");
    await update({ ...lead, name: "boss", asked: [q(2, { about: "a" })] });
    expect(bar(where())!.textContent).toContain("asked by boss");
    await update(lead);
    expect(bar(where())).toBeNull();
    expect(where().querySelector(".term-host")).toBe(host);
    expect(attach).not.toHaveBeenCalled();
    expect(detach).not.toHaveBeenCalled();
    expect(termResize).not.toHaveBeenCalled();
  };

  it("stays_mounted_on_the_canvas", async () => {
    await renderApp([a, lead], "a");
    await comesAndGoes(() => nodeEl("a"));
  });

  it("stays_mounted_in_full_size", async () => {
    await renderApp([a, lead], "a");
    await goFull("a");
    await comesAndGoes(full);
  });

  it("a_card_has_no_bar", async () => {
    await renderApp([sess("a", { asked: [q(1)] })]);
    expect(bar(nodeEl("a"))).toBeNull();
  });
});

describe("answering from the bar", () => {
  const kid = sess("kid");
  const lead = sess("lead", { workspace: "b", asked: [q(1, { about: "kid" })] });
  const panel = () => document.querySelector(".session-panel")?.getAttribute("aria-label") ?? null;

  it("opens_the_panel_of_this_session_also_for_one_that_another_asks", async () => {
    await renderApp([kid, lead], "kid");
    await click(within(nodeEl("kid")).getByRole("button", { name: /asked by lead/ }));
    expect(panel()).toBe("Panel of kid");
    expect(nodeEl("kid").querySelector(".live-body")).not.toBeNull();
    // It went to no other terminal, nor workspace.
    expect(attach).toHaveBeenCalledTimes(1);
  });

  it("stays_in_full_size", async () => {
    await renderApp([kid, lead], "kid");
    await goFull("kid");
    await click(within(full()).getByRole("button", { name: /asked by lead/ }));
    expect(full().dataset.sessionDrop).toBe("kid");
    expect(panel()).toBe("Panel of kid");
  });

  it("a_held_key_never_reaches_the_answer", async () => {
    await renderApp([kid, lead], "kid");
    await goFull("kid");
    const by = within(full()).getByRole("button", { name: /asked by lead/ });
    expect(fireEvent.keyDown(by, { key: "Enter" })).toBe(true);
    await click(by);
    const field = document.activeElement!;
    expect(field.matches(".session-panel textarea")).toBe(true);
    expect(fireEvent.keyDown(field, { key: "Enter", repeat: true })).toBe(false);
    fireEvent.keyUp(field, { key: "Enter" });
    expect(fireEvent.keyDown(field, { key: "Enter" })).toBe(true);
  });
});

describe("the focus", () => {
  const a = sess("a", { asked: [q(1), q(2)] });
  const b = sess("b", { position: { x: 900, y: 0 }, asked: [q(3)] });

  it("a_press_leaves_it_and_the_selection_alone", async () => {
    await renderApp([a, b, sess("lead", { asked: [q(4, { about: "b" })], position: { x: 1800, y: 0 } })], "a", "b");
    fireEvent.mouseDown(nodeEl("a").querySelector(".live-body")!);
    await settle();
    expect(current()).toBe("a");
    termFocus.mockClear();
    const it = bar(nodeEl("b"))!;
    for (const el of [it, ...it.querySelectorAll("span, button")]) expect(fireEvent.mouseDown(el)).toBe(false);
    await click(close(nodeEl("b"), 3));
    await update({ ...b, asked: [] });
    expect(current()).toBe("a");
    expect(termFocus).not.toHaveBeenCalled();
  });

  it("goes_from_a_tick_to_the_next_and_from_the_last_to_this_terminal", async () => {
    await renderApp([a, b], "a", "b");
    fireEvent.mouseDown(nodeEl("b").querySelector(".live-body")!);
    await settle();
    termFocus.mockClear();
    close(nodeEl("a"), 1).focus();
    await update({ ...a, asked: [q(2)] });
    expect(document.activeElement).toBe(close(nodeEl("a"), 2));
    expect(termFocus).not.toHaveBeenCalled();
    await update({ ...a, asked: [] });
    expect(termFocus).toHaveBeenCalled();
    expect(current()).toBe("a");
  });

  it("goes_to_the_terminal_that_was_in_use_already", async () => {
    await renderApp([a, b], "a", "b");
    fireEvent.mouseDown(nodeEl("a").querySelector(".live-body")!);
    await settle();
    termFocus.mockClear();
    close(nodeEl("a"), 2).focus();
    await update({ ...a, asked: [] });
    expect(termFocus).toHaveBeenCalledTimes(1);
  });

  it("goes_to_the_terminal_in_full_size_too", async () => {
    await renderApp([a, b], "a");
    await goFull("a");
    termFocus.mockClear();
    close(full(), 2).focus();
    // One about this session is left, which has no tick.
    await update({ ...b, asked: [q(3, { about: "a" })] });
    expect(termFocus).not.toHaveBeenCalled();
    await update({ ...a, asked: [] });
    expect(bar(full())).not.toBeNull();
    expect(termFocus).toHaveBeenCalledTimes(1);
  });

  it("is_moved_by_nothing_else", async () => {
    await renderApp([a, b], "a");
    await goFull("a");
    termFocus.mockClear();
    const search = screen.getByRole("searchbox", { name: "Search issues" });
    close(full(), 1).focus();
    search.focus();
    await update({ ...a, asked: [] });
    expect(document.activeElement).toBe(search);
    // From the button of one that is about it: that has no tick.
    await update({ ...b, asked: [q(3, { about: "a" })] });
    within(full()).getByRole("button", { name: /asked by b/ }).focus();
    await update({ ...b, asked: [] });
    expect(termFocus).not.toHaveBeenCalled();
  });
});

describe("the wheel over the bar", () => {
  const wheel = (el: Element, timeStamp: number) => {
    const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: 10 });
    Object.defineProperty(e, "timeStamp", { value: timeStamp });
    act(() => void el.dispatchEvent(e));
    return e.defaultPrevented;
  };

  it("scrolls_it_only_where_the_terminal_is_in_use_and_not_during_the_canvas's_scroll", async () => {
    await renderApp([sess("a", { asked: [q(1)] }), sess("b", { asked: [q(2)], position: { x: 900, y: 0 } })], "a", "b");
    fireEvent.mouseDown(nodeEl("a").querySelector(".live-body")!);
    await settle();
    // Prevented: the canvas took it.
    expect(wheel(bar(nodeEl("a"))!, 1e6)).toBe(false);
    expect(wheel(bar(nodeEl("b"))!, 2e6)).toBe(true);
    expect(wheel(bar(nodeEl("a"))!, 2e6 + 100)).toBe(true);
  });
});
