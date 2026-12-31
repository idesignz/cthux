// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { ClashPanel } from "./ClashPanel";
import { clashBetween, clashLabel, clashPairs } from "./clashes";
import { sendNotice } from "./bridge";
import type { Clash, Event, SessionInfo, WorkspaceInfo } from "./protocol";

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
  sendNotice: vi.fn(async () => null),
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


const clash = (other: string, files: string[], count = files.length): Clash => ({ with: other, files, count });
async function open(...sessions: SessionInfo[]) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(document.querySelector(".session-node")).not.toBeNull());
  await settle();
}
const at = (x: number) => ({ position: { x, y: 0 } });

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("two sessions whose work would conflict", () => {
  it("count once", () => {
    const [a, b] = [sess("a", { clashes: [clash("b", ["x"], 7)] }), sess("b", { clashes: [clash("a", ["x"], 7)] })];
    expect(clashPairs([b, a])).toEqual([{ a: "a", b: "b", count: 7 }]);
    expect([clashLabel(7), clashLabel(1)]).toEqual(["⚡ 7 files", "⚡ 1 file"]);
  });

  it("no line to one that isn't there", () => {
    const a = sess("a", { clashes: [clash("z", ["f"])] });
    expect(clashPairs([a])).toEqual([]);
    expect(clashBetween([a], "a", "z")).toBeNull();
  });

  it("the panel says which files, how many more, and when it is over", () => {
    const { rerender } = render(<ClashPanel a="gh-1" b="gh-2" clash={clash("b", ["src/x.rs", "y"], 7)} onClose={() => {}} />);
    expect(screen.getByLabelText("Conflict").textContent).toContain("gh-1 ⚡ gh-2");
    expect([...document.querySelectorAll(".clash-files li")].map((l) => l.textContent)).toEqual(["src/x.rs", "y"]);
    screen.getByText("and 5 more");
    rerender(<ClashPanel a="gh-1" b="gh-2" clash={null} onClose={() => {}} />);
    screen.getByText("They don't conflict any more.");
  });

  it("in another workspace: the card names it, and a click goes there", async () => {
    await open(sess("a", { clashes: [clash("b", ["f"])] }), sess("b", { workspace: "b", clashes: [clash("a", ["f"])] }));
    const button = screen.getByRole("button", { name: "⚡ b" });
    expect(button.title).toContain("b: ⚡ 1 file");
    await click(button);
    await waitFor(() => expect(document.querySelector('.react-flow__node[data-id="b"]')).not.toBeNull());
  });
});

describe("what an orchestrator is to be told", () => {
  const lead = (p: Partial<SessionInfo> = {}) => sess("lead", { agent: "claude", orchestrator: true, notice: true, ...p });

  it("is typed once it is idle", async () => {
    await open(lead({ state: "working" }), sess("other", at(400)));
    expect(sendNotice).not.toHaveBeenCalled();
    await update(lead({ question: { line: "Which?", text: "Which?", context: null } }));
    expect(sendNotice).not.toHaveBeenCalled();
    await update(lead());
    expect(vi.mocked(sendNotice).mock.calls).toEqual([["lead", false]]);
    await update(lead({ notice: false, dialogs: 0, dialogs_in_terminal: 0 }));
    expect(sendNotice).toHaveBeenCalledTimes(1);
  });

  it("isn't typed into the terminal the user is in", async () => {
    const focused = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await open(lead({ notice: false, dialogs: 0, dialogs_in_terminal: 0 }), sess("other", at(400)));
    await click(screen.getAllByRole("button", { name: "Open terminal" })[0]!);
    vi.useFakeTimers();
    await update(lead());
    await act(async () => vi.advanceTimersByTime(60_000));
    expect(sendNotice).not.toHaveBeenCalled();
    focused.mockReturnValue(false);
    await act(async () => vi.advanceTimersByTime(10_000));
    expect(sendNotice).toHaveBeenCalledTimes(1);
  });
});
