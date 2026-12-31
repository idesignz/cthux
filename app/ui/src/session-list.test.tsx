// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { attach } from "./bridge";
import type { Event, SessionInfo, WorkspaceInfo } from "./protocol";
import { SessionList } from "./SessionList";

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
const TREE = [
  sess("main", { created_at: 1, state: "working" }),
  sess("iss-1", { created_at: 2, parent: "main", state: "needs_you" }),
  sess("iss-2", { created_at: 3, parent: "main" }),
  sess("lead", { created_at: 1, workspace: "b", state: "needs_you", position: { x: 0, y: 0 } }),
];
type Props = Parameters<typeof SessionList>[0];
const show = (over: Partial<Props> = {}) => {
  const p = { workspaces: [HOME, BETA], sessions: TREE, selected: "default", session: null, onSelect: vi.fn(), onRemove: vi.fn(), onGoTo: vi.fn(), ...over };
  const r = render(<SessionList {...p} />);
  return { p, ...r, again: (o: Partial<Props>) => r.rerender(<SessionList {...p} {...o} />) };
};
async function renderApp(sessions = TREE) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  const r = render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(2));
  await act(async () => {});
  return r;
}
const rows = () => [...document.querySelectorAll<HTMLElement>(".sess")];
const row = (name: string) => rows().find((r) => r.querySelector(".sess-name")!.textContent === name)!;
/** A row's tree lines, outermost first. */
const lines = (r: HTMLElement) => [...r.querySelectorAll(".sess-line")].map((l) => l.className.replace("sess-line", "").trim());
const names = () => rows().map((r) => r.querySelector(".sess-name")!.textContent);
const wsButton = (name: string) => screen.getByText(name, { selector: ".ws-name" }).closest("button")!;
const fold = (name: string) => screen.getByRole("button", { name });

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  delete (HTMLElement.prototype as Partial<HTMLElement>).scrollIntoView;
});

