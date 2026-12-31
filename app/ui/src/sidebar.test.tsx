// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { getBriefSettings, listIssues, removeWorkspace, termInput } from "./bridge";
import { hasUnsent, markInput } from "./unsent";
import type { Briefs } from "./briefs";
import { normalizeBrief, type Event, type BriefSettings, type IssueInfo, type IssueList, type SessionInfo, type WorkspaceInfo } from "./protocol";
import { WorkspaceSidebar } from "./WorkspaceSidebar";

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
const list = vi.mocked(listIssues);

const WS_A: WorkspaceInfo = { id: "a", name: "alpha", folder: "/a", tidy: false };
const WS_B: WorkspaceInfo = { id: "b", name: "beta", folder: "/b", tidy: false };
const iss = (n: number, p: Partial<IssueInfo> = {}): IssueInfo => ({
  key: `#${n}`, title: `Issue ${n}`, url: `https://x/${n}`, parent: null, subs: null, updated_at: "2026-12-01T00:00:00Z", ...p,
});
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "claude", cwd: "/a", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "a",
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
const answer = (workspace: string, issues: IssueInfo[], p: Partial<IssueList> = {}): IssueList => ({ workspace, issues, ...p });

const SETTINGS: BriefSettings = { writer: "apple", apple_problem: null };
type Over = Partial<Parameters<typeof WorkspaceSidebar>[0]>;
const props = (over: Over = {}) => {
  const base = {
  workspaces: [WS_A, WS_B],
  sessions: [] as SessionInfo[],
  selected: "a" as string | null,
  session: null as string | null,
  status: null,
  briefs: new Map() as Briefs,
  waiting: [],
  waitingKnown: true,
  switches: [],
  hasNext: false,
  onNext: vi.fn(),
  onSelect: vi.fn(),
  onAdd: vi.fn(),
  onRemove: vi.fn<(id: string) => void>(),
  onGoTo: vi.fn<(id: string) => void>(),
  onShowSession: vi.fn<(id: string) => void>(),
  onIssuePress: vi.fn<(e: PointerEvent, issue: IssueInfo) => void>(),
  onSettings: vi.fn(),
  onIssueSource: vi.fn<(workspace: string) => void>(),
  linearAt: 0,
  version: null,
  newVersion: null,
  onUpdate: vi.fn(),
  onHide: vi.fn(),
  };
  return { ...base, ...over } as typeof base;
};
const flush = () => act(async () => {});
const show = async (over: Over = {}) => {
  const p = props(over);
  const r = render(<WorkspaceSidebar {...p} />);
  await flush();
  return { p, r, again: (o: Over = {}) => r.rerender(<WorkspaceSidebar {...p} {...o} />) };
};

beforeEach(() => {
  localStorage.clear();
  list.mockReset();
  list.mockImplementation(async (w) => answer(w, []));
  vi.mocked(getBriefSettings).mockReset();
  vi.mocked(getBriefSettings).mockImplementation(async () => SETTINGS);
  vi.mocked(termInput).mockClear();
  termFocus.mockClear();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "visible" });
});

const LIST = [iss(799, { parent: "#811" }), iss(836, { subs: { done: 2, total: 11 } }), iss(811, { subs: { done: 8, total: 12 } }), iss(745, { title: "Data protection" })];

