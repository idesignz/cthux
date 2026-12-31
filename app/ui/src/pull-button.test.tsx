// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { notify, openLink } from "./bridge";
import type { Event, PullRequest, SessionInfo, WorkspaceInfo } from "./protocol";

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
  sendVerdict: vi.fn(async () => null),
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
const settle = () => act(async () => {});
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};


const pr = (number: number, p: Partial<PullRequest> = {}): PullRequest => ({ repo: "o/r", number, url: `https://github.com/o/r/pull/${number}`, title: `Title ${number}`, state: "open", ...p });
async function open(s: SessionInfo) {
  fake.sessions = [s];
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(document.querySelector(".session-node")).not.toBeNull());
  await settle();
}
const button = () => document.querySelector<HTMLButtonElement>(".session-node .pull, .full-header .pull");

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("the pull request on a card", () => {
  it("shows the newest, lists all, and opens it without opening the terminal", async () => {
    await open(sess("a", { pulls: [pr(7, { state: "merged" }), pr(9)] }));
    expect(button()!.textContent).toBe("PR #9");
    expect(button()!.title).toBe("PR #9 Title 9 (open)\nPR #7 Title 7 (merged)");
    await click(button()!);
    fireEvent.click(button()!, { detail: 2 });
    expect(vi.mocked(openLink).mock.calls).toEqual([["https://github.com/o/r/pull/9"]]);
    expect(document.querySelector(".session-live, .session-node.selected")).toBeNull();
  });

  it("says what became of it in words, also on a terminal and in full-size [pr.header]", async () => {
    await open(sess("a"));
    expect(button()).toBeNull();
    for (const state of ["draft", "merged", "closed"] as const) {
      await update(sess("a", { pulls: [pr(9, { state })] }));
      expect(button()!.textContent).toBe(`PR #9 ${state}`);
    }
    await click(within(document.querySelector<HTMLElement>(".session-node")!).getByRole("button", { name: "Open terminal" }));
    expect(document.querySelector(".live-header .pull")).not.toBeNull();
    fireEvent.keyDown(document.body, { key: "Enter", metaKey: true });
    await settle();
    expect(document.querySelector(".full-header .pull")).not.toBeNull();
  });

  it("notifies once of a merge it saw happen, and only behind other apps", async () => {
    const focused = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    await open(sess("a", { pulls: [pr(9)] }));
    await update(sess("a", { pulls: [pr(9, { state: "merged" })] }));
    await update(sess("a", { pulls: [pr(9, { state: "merged" })], activity: "x" }));
    expect(vi.mocked(notify).mock.calls).toEqual([["a: PR #9 is merged", "Title 9"]]);
    // Found when it was merged already.
    await update(sess("a", { pulls: [pr(9, { state: "merged" }), pr(10, { state: "merged" })] }));
    focused.mockReturnValue(true);
    await update(sess("a", { pulls: [pr(11)] }));
    await update(sess("a", { pulls: [pr(11, { state: "merged" })] }));
    expect(notify).toHaveBeenCalledTimes(1);
    focused.mockRestore();
  });
});