describe("the session list", () => {
  it("a_parents_line_runs_past_its_childrens_children", () => {
    show({ sessions: [sess("main"), sess("a", { parent: "main" }), sess("a1", { parent: "a" }), sess("b", { parent: "main" }), sess("b1", { parent: "b" })] });
    expect(names()).toEqual(["main", "a", "a1", "b", "b1"]);
    expect(rows().map(lines)).toEqual([[], ["on branch"], ["on", "branch"], ["branch"], ["", "branch"]]);
  });

  it("children_too_deep_to_indent_share_the_last_line", () => {
    const chain = Array.from({ length: 9 }, (_, i) => sess(`n${i}`, { parent: i === 0 ? null : `n${i - 1}` }));
    show({ sessions: chain });
    expect(rows().map((r) => lines(r).length)).toEqual([0, 1, 2, 3, 4, 5, 6, 6, 6]);
    expect(rows().slice(6).map((r) => lines(r)[5])).toEqual(["on branch", "on branch", "branch"]);
  });

  it("lists_every_workspaces_sessions_as_a_tree", () => {
    const { p } = show({ session: "iss-2" });
    expect(names()).toEqual(["main", "iss-1", "iss-2", "lead"]);
    expect(rows().map(lines)).toEqual([[], ["on branch"], ["branch"], []]);
    // The name, and the state in words.
    const one = screen.getByRole("button", { name: "iss-1 needs you" });
    expect(one.title).toBe("iss-1\nShell\n/h");
    expect(rows().filter((r) => r.getAttribute("aria-current")).map((r) => r.querySelector(".sess-name")!.textContent)).toEqual(["iss-2"]);
    fireEvent.click(one);
    expect(p.onGoTo).toHaveBeenCalledWith("iss-1");
    expect(p.onSelect).not.toHaveBeenCalled();
    fireEvent.click(wsButton("beta"));
    expect(p.onSelect).toHaveBeenCalledWith("b");
  });

  it("an_open_question_reads_needs_you", () => {
    show({ sessions: [sess("asks", { question: { line: "Which?", text: "Which?", context: null } }), sess("over", { done: true, agent_cwd: "/h/sub" })] });
    expect(screen.getByRole("button", { name: "asks needs you" }).classList.contains("needs-you")).toBe(true);
    expect(row("over").classList.contains("done")).toBe(true);
    expect(row("over").title).toBe("over\nShell\n/h/sub");
  });

  it("marks_an_orchestrator_also_when_only_the_flag_changes", async () => {
    await renderApp();
    const mark = (name: string) => within(row(name)).queryByTitle("Orchestrator")?.textContent ?? null;
    expect(mark("main")).toBeNull();
    act(() => fake.emit({ type: "session_updated", session: { ...TREE[0], orchestrator: true } }));
    expect(mark("main")).toBe("◆ ");
    expect(row("main").getAttribute("aria-label")).toBe("Orchestrator main working");
    expect(mark("iss-1")).toBeNull();
    act(() => fake.emit({ type: "session_updated", session: TREE[0] }));
    expect(mark("main")).toBeNull();
    expect(row("main").getAttribute("aria-label")).toBe("main working");
  });

  it("marks_a_shell_and_follows_what_runs", async () => {
    const typed = sess("typed");
    const ended = sess("ended", { agent: "claude", orchestrator: true });
    await renderApp([typed, ended]);
    const mark = (name: string) => row(name).querySelector(".sess-shell")?.textContent ?? null;
    const runs = (session: SessionInfo, running: SessionInfo["running"]) => act(() => fake.emit({ type: "session_updated", session: { ...session, running } }));
    expect([mark("typed"), mark("ended")]).toEqual([">_", null]);
    expect([row("typed").title, row("ended").title]).toEqual(["typed\nShell\n/h", "ended\nClaude\n/h"]);
    runs(typed, "claude");
    runs(ended, "shell");
    expect([mark("typed"), mark("ended")]).toEqual([null, ">_"]);
    expect([row("typed").title, row("ended").title]).toEqual(["typed\nClaude\n/h", "ended\nShell\n/h"]);
    expect(within(row("ended")).getByTitle("Orchestrator")).toBeTruthy();
    runs(typed, "shell");
    expect(mark("typed")).toBe(">_");
  });

  it("folding_a_workspace_keeps_its_badge", () => {
    const first = show();
    fireEvent.click(fold("Sessions of Home"));
    expect(names()).toEqual(["lead"]);
    expect(wsButton("Home").querySelector(".ws-badge")!.textContent).toBe("1");
    first.unmount();
    const { again } = show();
    expect(names()).toEqual(["lead"]);
    // News unfolds nothing.
    again({ sessions: TREE.map((s) => ({ ...s, state: "needs_you" as const })), session: "main" });
    expect(names()).toEqual(["lead"]);
    fireEvent.click(fold("Sessions of Home"));
    expect(names()).toHaveLength(4);
  });

  it("folding_sessions_leaves_the_workspaces", () => {
    const first = show();
    fireEvent.click(fold("Sessions"));
    expect(names()).toEqual([]);
    expect(fold("Sessions").getAttribute("aria-expanded")).toBe("false");
    expect(wsButton("beta").querySelector(".ws-badge")!.textContent).toBe("1");
    first.unmount();
    show();
    expect(names()).toEqual([]);
    fireEvent.click(fold("Sessions"));
    expect(names()).toHaveLength(4);
  });

  it("an_empty_workspace_has_nothing_to_fold", () => {
    show({ sessions: [sess("only")] });
    expect(screen.queryByRole("button", { name: "Sessions of beta" })).toBeNull();
    expect(fold("Sessions of Home")).toBeTruthy();
  });

  it("a_press_moves_no_focus", () => {
    show();
    for (const el of [row("main"), fold("Sessions"), fold("Sessions of Home"), wsButton("beta")]) expect(fireEvent.mouseDown(el)).toBe(false);
  });

  it("the_selected_row_scrolls_into_view", () => {
    const scroll = vi.fn();
    HTMLElement.prototype.scrollIntoView = scroll;
    const { again } = show();
    expect(scroll).not.toHaveBeenCalled();
    again({ session: "iss-2" });
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(scroll).toHaveBeenCalledWith({ block: "nearest" });
    expect(scroll.mock.contexts[0]).toBe(row("iss-2"));
    again({ session: "iss-2", sessions: TREE.map((s) => ({ ...s, state: "working" as const })) });
    expect(scroll).toHaveBeenCalledTimes(1);
  });

  it("a_removed_workspace_leaves_no_fold_behind", async () => {
    await renderApp();
    fireEvent.click(fold("Sessions of beta"));
    expect(localStorage.getItem("cthux.fold.ws.b")).toBe("folded");
    act(() => fake.emit({ type: "workspace_removed", id: "b" }));
    expect(localStorage.getItem("cthux.fold.ws.b")).toBeNull();
    expect(within(screen.getByRole("navigation", { name: "Workspaces and sessions" })).queryByText("beta")).toBeNull();
  });
});

