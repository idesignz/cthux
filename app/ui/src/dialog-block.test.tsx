// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { answerDialog } from "./bridge";
import type { DialogInfo, Event, SessionInfo, WorkspaceInfo } from "./protocol";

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
  isCreateError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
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
  answerDialog: vi.fn(async () => {}),
  sendAnswer: vi.fn(async () => null),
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
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};



let at = 0;
const info = (id: number, ask: DialogInfo["ask"], p: Partial<DialogInfo> = {}): DialogInfo => ({ id, at: ++at, background: false, said: null, cut: false, ask, ...p });
const bash = (id: number, command: string, p: Partial<DialogInfo> = {}) => info(id, { kind: "permission", tool: "Bash", note: null, warnings: [], detail: { kind: "command", command } }, p);
const choice = (id: number, multiple = false, n = 1) =>
  info(id, {
    kind: "choice",
    questions: Array.from({ length: n }, (_, i) => ({
      text: `Which ${i}?`, header: null, multiple, options: [{ label: "Red", description: "Warm" }, { label: "Blue", description: null }],
    })),
  });

const panel = () => document.querySelector<HTMLElement>(".session-panel");
const blocks = () => [...panel()!.querySelectorAll<HTMLElement>(".dialog-block")];
const button = (name: string, i = 0) => within(blocks()[i]!).getByRole<HTMLButtonElement>("button", { name });
const reason = () => within(blocks()[0]!).getByLabelText<HTMLTextAreaElement>("Why not?");
const calls = () => vi.mocked(answerDialog).mock.calls;
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
/** The service's news: the list, then the session. */
const dialogs = (id: string, list: DialogInfo[], p: Partial<SessionInfo> = {}) =>
  act(async () => {
    fake.emit({ type: "dialogs", session: id, dialogs: list });
    fake.emit({ type: "session_updated", session: sess(id, { state: list.length > 0 ? "needs_you" : "working", dialogs: list.length, ...p }) });
  });
/** Opens the panel of `a` with these, and waits until its buttons take a click. `detail`: 0 for a key. */
async function openWith(list: DialogInfo[], detail = 1) {
  fake.sessions = [sess("a")];
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await wait(50);
  await dialogs("a", list);
  document.querySelector<HTMLElement>(".wait")!.focus();
  fireEvent.click(document.querySelector<HTMLElement>(".wait")!, { detail });
  await wait(500);
}
const press = async (el: Element, key: string, init: KeyboardEventInit = {}) => {
  const passed = fireEvent.keyDown(el, { key, ...init });
  await settle();
  return passed;
};

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.useFakeTimers({ shouldAdvanceTime: true });
});
afterEach(() => {
  fireEvent.blur(window);
  cleanup();
  vi.useRealTimers();
});

describe("a permission prompt", () => {
  it("shows what it is about, and allows", async () => {
    await openWith([info(1, { kind: "permission", tool: "Bash", note: "List it", warnings: [], detail: { kind: "command", command: "ls\n  -la" } }, { said: "I look at the folder." })]);
    const text = blocks()[0]!.textContent!;
    for (const part of ["Wants to use Bash", "List it", "I look at the folder."]) expect(text).toContain(part);
    expect(blocks()[0]!.querySelector("pre")!.textContent).toBe("ls\n  -la");
    expect(text).not.toContain("background agent");
    await click(button("Allow"));
    expect(calls()).toEqual([["a", 1, { decision: "allow" }]]);
    // On its way: once is enough.
    await click(button("Allow"));
    expect(calls()).toHaveLength(1);
  });

  it("a second click doesn't allow the dialog that moves up", async () => {
    const two = bash(2, "rm -rf build");
    await openWith([bash(1, "ls"), two]);
    await click(button("Allow"));
    await dialogs("a", [two]);
    await click(button("Allow"));
    await press(button("Allow"), "Enter");
    expect(calls()).toEqual([["a", 1, { decision: "allow" }]]);
    await wait(500);
    await click(button("Allow"));
    expect(calls()[1]).toEqual(["a", 2, { decision: "allow" }]);
  });

  it("can't allow what one hasn't seen the end of", async () => {
    const size = (name: string, value: number) => vi.spyOn(HTMLElement.prototype, name as "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.matches("pre") ? value : 0;
    });
    const sizes = [size("scrollHeight", 900), size("clientHeight", 320)];
    await openWith([bash(1, `ls${"\n".repeat(60)}rm -rf build`)]);
    expect(button("Allow").disabled).toBe(true);
    expect(button("Deny").disabled).toBe(false);
    expect(blocks()[0]!.textContent).toContain("Scroll down to read the rest.");
    const pre = blocks()[0]!.querySelector("pre")!;
    pre.scrollTop = 300;
    fireEvent.scroll(pre);
    expect(button("Allow").disabled).toBe(true);
    pre.scrollTop = 580;
    fireEvent.scroll(pre);
    expect(button("Allow").disabled).toBe(false);
    expect(blocks()[0]!.textContent).not.toContain("Scroll down");
    // Seen once is seen.
    pre.scrollTop = 0;
    fireEvent.scroll(pre);
    expect(button("Allow").disabled).toBe(false);
    for (const s of sizes) s.mockRestore();
  });

  it("warns apart from what Claude says", async () => {
    const ask = { kind: "permission" as const, tool: "Bash", note: "List it", warnings: ["It runs without the sandbox."], detail: { kind: "command" as const, command: "ls" } };
    await openWith([info(1, ask)]);
    expect(blocks()[0]!.querySelector(".dialog-warning")!.textContent).toBe("It runs without the sandbox.");
  });

  it("denies with the reason, and can't allow then", async () => {
    await openWith([bash(1, "ls")]);
    fireEvent.change(reason(), { target: { value: " use the other one " } });
    expect(button("Allow").disabled).toBe(true);
    await click(button("Deny"));
    expect(calls()).toEqual([["a", 1, { decision: "deny", reason: "use the other one" }]]);
  });

  it("⌘↩ never allows", async () => {
    await openWith([bash(1, "ls")]);
    await press(reason(), "Enter", { metaKey: true });
    await press(panel()!, "Enter", { metaKey: true });
    expect(calls()).toEqual([]);
    fireEvent.change(reason(), { target: { value: "no" } });
    await press(reason(), "Enter", { metaKey: true });
    expect(calls()).toEqual([["a", 1, { decision: "deny", reason: "no" }]]);
  });

  it("an edit shows its old and new lines", async () => {
    await openWith([info(1, { kind: "permission", tool: "Edit", note: null, warnings: [], detail: { kind: "edit", file: "/w/a.txt", old: "one\ntwo", new: "three", all: true } })]);
    expect(blocks()[0]!.textContent).toContain("/w/a.txt");
    expect(blocks()[0]!.textContent).toContain("everywhere in the file");
    expect([...blocks()[0]!.querySelectorAll(".diff-line")].map((l) => l.textContent)).toEqual(["- one", "- two", "+ three"]);
  });

  it("says that it is from a background agent", async () => {
    await openWith([bash(1, "ls", { background: true })]);
    expect(blocks()[0]!.textContent).toContain("from a background agent");
  });

  it("a cut one offers only the terminal", async () => {
    await openWith([bash(1, "ls …", { cut: true })]);
    expect(blocks()[0]!.textContent).toContain("Too long to show in full.");
    expect(within(blocks()[0]!).getAllByRole("button").map((b) => b.textContent)).toEqual(["Answer in the terminal"]);
    expect(within(blocks()[0]!).queryByRole("textbox")).toBeNull();
  });
});

