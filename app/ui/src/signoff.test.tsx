// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { dismissQuestion, openLink, sendVerdict } from "./bridge";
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
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
const settle = () => act(async () => {});
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};

const work = (p: Partial<AskedQuestion> = {}) => q(7, { text: "The list", steps: ["Open http://localhost:1/x.", "Press ✓"], ...p });
const card = () => screen.queryByRole("region", { name: "Signoff" });
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const remark = (value: string) => fireEvent.change(screen.getByLabelText("What isn't right?"), { target: { value } });
async function open(s: SessionInfo) {
  fake.sessions = [s];
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(2));
  await settle();
  await click(await waitFor(() => document.querySelector<HTMLElement>(".wait")!));
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("the signoff card", () => {
  it("opens from the list, wherever you are, with its steps and links", async () => {
    await open(sess("a", { workspace: "b", asked: [work()] }));
    expect(card()!.textContent).toContain("The list");
    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
    await click(button("http://localhost:1/x"));
    expect(openLink).toHaveBeenCalledWith("http://localhost:1/x");
    expect(document.querySelector(".ws-row.selected")!.textContent).toContain("Home");
    expect(document.querySelector(".wait-close")).toBeNull();
  });

  it("keeps ticks and the remark when it is closed", async () => {
    await open(sess("a", { asked: [work({ number: 8 })] }));
    fireEvent.click(screen.getAllByRole("checkbox")[1]!);
    remark("Too big");
    await click(button("Close panel"));
    expect(card()).toBeNull();
    await click(document.querySelector<HTMLElement>(".wait")!);
    expect(screen.getAllByRole<HTMLInputElement>("checkbox").map((c) => c.checked)).toEqual([false, true]);
    expect(screen.getByLabelText<HTMLTextAreaElement>("What isn't right?").value).toBe("Too big");
  });

  it("approves, or sends back with a remark, never both", async () => {
    await open(sess("a", { asked: [work()] }));
    expect(button("Send back").disabled).toBe(true);
    remark("Too\nbig");
    expect(button("Approve").disabled).toBe(true);
    await click(button("Send back"));
    expect(sendVerdict).toHaveBeenCalledWith("a", 7, "Signoff: sent back. The list — Too big", false);
    // The service takes it off; the panel stays.
    await update(sess("a", { state: "working" }));
    expect(card()).toBeNull();
    expect(screen.getByRole("complementary", { name: "Panel of a" }).textContent).toContain("a is working…");
    await update(sess("a", { asked: [work({ number: 11 })] }));
    await click(button("Approve"));
    expect(sendVerdict).toHaveBeenLastCalledWith("a", 11, "Signoff: approved. The list", false);
  });

  it("says why it can't be typed, and forgets that once the remark changes", async () => {
    vi.mocked(sendVerdict).mockResolvedValueOnce({ reason: "unsent_text" });
    await open(sess("a", { asked: [work({ number: 10 })] }));
    await click(button("Approve"));
    expect(screen.getByRole("alert").textContent).toContain("You typed something in a that isn't sent yet.");
    await click(within(screen.getByRole("alert")).getByRole("button", { name: "Open terminal" }));
    remark("No, it's broken");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("sends the verdict to an orchestrator like to any session", async () => {
    await open(sess("lead", { orchestrator: true, asked: [work()] }));
    await click(button("Approve"));
    expect(sendVerdict).toHaveBeenCalledWith("lead", 7, "Signoff: approved. The list", false);
  });

  it("sends back with ⌘↩, closes with Esc, and leaves full-size alone", async () => {
    await open(sess("a", { asked: [work({ number: 9 })] }));
    const text = screen.getByLabelText("What isn't right?");
    fireEvent.keyDown(text, { key: "Enter", metaKey: true });
    expect(sendVerdict).not.toHaveBeenCalled();
    expect(document.querySelector(".fullsize")).toBeNull();
    remark("Too big");
    fireEvent.keyDown(text, { key: "Escape" });
    expect(card()).toBeNull();
    await click(document.querySelector<HTMLElement>(".wait")!);
    fireEvent.keyDown(screen.getByLabelText("What isn't right?"), { key: "Enter", metaKey: true });
    await settle();
    expect(sendVerdict).toHaveBeenCalledWith("a", 9, "Signoff: sent back. The list — Too big", false);
  });

  it("can't be closed or sent twice while the verdict is on its way", async () => {
    let answer = (_: null) => {};
    vi.mocked(sendVerdict).mockReturnValueOnce(new Promise((r) => (answer = r)));
    await open(sess("a", { asked: [work()] }));
    await click(button("Approve"));
    await click(button("Approve"));
    expect(button("Close panel").disabled).toBe(true);
    expect(sendVerdict).toHaveBeenCalledTimes(1);
    await act(async () => answer(null));
    expect(button("Close panel").disabled).toBe(false);
  });

  it("waits until the turn is over, and goes with the work", async () => {
    await open(sess("a", { state: "working", asked: [work({ stage: "writing" })] }));
    expect(button("Approve").disabled).toBe(true);
    await update(sess("a", { asked: [work()] }));
    expect(button("Approve").disabled).toBe(false);
    await click(button("Dismiss"));
    expect(dismissQuestion).toHaveBeenCalledWith("a", 7);
    await update(sess("a"));
    expect(card()).toBeNull();
  });
});