describe("a click on a session", () => {
  const node = (id: string) => document.querySelector(`.react-flow__node[data-id="${id}"] .session-node`);
  const isLive = (id: string) => document.querySelector(`.react-flow__node[data-id="${id}"] .live-body`) !== null;
  const click = async (name: string) => {
    fireEvent.click(row(name));
    await act(async () => {});
  };
  const full = () => document.querySelector(".fullsize")?.getAttribute("data-session-drop") ?? null;
  const toggleFull = async () => {
    fireEvent.keyDown(document.body, { key: "Enter", code: "Enter", metaKey: true });
    await act(async () => {});
  };
  const live = (ws: string) => JSON.parse(localStorage.getItem(`cthux.live.${ws}`) ?? "[]");
  const current = () => rows().filter((r) => r.getAttribute("aria-current")).map((r) => r.querySelector(".sess-name")!.textContent);
  const briefFor = () => screen.queryByRole("complementary", { name: "Brief" })?.querySelector("header .brief-name")?.textContent ?? null;

  it("opens_the_terminal_and_gives_it_the_keyboard", async () => {
    await renderApp();
    await click("iss-2");
    await waitFor(() => expect(isLive("iss-2")).toBe(true));
    expect(node("iss-2")!.classList.contains("selected")).toBe(true);
    expect(current()).toEqual(["iss-2"]);
    await waitFor(() => expect(termFocus).toHaveBeenCalled());
    // Again: it stays open, and gets the keyboard back.
    termFocus.mockClear();
    await click("iss-2");
    expect(isLive("iss-2")).toBe(true);
    expect(termFocus).toHaveBeenCalled();
  });

  it("switches_to_another_workspace_first", async () => {
    await renderApp();
    await click("lead");
    await waitFor(() => expect(isLive("lead")).toBe(true));
    expect(wsButton("beta").getAttribute("aria-current")).toBe("true");
    expect(current()).toEqual(["lead"]);
    expect([live("b"), live("default")]).toEqual([["lead"], []]);
    await waitFor(() => expect(termFocus).toHaveBeenCalled());
  });

  it("stays_in_full_size", async () => {
    await renderApp([...TREE, sess("other", { workspace: "b", position: { x: 300, y: 0 } })]);
    await click("iss-1");
    await toggleFull();
    expect(full()).toBe("iss-1");
    await click("main");
    expect(full()).toBe("main");
    // Without that workspace's canvas, which would attach to its open terminals for a moment.
    localStorage.setItem("cthux.live.b", JSON.stringify(["other"]));
    vi.mocked(attach).mockClear();
    await click("lead");
    expect(full()).toBe("lead");
    await waitFor(() => expect(attach).toHaveBeenCalled());
    expect(vi.mocked(attach).mock.calls.map(([id]) => id)).toEqual(["lead"]);
    expect(wsButton("beta").getAttribute("aria-current")).toBe("true");
    expect(current()).toEqual(["lead"]);
  });

  it("gives_the_one_shown_full_size_the_keyboard_back", async () => {
    await renderApp();
    await click("iss-1");
    await toggleFull();
    await waitFor(() => expect(document.querySelector(".fullsize .term-host")).not.toBeNull());
    screen.getByRole("searchbox", { name: "Search issues" }).focus();
    termFocus.mockClear();
    await click("iss-1");
    expect(full()).toBe("iss-1");
    expect(termFocus).toHaveBeenCalled();
  });

  it("takes_an_open_brief_along_but_not_to_another_workspace", async () => {
    await renderApp();
    const issue = { key: "#1", title: "Issue 1", url: "u", open: true };
    for (const session of ["main", "iss-1", "lead"]) act(() => fake.emit({ type: "brief", brief: { session, issue } }));
    fireEvent.click(within(document.querySelector<HTMLElement>('.react-flow__node[data-id="main"]')!).getByRole("button", { name: /brief/i }));
    expect(briefFor()).toBe("main");
    await click("iss-1");
    expect(briefFor()).toBe("iss-1");
    await click("lead");
    expect(briefFor()).toBeNull();
  });

  it("does_nothing_once_it_has_ended", async () => {
    await renderApp();
    const old = row("lead");
    // Both in one go: the row is still there when the click comes.
    act(() => {
      fake.emit({ type: "session_removed", id: "lead" });
      old.click();
    });
    expect(wsButton("Home").getAttribute("aria-current")).toBe("true");
    expect(current()).toEqual([]);
    expect(live("b")).toEqual([]);
    // Everything goes on.
    await click("main");
    await waitFor(() => expect(isLive("main")).toBe(true));
  });

  it("does_nothing_once_its_workspace_is_gone", async () => {
    await renderApp();
    const old = row("lead");
    act(() => {
      fake.emit({ type: "workspace_removed", id: "b" });
      old.click();
    });
    expect(wsButton("Home").getAttribute("aria-current")).toBe("true");
    expect(localStorage.getItem("cthux.workspace")).not.toBe("b");
  });
});