describe("a choice", () => {
  it("sends the choices in order, also one's own words", async () => {
    await openWith([choice(1, false, 2)]);
    const [first, second] = within(blocks()[0]!).getAllByRole("group");
    expect(first!.textContent).toContain("Warm");
    fireEvent.click(within(first!).getByRole("radio", { name: /Blue/ }));
    expect(button("Send").disabled).toBe(true);
    fireEvent.change(within(second!).getByLabelText("Something else: Which 1?"), { target: { value: "Teal" } });
    expect(within(second!).getByRole<HTMLInputElement>("radio", { name: "Something else" }).checked).toBe(true);
    await click(button("Send"));
    expect(calls()).toEqual([["a", 1, { decision: "choose", answers: ["Blue", "Teal"] }]]);
  });

  it("joins several", async () => {
    await openWith([choice(1, true)]);
    const box = (name: RegExp | string) => within(blocks()[0]!).getByRole("checkbox", { name });
    fireEvent.change(within(blocks()[0]!).getByLabelText("Something else: Which 0?"), { target: { value: "Teal" } });
    fireEvent.click(box(/Blue/));
    fireEvent.click(box(/Red/));
    await press(box(/Red/), "Enter", { metaKey: true });
    expect(calls()).toEqual([["a", 1, { decision: "choose", answers: ["Red, Blue, Teal"] }]]);
  });

  it("one's own words alone need some", async () => {
    await openWith([choice(1)]);
    fireEvent.click(within(blocks()[0]!).getByRole("radio", { name: "Something else" }));
    expect(button("Send").disabled).toBe(true);
  });
});

describe("the panel around it", () => {
  it("the terminal ends the wait and closes the panel", async () => {
    await openWith([bash(1, "ls")]);
    await click(button("Answer in the terminal"));
    await wait(50);
    expect(calls()).toEqual([["a", 1, { decision: "terminal" }]]);
    expect(panel()).toBeNull();
    expect(document.querySelector('.react-flow__node[data-id="a"] .live-body')).not.toBeNull();
  });

  it("says that it waits no longer, and keeps nothing to send", async () => {
    await openWith([bash(1, "ls")]);
    fireEvent.change(reason(), { target: { value: "no" } });
    await dialogs("a", []);
    expect(panel()!.textContent).toContain("It no longer waits for an answer here.");
    expect(blocks()).toEqual([]);
    await dialogs("a", [bash(2, "pwd")]);
    expect(panel()!.textContent).not.toContain("It no longer waits for an answer here.");
    expect(reason().value).toBe("");
  });

  it("doesn't say so after an answer from here", async () => {
    await openWith([bash(1, "ls")]);
    fireEvent.change(reason(), { target: { value: "no" } });
    await click(button("Deny"));
    await dialogs("a", []);
    expect(panel()!.textContent).not.toContain("It no longer waits for an answer here.");
    expect(panel()!.textContent).toContain("a is working…");
  });

  it("shows why the service didn't take it", async () => {
    vi.mocked(answerDialog).mockRejectedValueOnce({ message: "Already answered in the terminal." });
    await openWith([bash(1, "ls")]);
    await click(button("Allow"));
    expect(within(blocks()[0]!).getByRole("alert").textContent).toBe("Already answered in the terminal.");
  });

  it("opened by key, no button has the focus, and a held Enter presses once", async () => {
    await openWith([bash(1, "ls")], 0);
    expect(document.activeElement).toBe(panel());
    expect(await press(button("Allow"), "Enter")).toBe(true);
    expect(await press(button("Allow"), "Enter", { repeat: true })).toBe(false);
  });

  it("opened by key, a choice has the focus on its first option", async () => {
    await openWith([choice(1)], 0);
    expect(document.activeElement).toBe(within(blocks()[0]!).getByRole("radio", { name: /Red/ }));
  });
});
