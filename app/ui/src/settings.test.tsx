// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { termInput } from "./bridge";
import type { BriefSettings, BriefWriter, Event, SessionInfo, WorkspaceInfo } from "./protocol";
import { SettingsDialog } from "./SettingsDialog";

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

const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: true };
const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});
async function renderApp(sessions: SessionInfo[] = []) {
  fake.sessions = sessions;
  fake.workspaces = [HOME];
  const r = render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(1));
  await act(async () => {});
  return r;
}
const dialog = () => screen.queryByRole("dialog", { name: "Settings" });
const open = () => fireEvent.click(screen.getByRole("button", { name: "Settings" }));
const comma = (target: Element = document.activeElement ?? document.body) => fireEvent.keyDown(target, { key: ",", code: "Comma", metaKey: true });
const press = (key: string) => {
  const at = document.activeElement!;
  fireEvent.keyDown(at, { key });
  fireEvent.keyUp(at, { key });
};
const perRow = () => screen.getByRole("combobox", { name: "Children per row" }) as HTMLSelectElement;

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("Settings", () => {
  it("the_button_and_cmd_comma_open_it", async () => {
    await renderApp();
    expect(dialog()).toBeNull();
    open();
    expect(dialog()).not.toBeNull();
    expect(dialog()!.contains(document.activeElement)).toBe(true);
    press("Escape");
    expect(dialog()).toBeNull();
    comma();
    expect(dialog()).not.toBeNull();
    fireEvent.click(within(dialog()!).getByRole("button", { name: "Close" }));
    expect(dialog()).toBeNull();
    open();
    fireEvent.mouseDown(document.querySelector(".overlay")!);
    expect(dialog()).toBeNull();
  });

  it("does_not_open_over_another_dialog", async () => {
    await renderApp();
    fireEvent.click(screen.getByRole("button", { name: "+ workspace" }));
    comma(document.querySelector(".overlay input")!);
    comma(document.body);
    expect(dialog()).toBeNull();
    expect(document.querySelectorAll(".overlay")).toHaveLength(1);
  });

  it("tab_stays_in_it_and_reaches_everything", async () => {
    await renderApp();
    open();
    const reached = new Set<Element>();
    for (let i = 0; i < 12; i++) {
      reached.add(document.activeElement!);
      press("Tab");
    }
    const all = [...dialog()!.querySelectorAll("select, button:not(:disabled), a")];
    expect(reached).toEqual(new Set(all));
    // A press beside the controls leaves the focus where the keys work.
    expect(fireEvent.mouseDown(within(dialog()!).getByText("Terminal"))).toBe(false);
  });

  it("children_per_row_applies_at_once_and_is_remembered", async () => {
    const first = await renderApp([sess("main"), ...["a", "b", "c", "d"].map((id, i) => sess(id, { parent: "main", created_at: i }))]);
    const y = (id: string) => Number(/translate\([^,]+, ?([-\d.]+)px/.exec(document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)!.style.transform)![1]);
    expect([y("c"), y("d")]).toEqual([192, 384]);
    open();
    expect(perRow().value).toBe("3");
    expect([...perRow().options].map((o) => o.text)).toEqual(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "All"]);
    fireEvent.change(perRow(), { target: { value: "all" } });
    await waitFor(() => expect([y("c"), y("d")]).toEqual([192, 192]));
    expect(localStorage.getItem("cthux.perRow")).toBe("all");
    first.unmount();
    await renderApp();
    open();
    expect(perRow().value).toBe("all");
    fireEvent.change(perRow(), { target: { value: "5" } });
    expect(localStorage.getItem("cthux.perRow")).toBe("5");
  });

  it("terminals_per_row_has_its_own_choice", async () => {
    const first = await renderApp();
    open();
    const choice = () => screen.getByRole("combobox", { name: "Terminals per row" }) as HTMLSelectElement;
    expect(choice().value).toBe("3");
    expect([...choice().options].map((o) => o.text)).toEqual(["1", "2", "3", "4", "5", "6"]);
    fireEvent.change(choice(), { target: { value: "5" } });
    expect(localStorage.getItem("cthux.gridPerRow")).toBe("5");
    expect(localStorage.getItem("cthux.perRow")).toBeNull();
    first.unmount();
    await renderApp();
    open();
    expect(choice().value).toBe("5");
  });

  it("a_terminal_keeps_quiet_behind_it", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a")]);
    await waitFor(() => expect(document.querySelector(".live-body")).not.toBeNull());
    fireEvent.mouseDown(document.querySelector(".live-body")!);
    expect(document.querySelector(".session-live.selected")).not.toBeNull();
    termFocus.mockClear();
    open();
    await act(async () => {});
    expect(dialog()!.contains(document.activeElement)).toBe(true);
    press("x");
    expect(termFocus).not.toHaveBeenCalled();
    expect(termInput).not.toHaveBeenCalled();
    press("Escape");
    expect(termFocus).toHaveBeenCalled();
  });

  it("gives_the_focus_back_to_the_search_not_to_a_terminal", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["a"]));
    await renderApp([sess("a")]);
    await waitFor(() => expect(document.querySelector(".live-body")).not.toBeNull());
    fireEvent.mouseDown(document.querySelector(".live-body")!);
    // As a real terminal does.
    const keys = document.createElement("textarea");
    document.querySelector(".term-host")!.append(keys);
    termFocus.mockImplementation(() => keys.focus());
    const search = screen.getByRole("searchbox", { name: "Search issues" });
    search.focus();
    comma();
    expect(dialog()!.contains(document.activeElement)).toBe(true);
    press("Escape");
    await act(async () => {});
    expect(dialog()).toBeNull();
    expect(document.activeElement).toBe(search);
    termFocus.mockReset();
  });

  it("the_engine_can_be_changed", () => {
    const p = show();
    expect(screen.getByRole("radio", { name: "xterm.js" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "ghostty" }));
    expect(p.onEngine).toHaveBeenCalledWith("ghostty");
    expect(screen.getByText("Changing it reloads the window. Your sessions keep running.")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Stress test" }).getAttribute("href")).toBe("#stress");
  });

  const show = (settings: BriefSettings | null = { writer: "apple", apple_problem: null }) => {
    const p = { perRow: 3, onPerRow: vi.fn(), gridPerRow: 3, onGridPerRow: vi.fn(), engine: "xterm" as const, onEngine: vi.fn(), settings, onWriter: vi.fn<(w: BriefWriter) => void>(), onLinear: vi.fn(), update: null, onCheck: vi.fn(), onUpdate: vi.fn(), onClose: vi.fn() };
    const r = render(<SettingsDialog {...p} />);
    return { ...p, again: (settings: BriefSettings | null) => r.rerender(<SettingsDialog {...p} settings={settings} />) };
  };

  it("writer_switch [settings.writer-cost]", () => {
    const { onWriter, again } = show();
    const apple = screen.getByRole("radio", { name: "Apple" }) as HTMLButtonElement;
    const claude = screen.getByRole("radio", { name: "Claude" });
    const text = () => screen.getByRole("dialog").textContent;
    expect(apple.getAttribute("aria-checked")).toBe("true");
    expect(claude.getAttribute("aria-checked")).toBe("false");
    // Each says what it does, and what it costs.
    const price = "Claude Haiku also sums up what's done and next. Issue texts, prompts and reports go to Anthropic, about $0.0015 per brief.";
    const free = "Written on this Mac by Apple Intelligence, free.";
    expect(text()).toContain(free);
    expect(text()).toContain(price);
    // The writer that is already chosen: nothing to send.
    fireEvent.click(apple);
    expect(onWriter).not.toHaveBeenCalled();
    fireEvent.click(claude);
    expect(onWriter).toHaveBeenCalledWith("claude");
    // The switch follows the event, not the click.
    expect(apple.getAttribute("aria-checked")).toBe("true");
    again({ writer: "claude", apple_problem: "Turn on Apple Intelligence in System Settings" });
    expect(claude.getAttribute("aria-checked")).toBe("true");
    expect(apple.disabled).toBe(true);
    expect(text()).toContain("Turn on Apple Intelligence in System Settings");
    expect(text()).not.toContain(free);
    onWriter.mockClear();
    fireEvent.click(apple);
    expect(onWriter).not.toHaveBeenCalled();
    // Still shown as chosen when it is, though it can't be used.
    again({ writer: "apple", apple_problem: "Turn on Apple Intelligence in System Settings" });
    expect(apple.getAttribute("aria-checked")).toBe("true");
    expect(apple.disabled).toBe(true);
    // Not known yet whether it can be used.
    again(null);
    expect(text()).not.toContain(free);
  });
});
