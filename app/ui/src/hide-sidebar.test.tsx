// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { getBriefSettings, listIssues, listSessions } from "./bridge";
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
const OTHER: WorkspaceInfo = { id: "b", name: "beta", folder: "/b", tidy: false };
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: { x: 0, y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
async function renderApp(sessions: SessionInfo[] = []) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, OTHER];
  const r = render(<App />);
  await waitFor(() => expect(getBriefSettings).toHaveBeenCalled());
  await act(async () => {});
  return r;
}
const hideButton = () => screen.queryByRole("button", { name: "Hide sidebar" });
const showButton = () => screen.queryByRole("button", { name: /^Show sidebar/ });
const sidebarShown = () => screen.queryByRole("navigation", { name: "Workspaces and sessions" }) !== null;
const cmd = (key: string, target: Element = document.activeElement ?? document.body) => fireEvent.keyDown(target, { key, metaKey: true });

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("hiding the sidebar", () => {
  it("a_button_hides_it_and_another_brings_it_back", async () => {
    await renderApp();
    expect(sidebarShown()).toBe(true);
    expect(showButton()).toBeNull();
    fireEvent.click(hideButton()!);
    expect(sidebarShown()).toBe(false);
    expect(hideButton()).toBeNull();
    fireEvent.click(showButton()!);
    expect(sidebarShown()).toBe(true);
    expect(showButton()).toBeNull();
  });

  it("cmd_b_does_both_but_not_in_a_dialog", async () => {
    await renderApp();
    cmd("b");
    expect(sidebarShown()).toBe(false);
    cmd("b");
    expect(sidebarShown()).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "+ workspace" }));
    cmd("b", document.querySelector(".overlay input")!);
    expect(sidebarShown()).toBe(true);
  });

  it("is_remembered", async () => {
    const first = await renderApp();
    fireEvent.click(hideButton()!);
    first.unmount();
    const second = await renderApp();
    expect(sidebarShown()).toBe(false);
    fireEvent.click(showButton()!);
    second.unmount();
    await renderApp();
    expect(sidebarShown()).toBe(true);
  });

  it("nothing_in_the_hidden_sidebar_can_take_the_focus", async () => {
    vi.mocked(listIssues).mockImplementation(async (workspace) => ({
      workspace,
      issues: [{ key: "#1", title: "Issue 1", url: "u", parent: null, subs: { done: 0, total: 1 }, updated_at: "2026-12-01T00:00:00Z" }],
    }));
    await renderApp();
    fireEvent.click(hideButton()!);
    // display: none takes all of it out of the Tab order.
    expect(getComputedStyle(document.querySelector(".sidebar")!).display).toBe("none");
    // What is left to reach has nothing of the sidebar.
    const left = screen.getAllByRole("button").concat(screen.queryAllByRole("searchbox"), screen.queryAllByRole("radio"), screen.queryAllByRole("link"));
    expect(left.filter((e) => e.closest(".sidebar"))).toEqual([]);
  });

  it("the_focus_goes_to_the_other_button_when_it_was_in_what_goes_away", async () => {
    await renderApp();
    screen.getByRole("searchbox", { name: "Search issues" }).focus();
    cmd("b");
    expect(document.activeElement).toBe(showButton());
    cmd("b");
    expect(document.activeElement).toBe(hideButton());
  });

  it("a_focus_elsewhere_stays_and_the_buttons_do_not_take_it", async () => {
    await renderApp();
    const keys = document.createElement("textarea");
    document.querySelector(".main")!.append(keys);
    keys.focus();
    expect(fireEvent.mouseDown(hideButton()!)).toBe(false);
    fireEvent.click(hideButton()!);
    expect(document.activeElement).toBe(keys);
    expect(fireEvent.mouseDown(showButton()!)).toBe(false);
    fireEvent.click(showButton()!);
    expect(document.activeElement).toBe(keys);
  });

  it("the_button_counts_who_needs_you_in_all_workspaces", async () => {
    await renderApp([sess("a", { state: "needs_you" }), sess("b", { state: "needs_you", workspace: "b" }), sess("c")]);
    fireEvent.click(hideButton()!);
    expect(showButton()!.getAttribute("aria-label")).toBe("Show sidebar, 2 need you");
    expect(showButton()!.textContent).toBe("2");
    act(() => fake.emit({ type: "state_changed", id: "a", state: "idle" } as Event));
    act(() => fake.emit({ type: "state_changed", id: "b", state: "idle" } as Event));
    expect(showButton()!.getAttribute("aria-label")).toBe("Show sidebar");
    expect(showButton()!.textContent).toBe("");
  });

  it("the_button_counts_a_question_in_plain_text", async () => {
    const question = { line: "Which?", text: "Which?", context: null };
    await renderApp([sess("a", { question }), sess("b", { state: "working", workspace: "b", question }), sess("c")]);
    fireEvent.click(hideButton()!);
    expect(showButton()!.getAttribute("aria-label")).toBe("Show sidebar, 2 need you");
    act(() => fake.emit({ type: "session_updated", session: sess("a") } as Event));
    expect(showButton()!.getAttribute("aria-label")).toBe("Show sidebar, 1 need you");
  });

  it("cmd_digits_still_switch_workspaces", async () => {
    await renderApp();
    fireEvent.click(hideButton()!);
    cmd("2");
    expect(localStorage.getItem("cthux.workspace")).toBe("b");
    expect(sidebarShown()).toBe(false);
  });

  it("a_problem_shows_in_the_strip_only_while_hidden", async () => {
    vi.mocked(listSessions).mockRejectedValueOnce("socket gone");
    render(<App />);
    await screen.findByText(/^Can't reach the session service/);
    expect(document.querySelector(".warnings")).toBeNull();
    fireEvent.click(hideButton()!);
    const strip = document.querySelector(".warnings")!;
    expect(strip.textContent).toContain("Can't reach the session service. Trying again…");
    expect(strip.textContent).toContain("rlyehd: socket gone");
    expect(strip.querySelector("button")).toBeNull();
    expect(showButton()).not.toBeNull();
  });

  it("the_search_and_the_canvas_survive_it", async () => {
    await renderApp([sess("a")]);
    fireEvent.change(screen.getByRole("searchbox", { name: "Search issues" }), { target: { value: "abc" } });
    const canvas = document.querySelector(".react-flow");
    expect(canvas).not.toBeNull();
    const asked = vi.mocked(listIssues).mock.calls.length;
    fireEvent.click(hideButton()!);
    expect(document.querySelector(".react-flow")).toBe(canvas);
    fireEvent.click(showButton()!);
    expect((screen.getByRole("searchbox", { name: "Search issues" }) as HTMLInputElement).value).toBe("abc");
    expect(vi.mocked(listIssues).mock.calls.length).toBe(asked);
    expect(document.querySelector(".react-flow")).toBe(canvas);
  });
});
