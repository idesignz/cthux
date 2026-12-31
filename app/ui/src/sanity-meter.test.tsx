// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { listSessions } from "./bridge";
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
const meter = () => screen.queryByRole("meter", { name: "Sanity" });
const text = () => meter()!.getAttribute("aria-valuetext");
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
const open = async (name: string) => {
  const list = screen.getByRole("navigation", { name: "Workspaces and sessions" });
  fireEvent.click(within(list).getByText(name));
  await settle();
};

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("the sanity meter", () => {
  it("is full and says nothing more while nothing is on you", async () => {
    await renderApp([sess("a")]);
    expect(text()).toBe("calm, 100 of 100");
    expect(meter()!.querySelector(".sanity-why")).toBeNull();
  });

  it("follows what waits, at once and with the time", async () => {
    // Before the meter starts its clock.
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"], shouldAdvanceTime: true });
    await renderApp([sess("a")]);
    await update(sess("a", { asked: [q(1, { at: Date.now() }), q(2, { at: Date.now() })] }));
    expect(text()).toBe("calm, 80 of 100");
    expect(meter()!.querySelector(".sanity-why")!.textContent).toBe("2 waiting");
    await act(async () => void vi.advanceTimersByTime(30 * 60_000));
    expect(text()).toBe("strained, 65 of 100");
    expect(meter()!.className).toContain("strained");
    expect(meter()!.querySelector(".sanity-why")!.textContent).toBe("2 waiting · oldest 30m");
    await update(sess("a"));
    expect(text()).toBe("calm, 100 of 100");
  });

  it("counts going to another session's terminal, not coming back to the same one", async () => {
    await renderApp([sess("a"), sess("b", { position: { x: 900, y: 0 } })]);
    for (let i = 0; i < 4; i++) {
      await open("a");
      fireEvent.click(document.querySelector(".react-flow__pane")!);
      await settle();
    }
    expect(text()).toBe("calm, 100 of 100");
    for (let i = 0; i < 3; i++) {
      await open("b");
      await open("a");
    }
    expect(text()).toBe("calm, 97 of 100");
    expect(meter()!.querySelector(".sanity-why")!.textContent).toBe("6 switches");
  });

  it("isn't there until it is known what waits", async () => {
    vi.mocked(listSessions).mockRejectedValueOnce("gone");
    render(<App />);
    await settle();
    expect(meter()).toBeNull();
  });
});