describe("the issue list", () => {
  it("lists_folds_and_searches", async () => {
    list.mockImplementation(async (w) => answer(w, LIST));
    await show();
    expect(screen.getByText("4 open")).toBeTruthy();
    expect(screen.getByText("8/12")).toBeTruthy();
    // Folded at first.
    expect(screen.queryByText("Issue 799")).toBeNull();
    const fold = screen.getByRole("button", { name: /Sub-issues of #811/ });
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(fold);
    expect(screen.getByText("Issue 799")).toBeTruthy();
    expect(fold.getAttribute("aria-expanded")).toBe("true");
    expect(localStorage.getItem("cthux.issues.open.a")).toBe('["#811"]');
    // The full title and the hint are in the row's tooltip; the number is its own element.
    const row = screen.getByText("Data protection").closest("li")!;
    expect(row.title).toBe("Data protection\nDrag onto a session to start it there.");
    // Search: by number (with or without #) and by title.
    const q = screen.getByRole("searchbox", { name: "Search issues" });
    fireEvent.change(q, { target: { value: "#74" } });
    expect(screen.getByText("Data protection")).toBeTruthy();
    expect(screen.queryByText("Issue 836")).toBeNull();
    fireEvent.change(q, { target: { value: "nothing like it" } });
    expect(screen.getByText("No match.")).toBeTruthy();
    fireEvent.keyDown(q, { key: "Escape" });
    expect((q as HTMLInputElement).value).toBe("");
    expect(screen.getByText("Issue 836")).toBeTruthy();
  });

  it("shows_loading_empty_and_the_count", async () => {
    let done = (_l: IssueList) => {};
    list.mockImplementationOnce(() => new Promise((r) => (done = r)));
    await show();
    expect(screen.getByText("Loading issues…")).toBeTruthy();
    await act(async () => done(answer("a", [])));
    expect(screen.getByText("No open issues.")).toBeTruthy();
    list.mockResolvedValueOnce(answer("a", [iss(1)], { more: true }));
    fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
    await flush();
    expect(screen.getByText("1+ open")).toBeTruthy();
  });

  it("a_problem_keeps_the_last_list", async () => {
    list.mockResolvedValueOnce(answer("a", [iss(745)]));
    await show();
    expect(screen.getByText("Issue 745")).toBeTruthy();
    list.mockResolvedValueOnce(answer("a", [], { problem: "failed" }));
    fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
    await flush();
    expect(screen.getByText("Issue 745")).toBeTruthy();
    expect(screen.getByText(/^Couldn't load issues\. Showing the list from \d\d:\d\d\.$/)).toBeTruthy();
    // A rejected call counts as a failure.
    list.mockRejectedValueOnce("boom");
    vi.spyOn(console, "warn").mockImplementation(() => {});
    fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
    await flush();
    expect(screen.getByText("Issue 745")).toBeTruthy();
    // And a later good answer clears the line.
    list.mockResolvedValueOnce(answer("a", [iss(745)]));
    fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
    await flush();
    expect(screen.queryByText(/Couldn't load/)).toBeNull();
  });

  it("a_problem_without_a_list_says_what_to_do", async () => {
    list.mockResolvedValueOnce(answer("a", [], { problem: "no_tool" }));
    await show();
    expect(screen.getByText("Install the GitHub CLI (gh) to see issues and pull requests.")).toBeTruthy();
    expect(screen.queryByText("No open issues.")).toBeNull();
  });

  it("reloads_every_two_minutes_only_while_visible", async () => {
    vi.useFakeTimers();
    let state: DocumentVisibilityState = "visible";
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
    render(<WorkspaceSidebar {...props()} />);
    await act(async () => {});
    expect(list).toHaveBeenCalledTimes(1);
    await act(async () => void vi.advanceTimersByTime(120_000));
    expect(list).toHaveBeenCalledTimes(2);
    state = "hidden";
    await act(async () => void vi.advanceTimersByTime(600_000));
    expect(list).toHaveBeenCalledTimes(2);
    // Visible again after more than two minutes: at once.
    state = "visible";
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(list).toHaveBeenCalledTimes(3);
    // Visible after less than two minutes: not again.
    state = "hidden";
    await act(async () => void vi.advanceTimersByTime(30_000));
    state = "visible";
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(list).toHaveBeenCalledTimes(3);
  });

  it("one_request_per_workspace_at_a_time", async () => {
    let done = (_l: IssueList) => {};
    list.mockImplementationOnce(() => new Promise((r) => (done = r)));
    await show();
    const reload = screen.getByRole("button", { name: "Refresh issues" }) as HTMLButtonElement;
    expect(reload.disabled).toBe(true);
    expect(reload.getAttribute("aria-busy")).toBe("true");
    fireEvent.click(reload);
    expect(list).toHaveBeenCalledTimes(1);
    await act(async () => done(answer("a", [iss(1)])));
    expect(reload.disabled).toBe(false);
    expect(reload.getAttribute("aria-busy")).not.toBe("true");
  });

  it("a_late_answer_does_not_replace_another_workspaces_list", async () => {
    let doneA = (_l: IssueList) => {};
    list.mockImplementationOnce(() => new Promise((r) => (doneA = r)));
    list.mockImplementationOnce(async () => answer("b", [iss(2, { title: "Beta thing" })]));
    const { again } = await show();
    again({ selected: "b" });
    await flush();
    expect(screen.getByText("Beta thing")).toBeTruthy();
    await act(async () => doneA(answer("a", [iss(1, { title: "Alpha thing" })])));
    expect(screen.getByText("Beta thing")).toBeTruthy();
    expect(screen.queryByText("Alpha thing")).toBeNull();
    // Back to alpha: its own answer is there at once, while it reloads.
    list.mockImplementationOnce(() => new Promise(() => {}));
    again({ selected: "a" });
    expect(screen.getByText("Alpha thing")).toBeTruthy();
    expect(screen.queryByText("Beta thing")).toBeNull();
  });

  describe("from Linear", () => {
    const linear: WorkspaceInfo = { ...WS_A, issues: { tracker: "linear", team: { id: "t1", key: "SHOP", name: "Webshop" } } };
    const cart: IssueInfo = { key: "SHOP-754", title: "Cart", url: "u", updated_at: "", mine: true };

    it("says_where_the_issues_come_from", async () => {
      const { p, again } = await show();
      fireEvent.click(screen.getByRole("button", { name: "Issues from GitHub" }));
      expect(p.onIssueSource).toHaveBeenCalledWith("a");
      again({ workspaces: [linear, WS_B] });
      expect(screen.getByRole("button", { name: "Issues from Linear SHOP" }).textContent).toBe("Linear SHOP");
      await flush();
    });

    it("shows_the_key_as_it_is_and_marks_yours", async () => {
      list.mockImplementation(async (w) => answer(w, [cart, { ...cart, key: "SHOP-1", title: "Other", mine: false }]));
      await show({ workspaces: [linear] });
      const row = screen.getByText("Cart").closest("li")!;
      expect(row.querySelector(".issue-num")!.textContent).toBe("SHOP-754");
      expect(within(row).getByRole("img", { name: "Assigned to you" })).toBeTruthy();
      expect(screen.getAllByRole("img", { name: "Assigned to you" })).toHaveLength(1);
    });

    it("shows_the_status_below_the_key", async () => {
      list.mockImplementation(async (w) => answer(w, [{ ...cart, status: "Ready for QA" }, { ...cart, key: "SHOP-1", title: "Other" }]));
      await show({ workspaces: [linear] });
      const status = screen.getByText("Ready for QA");
      expect(status.title).toBe("Ready for QA");
      expect(status.previousElementSibling!.textContent).toBe("SHOP-754");
      expect(screen.getByText("Other").closest("li")!.querySelector(".issue-status")).toBeNull();
    });

    it("a_problem_has_a_way_out", async () => {
      list.mockImplementation(async (w) => answer(w, [], { problem: "no_project" }));
      const { p, again } = await show();
      fireEvent.click(screen.getByRole("button", { name: "Use Linear…" }));
      expect(p.onIssueSource).toHaveBeenCalledTimes(1);
      for (const [problem, button] of [["signed_out", "Open settings"], ["key_refused", "Open settings"], ["team_gone", "Choose a team…"]] as const) {
        list.mockImplementation(async (w) => answer(w, [], { problem }));
        again({ workspaces: [linear], linearAt: Math.random() });
        await flush();
        fireEvent.click(screen.getByRole("button", { name: button }));
      }
      expect(p.onSettings).toHaveBeenCalledTimes(2);
      expect(p.onIssueSource).toHaveBeenCalledTimes(2);
    });

    it("a_refused_key_keeps_the_last_list", async () => {
      list.mockImplementationOnce(async (w) => answer(w, [cart]));
      await show({ workspaces: [linear] });
      list.mockImplementationOnce(async (w) => answer(w, [], { problem: "key_refused" }));
      fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
      await flush();
      expect(screen.getByText("Cart")).toBeTruthy();
      expect(screen.getByText("Linear doesn't accept the key any more. Enter a new one in Settings.")).toBeTruthy();
    });

    it("only_a_click_asks_for_the_key_again", async () => {
      await show({ workspaces: [linear] });
      expect(list).toHaveBeenLastCalledWith("a", false);
      fireEvent.click(screen.getByRole("button", { name: "Refresh issues" }));
      expect(list).toHaveBeenLastCalledWith("a", true);
      await flush();
    });

    it("a_late_answer_of_the_old_source_isnt_shown", async () => {
      let done = (_l: IssueList) => {};
      list.mockImplementationOnce(() => new Promise((r) => (done = r)));
      const { again } = await show();
      list.mockImplementationOnce(async (w) => answer(w, [cart]));
      again({ workspaces: [linear] });
      await flush();
      expect(screen.getByText("Cart")).toBeTruthy();
      await act(async () => done(answer("a", [iss(1)])));
      expect(screen.queryByText("Issue 1")).toBeNull();
      expect(screen.getByText("Cart")).toBeTruthy();
    });

    it("loads_again_once_the_key_has_changed", async () => {
      const { again } = await show({ workspaces: [linear] });
      expect(list).toHaveBeenCalledTimes(1);
      again({ workspaces: [linear], linearAt: 1 });
      await flush();
      expect(list).toHaveBeenCalledTimes(2);
      // GitHub has nothing to do with it.
      again({ workspaces: [WS_A], linearAt: 1 });
      await flush();
      again({ workspaces: [WS_A], linearAt: 2 });
      await flush();
      expect(list).toHaveBeenCalledTimes(3);
    });
  });

  it("in_session_opens_its_brief", async () => {
    list.mockImplementation(async (w) => answer(w, [iss(745)]));
    const ref = { key: "#745", title: "Data protection", url: "u", open: true };
    const briefs: Briefs = new Map([
      ["s1", normalizeBrief({ session: "s1", issue: ref })],
      ["s2", normalizeBrief({ session: "s2", issue: ref })],
      // The same number in another project's session doesn't count.
      ["s3", normalizeBrief({ session: "s3", issue: ref })],
    ]);
    const { p } = await show({ briefs, sessions: [sess("s1", { name: "landing" }), sess("s2", { name: "orders" }), sess("s3", { name: "other", workspace: "b" })] });
    const row = screen.getByText("Issue 745").closest("li")!;
    expect(within(row).queryByRole("button", { name: "in other" })).toBeNull();
    fireEvent.click(within(row).getByRole("button", { name: "in orders" }));
    expect(p.onShowSession).toHaveBeenCalledWith("s2");
    expect(row.textContent).toContain("in landing, orders");
  });

  it("a_press_on_a_row_starts_a_drag_but_not_on_its_buttons", async () => {
    list.mockImplementation(async (w) => answer(w, [iss(745, { title: "T" }), iss(811, { subs: { done: 1, total: 2 } }), iss(812, { parent: "#811" })]));
    const { p } = await show();
    fireEvent.pointerDown(screen.getByText("T"));
    expect(p.onIssuePress).toHaveBeenCalledTimes(1);
    expect(p.onIssuePress.mock.calls[0]![1].key).toBe("#745");
    fireEvent.pointerDown(screen.getByRole("button", { name: /Sub-issues of #811/ }));
    expect(p.onIssuePress).toHaveBeenCalledTimes(1);
  });

  it("a_session_event_renders_no_row_again", async () => {
    let reads = 0;
    const counted = iss(745);
    const title = counted.title;
    Object.defineProperty(counted, "title", { get: () => (reads++, title) });
    list.mockImplementation(async (w) => answer(w, [counted, iss(746)]));
    const sessions = [sess("s1", { name: "landing" })];
    const { again } = await show({ sessions });
    expect(reads).toBeGreaterThan(0);
    const before = reads;
    // A session's activity changes: a new session object, the same ids and names.
    again({ sessions: [sess("s1", { name: "landing", activity: "running tests" })] });
    expect(reads).toBe(before);
    // Its name changes: the rows it works on show it.
    const briefs: Briefs = new Map([["s1", normalizeBrief({ session: "s1", issue: { key: "#745", title: "t", url: "u", open: true } })]]);
    again({ briefs, sessions: [sess("s1", { name: "landing" })] });
    expect(reads).toBeGreaterThan(before);
    expect(screen.getByRole("button", { name: "in landing" })).toBeTruthy();
    const withBrief = reads;
    again({ briefs, sessions: [sess("s1", { name: "landing", activity: "other" })] });
    expect(reads).toBe(withBrief);
  });

  it("folding_keeps_the_focus_on_the_heading", async () => {
    await show();
    const heading = () => screen.getByRole("button", { name: "Issues" });
    heading().focus();
    fireEvent.click(heading());
    expect(heading().getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(heading());
    fireEvent.click(heading());
    expect(document.activeElement).toBe(heading());
  });

  it("the_list_claims_no_more_room_than_its_rows_need", async () => {
    list.mockImplementation(async (w) => answer(w, [iss(1), iss(2)]));
    await show();
    const section = () => screen.getByRole("region", { name: "Issues" });
    expect(section().style.getPropertyValue("--rows")).toBe("2");
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "nothing" } });
    // One line for "No match."
    expect(section().style.getPropertyValue("--rows")).toBe("1");
  });

  it("folded_issues_load_nothing", async () => {
    vi.useFakeTimers();
    localStorage.setItem("cthux.fold.issues", "folded");
    list.mockImplementation(async (w) => answer(w, [iss(745)]));
    const r = render(<WorkspaceSidebar {...props()} />);
    const go = async (ms: number) => act(async () => void vi.advanceTimersByTime(ms));
    const fold = () => fireEvent.click(screen.getByRole("button", { name: "Issues" }));
    await go(0);
    r.rerender(<WorkspaceSidebar {...props({ selected: "b" })} />);
    await go(600_000);
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(list).not.toHaveBeenCalled();
    expect(screen.queryByRole("searchbox")).toBeNull();
    fold();
    await go(0);
    expect(list.mock.calls).toEqual([["b", false]]);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "745" } });
    // Folded and back within two minutes: as it was.
    fold();
    expect(screen.queryByText("Issue 745")).toBeNull();
    expect(localStorage.getItem("cthux.fold.issues")).toBe("folded");
    await go(60_000);
    fold();
    await go(0);
    expect(screen.getByText("Issue 745")).toBeTruthy();
    expect((screen.getByRole("searchbox") as HTMLInputElement).value).toBe("745");
    expect(list).toHaveBeenCalledTimes(1);
    // After more than two: as it was, and refreshed.
    fold();
    await go(180_000);
    fold();
    expect(screen.getByText("Issue 745")).toBeTruthy();
    await go(0);
    expect(list).toHaveBeenCalledTimes(2);
  });
});

describe("removing a workspace", () => {
  const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };
  const WS_C: WorkspaceInfo = { id: "c", name: "gamma", folder: "/c", tidy: false };
  const remove = vi.mocked(removeWorkspace);
  const shown = () => document.querySelector(".ws[aria-current]")?.querySelector(".ws-name")?.textContent;
  const names = () => [...document.querySelectorAll(".ws-name")].map((n) => n.textContent);
  const gone = (id: string) => act(() => fake.emit({ type: "workspace_removed", id }));
  async function renderApp(open: string, sessions: SessionInfo[] = []) {
    remove.mockReset();
    remove.mockResolvedValue(undefined);
    localStorage.setItem("cthux.workspace", open);
    fake.sessions = sessions.map((s) => ({ ...s, agent: "shell" }));
    fake.workspaces = [HOME, WS_A, WS_B, WS_C];
    render(<App />);
    await waitFor(() => expect(names()).toEqual(["Home", "alpha", "beta", "gamma"]));
    await flush();
  }
  const ask = () => {
    fireEvent.click(screen.getByRole("button", { name: "Remove…" }));
    return screen.getByRole("dialog");
  };
  const press = async (name: string) => {
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name }));
    await flush();
  };

  it("is_offered_on_the_selected_one_and_never_on_home", async () => {
    const { p, again } = await show({ workspaces: [HOME, WS_A], selected: "a" });
    const button = screen.getByRole("button", { name: "Remove…" });
    expect(button.closest("li")!.textContent).toContain("alpha");
    fireEvent.click(button);
    expect(p.onRemove).toHaveBeenCalledWith("a");
    expect(p.onSelect).not.toHaveBeenCalled();
    again({ selected: "default" });
    expect(screen.queryByRole("button", { name: "Remove…" })).toBeNull();
  });

  it("the_dialog_says_what_ends", async () => {
    await renderApp("a", [sess("one", { state: "working" }), sess("two", { state: "needs_you" }), sess("three"), sess("asks", { state: "working", question: { line: "Which one?", text: "Which one?", context: null } }), sess("far", { workspace: "b", state: "working" })]);
    const dialog = ask();
    expect(dialog.textContent).toContain("Remove alpha? This ends 4 sessions.");
    expect(dialog.textContent).toContain("Need you: two, asks");
    expect(dialog.textContent).toContain("Working: one");
    expect(dialog.textContent).not.toContain("three");
    expect(dialog.textContent).not.toContain("far");
    // It follows what happens meanwhile.
    act(() => fake.emit({ type: "session_removed", id: "one" }));
    act(() => fake.emit({ type: "session_removed", id: "two" }));
    act(() => fake.emit({ type: "session_removed", id: "asks" }));
    expect(dialog.textContent).toContain("This ends 1 session.");
    expect(dialog.textContent).not.toMatch(/Need you|Working/);
    act(() => fake.emit({ type: "session_removed", id: "three" }));
    expect(dialog.textContent).toContain("It has no running sessions.");
  });

  it("cancel_has_the_focus_and_ends_nothing", async () => {
    await renderApp("a", [sess("one")]);
    ask();
    const cancel = screen.getByRole("button", { name: "Cancel" });
    expect(document.activeElement).toBe(cancel);
    fireEvent.keyDown(cancel, { key: "Enter" });
    fireEvent.keyUp(cancel, { key: "Enter" });
    expect(screen.queryByRole("dialog")).toBeNull();
    ask();
    fireEvent.keyDown(screen.getByRole("button", { name: "Cancel" }), { key: "Escape" });
    fireEvent.keyUp(screen.getByRole("button", { name: "Cancel" }), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(remove).not.toHaveBeenCalled();
    expect(shown()).toBe("alpha");
  });

  it("shows_the_next_one_whichever_comes_first", async () => {
    await renderApp("a");
    localStorage.setItem("cthux.live.a", "[]");
    // The event before the answer.
    let answer = () => {};
    remove.mockImplementation(() => new Promise<void>((done) => (answer = done)));
    ask();
    await press("Remove");
    expect(remove).toHaveBeenCalledWith("a");
    // Under way: a second press does nothing, and it can't be closed.
    await press("Remove");
    await press("Cancel");
    expect(remove).toHaveBeenCalledTimes(1);
    gone("a");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect([shown(), names()]).toEqual(["beta", ["Home", "beta", "gamma"]]);
    await act(async () => answer());
    expect([shown(), names()]).toEqual(["beta", ["Home", "beta", "gamma"]]);
    expect(localStorage.getItem("cthux.live.a")).toBeNull();
    // The answer before the event; the last one in the list.
    fireEvent.click(screen.getByText("gamma"));
    remove.mockResolvedValue(undefined);
    ask();
    await press("Remove");
    expect([shown(), names()]).toEqual(["beta", ["Home", "beta"]]);
    gone("c");
    expect([shown(), names()]).toEqual(["beta", ["Home", "beta"]]);
    expect(localStorage.getItem("cthux.workspace")).toBe("b");
  });

  it("another_ones_removal_leaves_the_shown_one_alone", async () => {
    await renderApp("b", [sess("one", { workspace: "b" })]);
    ask();
    gone("a");
    expect([shown(), names()]).toEqual(["beta", ["Home", "beta", "gamma"]]);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("a_failure_shows_and_can_be_tried_again", async () => {
    await renderApp("a");
    remove.mockRejectedValueOnce("the change can't be saved");
    ask();
    await press("Remove");
    expect(screen.getByRole("dialog").textContent).toContain("Couldn't remove alpha: the change can't be saved");
    expect(shown()).toBe("alpha");
    await press("Remove");
    expect(shown()).toBe("beta");
  });
});

describe("the app's wiring", () => {
  const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };
  const shell = (id: string): SessionInfo => ({ ...sess(id), agent: "shell", workspace: "default", position: { x: 0, y: 0 } });
  const ref = { key: "#1", title: "Issue 1", url: "u", open: true };
  const openSettings = () => fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  const chosen = (name: string) => screen.getByRole("radio", { name }).getAttribute("aria-checked") === "true";
  async function renderApp(sessions: SessionInfo[] = []) {
    fake.sessions = sessions;
    fake.workspaces = [HOME];
    render(<App />);
    await waitFor(() => expect(getBriefSettings).toHaveBeenCalled());
    await flush();
  }
  const brief = (session: string) => act(() => fake.emit({ type: "brief", brief: { session, issue: ref } }));
  /** The session whose brief is shown. */
  const briefFor = () => screen.queryByRole("complementary", { name: "Brief" })?.querySelector("header .brief-name")?.textContent ?? null;

  it("brief_settings_changed_moves_the_switch", async () => {
    await renderApp();
    openSettings();
    expect(chosen("Apple")).toBe(true);
    act(() => fake.emit({ type: "brief_settings_changed", settings: { writer: "claude", apple_problem: null } }));
    expect(chosen("Claude")).toBe(true);
    expect(chosen("Apple")).toBe(false);
  });

  it("an_old_answer_does_not_overwrite_a_newer_event", async () => {
    let late = (_s: BriefSettings) => {};
    vi.mocked(getBriefSettings).mockImplementationOnce(() => new Promise((r) => (late = r)));
    fake.workspaces = [HOME];
    render(<App />);
    await waitFor(() => expect(getBriefSettings).toHaveBeenCalledTimes(1));
    act(() => fake.emit({ type: "brief_settings_changed", settings: { writer: "claude", apple_problem: null } }));
    await act(async () => late({ writer: "apple", apple_problem: null }));
    openSettings();
    expect(chosen("Claude")).toBe(true);
    // A question asked after the event is believed again.
    vi.mocked(getBriefSettings).mockResolvedValueOnce({ writer: "apple", apple_problem: null });
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(chosen("Apple")).toBe(true);
  });

  it("settings_are_asked_on_connect_and_when_visible_and_a_failure_is_logged", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await renderApp();
    expect(getBriefSettings).toHaveBeenCalledTimes(1);
    let state: DocumentVisibilityState = "hidden";
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(getBriefSettings).toHaveBeenCalledTimes(1);
    state = "visible";
    vi.mocked(getBriefSettings).mockRejectedValueOnce("gone");
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(getBriefSettings).toHaveBeenCalledTimes(2);
    expect(warn).toHaveBeenCalledWith("cthux: get_brief_settings:", "gone");
    // The switch still shows what it knew.
    openSettings();
    expect(chosen("Apple")).toBe(true);
    warn.mockRestore();
  });

  it("session_removed_forgets_its_unsent_text_and_closes_only_its_own_brief", async () => {
    list.mockImplementation(async (w) => answer(w, [iss(1)]));
    await renderApp([shell("a"), shell("b")]);
    await brief("a");
    await brief("b");
    const row = await screen.findByRole("button", { name: "in a" });
    // The press itself moves no focus.
    expect(fireEvent.mouseDown(row)).toBe(false);
    fireEvent.click(row);
    expect(briefFor()).toBe("a");
    markInput("a", "x");
    markInput("b", "x");
    expect(hasUnsent("a") && hasUnsent("b")).toBe(true);
    act(() => fake.emit({ type: "session_removed", id: "b" }));
    expect(hasUnsent("b")).toBe(false);
    expect(hasUnsent("a")).toBe(true);
    expect(briefFor()).toBe("a");
    act(() => fake.emit({ type: "session_removed", id: "a" }));
    expect(hasUnsent("a")).toBe(false);
    expect(briefFor()).toBeNull();
  });

  it("in_session_never_takes_the_keyboard", async () => {
    list.mockImplementation(async (w) => answer(w, [iss(1)]));
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([shell("a"), shell("b")]);
    await brief("b");
    await waitFor(() => expect(document.querySelector(".live-body .term-host")).not.toBeNull());
    fireEvent.mouseDown(document.querySelector(".live-body")!);
    const keys = document.createElement("textarea");
    document.querySelector(".term-host")!.append(keys);
    keys.focus();
    const node = (id: string) => document.querySelector(`.react-flow__node[data-id="${id}"] .session-node`)!;
    fireEvent.click(await screen.findByRole("button", { name: "in b" }));
    expect(briefFor()).toBe("b");
    expect(document.activeElement).toBe(keys);
    expect(node("a").classList.contains("selected")).toBe(true);
    // In full-size, too, also of a card: the terminal shown stays the one you come back to.
    fireEvent.click(screen.getByRole("button", { name: "Close terminal" }));
    await waitFor(() => expect(document.querySelector(".live-body")).toBeNull());
    fireEvent.keyDown(document.body, { key: "Enter", code: "Enter", metaKey: true });
    await waitFor(() => expect(document.querySelector(".fullsize")).not.toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "in b" }));
    expect(briefFor()).toBe("b");
    fireEvent.keyDown(document.body, { key: "Enter", code: "Enter", metaKey: true });
    await waitFor(() => expect(document.querySelector(".react-flow")).not.toBeNull());
    expect(node("a").classList.contains("selected")).toBe(true);
    // With no terminal in use, it selects the session.
    fireEvent.click(document.querySelector(".react-flow__pane")!);
    fireEvent.click(screen.getByRole("button", { name: "in b" }));
    expect(node("b").classList.contains("selected")).toBe(true);
  });

  it("typing_in_the_search_keeps_the_focus_and_sends_nothing_to_a_terminal", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([shell("a")]);
    await waitFor(() => expect(document.querySelector(".live-body")).not.toBeNull());
    fireEvent.mouseDown(document.querySelector(".live-body")!);
    expect(document.querySelector(".session-live.selected")).not.toBeNull();
    const q = screen.getByRole("searchbox", { name: "Search issues" }) as HTMLInputElement;
    q.focus();
    termFocus.mockClear();
    for (const key of ["a", "t", "1", " "]) {
      const e = createEvent.keyDown(q, { key });
      fireEvent(q, e);
      expect(e.defaultPrevented).toBe(false);
    }
    fireEvent.change(q, { target: { value: "at1" } });
    await flush();
    expect(document.activeElement).toBe(q);
    expect(termFocus).not.toHaveBeenCalled();
    expect(termInput).not.toHaveBeenCalled();
  });
});
