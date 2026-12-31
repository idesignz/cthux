// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { openLink, repoAddress, sendAnswer } from "./bridge";
import { drafts } from "./panel";
import { normalizeBrief, type AskedQuestion, type Event, type SessionInfo, type WorkspaceInfo } from "./protocol";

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
  repoAddress: vi.fn(async () => null),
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
const q = (number: number, p: Partial<AskedQuestion> = {}): AskedQuestion => ({
  number, text: `Question ${number}?`, steps: [], about: null, about_name: null, at: number, stage: "open", context: null, ...p,
});
const settle = () => act(async () => {});
const update = (s: SessionInfo) => act(async () => fake.emit({ type: "session_updated", session: s }));
const click = async (el: HTMLElement) => {
  fireEvent.click(el);
  await settle();
};


const panel = () => document.querySelector<HTMLElement>(".session-panel");
const button = (name: string, within_: HTMLElement = panel()!) => within(within_).getByRole<HTMLButtonElement>("button", { name });
const field = (question: string) => within(panel()!).getByLabelText<HTMLTextAreaElement>(`Answer: ${question}`);
const type = (question: string, value: string) => fireEvent.change(field(question), { target: { value } });
const row = (text: string) => [...document.querySelectorAll<HTMLElement>(".wait")].find((r) => r.textContent!.includes(text))!;
/** `detail`: 1 for a click with the mouse, 0 for one with the keyboard. */
const openRow = async (text: string, detail = 1) => {
  fireEvent.click(row(text), { detail });
  await settle();
};
async function start(...sessions: SessionInfo[]) {
  fake.sessions = sessions;
  fake.workspaces = [HOME, BETA];
  render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(2));
  await settle();
}
async function open(s: SessionInfo) {
  await start(s);
  fireEvent.click(document.querySelector<HTMLElement>(".wait")!, { detail: 1 });
  await settle();
}
const press = (el: Element, key: string, metaKey = false) => act(async () => void fireEvent.keyDown(el, { key, metaKey }));

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  drafts.clear();
  vi.stubGlobal("IntersectionObserver", class { observe() {} unobserve() {} disconnect() {} });
  Element.prototype.scrollIntoView = () => {};
});
afterEach(() => {
  fireEvent.blur(window);
  cleanup();
  vi.unstubAllGlobals();
});

describe("answering", () => {
  it("links numbers to the repository of the one who asks", async () => {
    vi.mocked(repoAddress).mockImplementation(async (id) => `https://github.com/o/${id}`);
    const kid = sess("kid", { parent: "boss", asked: [q(1, { text: "Merge #7?" })] });
    await start(kid, sess("boss", { orchestrator: true, asked: [q(2, { about: "kid", text: "And #8?" })] }));
    await click(document.querySelector<HTMLElement>(".wait")!);
    await click(button("#7"));
    await click(button("#8"));
    expect(vi.mocked(openLink).mock.calls).toEqual([["https://github.com/o/kid/issues/7"], ["https://github.com/o/boss/issues/8"]]);
    vi.mocked(repoAddress).mockImplementation(async () => "https://github.com/o/new");
    await update({ ...kid, agent_cwd: "/elsewhere" });
    await click(button("#7"));
    expect(openLink).toHaveBeenLastCalledWith("https://github.com/o/new/issues/7");
    vi.mocked(repoAddress).mockRejectedValue(new Error("gone"));
    await update({ ...kid, agent_cwd: "/third" });
    expect(within(panel()!).queryByRole("button", { name: "#7" })).toBeNull();
    vi.mocked(repoAddress).mockImplementation(async () => null);
  });

  it("shows a question formatted", async () => {
    await open(sess("a", { asked: [q(1, { text: "Take `a` or **b**?" })], question: { line: "Or `c`?", text: "Or `c`?", context: null } }));
    expect([...panel()!.querySelectorAll(".asked-text :is(code, strong)")].map((el) => el.textContent)).toEqual(["a", "b", "c"]);
    expect(field("Take `a` or **b**?").value).toBe("");
  });

  it("answers the filled questions of one asker and stays open", async () => {
    await open(sess("a", { asked: [q(1, { context: "Two ways." }), q(2, { context: "Two ways." })] }));
    expect(panel()!.getAttribute("aria-label")).toBe("Panel of a");
    expect(panel()!.textContent!.split("Two ways.")).toHaveLength(2);
    expect(button("Send").disabled).toBe(true);
    type("Question 2?", "blue");
    await click(button("Send"));
    expect(sendAnswer).toHaveBeenCalledWith("a", [2], null, "Answer to question 2 (Question 2?): blue", false);
    expect(field("Question 2?").value).toBe("");
    await update(sess("a", { state: "working" }));
    expect(panel()!.textContent).toContain("a is working…");
    await update(sess("a", { asked: [q(3, { context: "Then this." })] }));
    expect(panel()!.textContent).toContain("Then this.");
  });

  it("sends a passed-on answer to the asker", async () => {
    await start(sess("lead", { name: "boss", asked: [q(1, { about: "kid" })] }), sess("kid", { parent: "lead", asked: [q(2)] }));
    await openRow("Question 1?");
    expect(panel()!.getAttribute("aria-label")).toBe("Panel of kid");
    expect(panel()!.querySelector("header")!.textContent).toContain("kid · below boss");
    const from = within(panel()!).getByRole("region", { name: "Questions from boss" });
    expect(from.textContent).toContain("asked by boss");
    type("Question 1?", "yes");
    type("Question 2?", "no");
    await click(button("Send", from));
    expect(sendAnswer).toHaveBeenCalledTimes(1);
    expect(sendAnswer).toHaveBeenCalledWith("lead", [1], null, "Answer to question 1 (Question 1?): yes", false);
    expect(field("Question 2?").value).toBe("no");
  });

  it("a plain question is answered as it is", async () => {
    await open(sess("a", { question: { line: "Which?", text: "Which one?", context: "Two ways.\n\nWhich one?" } }));
    expect(panel()!.textContent).toContain("Two ways.");
    type("Which one?", "red");
    await click(button("Send"));
    expect(sendAnswer).toHaveBeenCalledWith("a", [], "Which one?", "red", false);
  });

  it("answers a plain question apart from registered ones", async () => {
    await open(sess("a", { question: { line: "Which?", text: "Which?", context: null }, asked: [q(1)] }));
    type("Which?", "red");
    type("Question 1?", "yes");
    await press(field("Which?"), "Enter", true);
    expect(vi.mocked(sendAnswer).mock.calls).toEqual([["a", [], "Which?", "red", false]]);
    expect(field("Question 1?").value).toBe("yes");
  });

  it("says why it can't be typed, and keeps the text", async () => {
    vi.mocked(sendAnswer).mockResolvedValueOnce({ reason: "unsent_text" });
    await open(sess("a", { asked: [q(1)] }));
    type("Question 1?", "yes");
    await click(button("Send"));
    expect(screen.getByRole("alert").textContent).toContain("You typed something in a that isn't sent yet.");
    expect(field("Question 1?").value).toBe("yes");
    type("Question 1?", "no");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("still writing can't be answered", async () => {
    await open(sess("a", { state: "working", asked: [q(1, { stage: "writing" })] }));
    expect(field("Question 1?").disabled).toBe(true);
    expect(panel()!.textContent).toContain("still writing");
  });

  it("can't be sent twice or closed while the answer is on its way", async () => {
    let answer = (_: null) => {};
    vi.mocked(sendAnswer).mockReturnValueOnce(new Promise((r) => (answer = r)));
    await open(sess("a", { asked: [q(1)] }));
    type("Question 1?", "yes");
    await click(button("Send"));
    await click(button("Send"));
    await press(field("Question 1?"), "Escape");
    expect(button("Close panel").disabled).toBe(true);
    expect(field("Question 1?").readOnly).toBe(true);
    expect(sendAnswer).toHaveBeenCalledTimes(1);
    await act(async () => answer(null));
    expect(button("Close panel").disabled).toBe(false);
  });

  it("says a refusal that came after the panel had gone to another session", async () => {
    let answer = (_: { reason: "working" }) => {};
    vi.mocked(sendAnswer).mockReturnValueOnce(new Promise((r) => (answer = r)));
    await start(sess("a", { asked: [q(1)] }), sess("b", { asked: [q(2)] }));
    await openRow("Question 1?");
    type("Question 1?", "yes");
    await click(button("Send"));
    await openRow("Question 2?");
    await act(async () => answer({ reason: "working" }));
    expect(screen.queryByRole("alert")).toBeNull();
    await openRow("Question 1?");
    expect(screen.getByRole("alert").textContent).toContain("a is working right now");
    expect(field("Question 1?").value).toBe("yes");
  });
});

it("says to answer the dialog first when that keeps an answer back", async () => {
  vi.mocked(sendAnswer).mockResolvedValueOnce({ reason: "needs_you" });
  await open(sess("a", { asked: [q(1)], dialogs: 1 }));
  type("Question 1?", "yes");
  await click(button("Send"));
  expect(screen.getByRole("alert").textContent).toContain("a is waiting for your answer. Answer it first.");
});

describe("the panel", () => {
  it("opens wherever you are, and moves nothing", async () => {
    await open(sess("a", { workspace: "b", asked: [q(1)] }));
    expect(document.querySelector(".ws-row.selected")!.textContent).toContain("Home");
    expect(document.querySelector(".live-body")).toBeNull();
  });

  it("keeps drafts of a closed panel, and sends none of another", async () => {
    await start(sess("lead", { asked: [q(1), q(2, { about: "kid" })] }), sess("kid", { parent: "lead" }));
    await openRow("Question 1?");
    type("Question 1?", "one");
    await openRow("Question 2?");
    type("Question 2?", "two");
    await click(button("Send"));
    expect(vi.mocked(sendAnswer).mock.calls).toEqual([["lead", [2], null, "Answer to question 2 (Question 2?): two", false]]);
    await click(button("Close panel"));
    expect(panel()).toBeNull();
    await openRow("Question 1?");
    expect(field("Question 1?").value).toBe("one");
  });

  it("⌘↩ sends for the asker with the focus, and leaves full-size alone", async () => {
    await start(sess("lead", { asked: [q(1, { about: "kid" })] }), sess("kid", { asked: [q(2)] }));
    await openRow("Question 2?");
    type("Question 1?", "one");
    type("Question 2?", "two");
    await press(field("Question 1?"), "Enter", true);
    expect(vi.mocked(sendAnswer).mock.calls.map((c) => c[0])).toEqual(["lead"]);
    await press(panel()!, "Enter", true);
    expect(sendAnswer).toHaveBeenCalledTimes(1);
    expect(document.querySelector(".fullsize")).toBeNull();
    await press(field("Question 2?"), "Escape");
    expect(panel()).toBeNull();
  });

  it("a dialog leads to the terminal", async () => {
    await start(sess("a", { state: "needs_you", activity: "wants Bash" }));
    await openRow("wants Bash");
    expect(panel()!.textContent).toContain("Needs you in the terminal");
    await click(button("Answer in the terminal"));
    await waitFor(() => expect(document.querySelector('.react-flow__node[data-id="a"] .live-body')).not.toBeNull());
    // It would lie over the dialog.
    expect(panel()).toBeNull();
  });

  it("nothing waits: the last message", async () => {
    await start(sess("a", { asked: [q(1)] }));
    await act(async () => fake.emit({ type: "brief", brief: normalizeBrief({ session: "a", report: { text: "See https://x.test/1.", at: 1 } }) }));
    await openRow("Question 1?");
    await update(sess("a"));
    expect(panel()!.textContent).toContain("Nothing waits for you here.");
    await click(button("https://x.test/1"));
    expect(openLink).toHaveBeenCalledWith("https://x.test/1");
    expect(within(panel()!).queryByRole("textbox")).toBeNull();
  });

  it("goes with its session, also while an answer is on its way", async () => {
    vi.mocked(sendAnswer).mockReturnValueOnce(new Promise(() => {}));
    await open(sess("a", { asked: [q(3)] }));
    type("Question 3?", "yes");
    await click(button("Send"));
    await act(async () => fake.emit({ type: "session_removed", id: "a" }));
    expect(panel()).toBeNull();
    // Nor does it come back by itself with it.
    await act(async () => fake.emit({ type: "session_added", session: sess("a", { asked: [q(3)] }) }));
    expect(panel()).toBeNull();
  });

  it("another session's new question doesn't change it", async () => {
    await start(sess("a", { asked: [q(5)] }), sess("b"));
    await openRow("Question 5?");
    await update(sess("b", { asked: [q(1)] }));
    await update(sess("a"));
    expect(panel()!.getAttribute("aria-label")).toBe("Panel of a");
  });
});

describe("the keyboard", () => {
  it("opened with the mouse, it leaves the focus", async () => {
    await open(sess("a", { asked: [q(1)] }));
    expect(document.activeElement).toBe(document.body);
  });

  it("opened by key, the first field has it, and closing gives it back", async () => {
    await start(sess("a", { asked: [q(1, { stage: "writing" }), q(2)] }));
    row("Question 2?").focus();
    await openRow("Question 2?", 0);
    expect(document.activeElement).toBe(field("Question 2?"));
    await press(field("Question 2?"), "Escape");
    expect(document.activeElement).toBe(row("Question 2?"));
  });

  it("goes on to the next question when the one with the focus was answered", async () => {
    await start(sess("a", { asked: [q(1)] }));
    await openRow("Question 1?", 0);
    type("Question 1?", "yes");
    await press(field("Question 1?"), "Enter", true);
    await update(sess("a", { state: "working" }));
    expect(document.activeElement).toBe(panel());
    await update(sess("a", { asked: [q(2)] }));
    expect(document.activeElement).toBe(field("Question 2?"));
  });
});

describe("the keyboard while things change", () => {
  it("doesn't come back from a terminal for the next question", async () => {
    await start(sess("a", { asked: [q(1)] }));
    await openRow("Question 1?", 0);
    type("Question 1?", "yes");
    await press(field("Question 1?"), "Enter", true);
    await update(sess("a", { state: "working" }));
    expect(document.activeElement).toBe(panel());
    const elsewhere = screen.getByRole("searchbox", { name: "Search issues" });
    elsewhere.focus();
    await update(sess("a", { asked: [q(2)] }));
    expect(document.activeElement).toBe(elsewhere);
  });

  it("stays in its field when a question above goes", async () => {
    const two = [q(2, { context: "B" }), q(3, { context: "B" })];
    await start(sess("a", { asked: [q(1, { context: "A" }), ...two] }));
    await openRow("Question 1?", 0);
    const it = field("Question 3?");
    it.focus();
    await update(sess("a", { asked: two }));
    expect(field("Question 3?")).toBe(it);
    expect(document.activeElement).toBe(it);
    // Also when the first one with its message goes.
    await update(sess("a", { asked: two.slice(1) }));
    expect(document.activeElement).toBe(it);
  });
});

it("a refusal is gone with the question it was about", async () => {
  vi.mocked(sendAnswer).mockResolvedValueOnce({ reason: "working" });
  await open(sess("a", { asked: [q(1)] }));
  type("Question 1?", "yes");
  await click(button("Send"));
  expect(screen.getByRole("alert")).toBeTruthy();
  await update(sess("a", { asked: [q(2)] }));
  expect(screen.queryByRole("alert")).toBeNull();
});

it("finished work shows what Claude wrote about it", async () => {
  await open(sess("a", { asked: [q(7, { steps: ["Open it"], context: "The footer is still missing." })] }));
  expect(within(panel()!).getByRole("region", { name: "Message" }).textContent).toBe("The footer is still missing.");
});

describe("every way in", () => {
  const panelName = () => panel()?.getAttribute("aria-label") ?? null;
  const card = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)!;
  const mark = (el: Element) => el.querySelector<HTMLElement>("button.needs-you")!;
  const family = () => start(sess("lead", { asked: [q(1, { about: "kid" })] }), sess("kid", { parent: "lead", position: { x: 300, y: 0 } }));

  it("the mark on the parent opens the child's panel", async () => {
    await family();
    expect(mark(card("lead")).textContent).toBe("needs you");
    fireEvent.click(mark(card("lead")), { detail: 1 });
    await settle();
    expect(panelName()).toBe("Panel of kid");
    expect(document.querySelector(".live-body")).toBeNull();
    expect(mark(card("kid"))).toBeNull();
  });

  it("the line that says what it asks opens it, too, and a double-click doesn't open the card", async () => {
    await start(sess("a", { asked: [q(1)] }));
    const line = card("a").querySelector<HTMLElement>("button.node-activity")!;
    expect(line.textContent).toBe("Question 1?");
    fireEvent.doubleClick(line);
    await settle();
    expect(document.querySelector(".live-body")).toBeNull();
    await click(line);
    expect(panelName()).toBe("Panel of a");
  });

  it("the marks in full-size and in the grid", async () => {
    await start(sess("a", { asked: [q(1)] }));
    await click(document.querySelector<HTMLElement>(".sess")!);
    fireEvent.keyDown(document.body, { key: "Enter", metaKey: true });
    await settle();
    await click(mark(document.querySelector(".full-header")!));
    expect(panelName()).toBe("Panel of a");
    await click(button("Close panel"));
    fireEvent.keyDown(document.body, { key: "Enter", metaKey: true });
    await settle();
    await click(screen.getByRole("button", { name: "Grid" }));
    await click(mark(document.querySelector('[role="group"] .live-header')!));
    expect(panelName()).toBe("Panel of a");
  });

  it("a dim row opens its own panel, whatever its session asks elsewhere", async () => {
    await start(sess("a", { asked: [q(1, { stage: "replied" }), q(2, { about: "b" })] }), sess("b"));
    await openRow("Question 1?");
    expect(panelName()).toBe("Panel of a");
  });

  it("the list of sessions still goes to the terminal", async () => {
    await start(sess("a", { asked: [q(1)] }));
    await click(document.querySelector<HTMLElement>(".sess")!);
    await waitFor(() => expect(document.querySelector(".live-body")).not.toBeNull());
    expect(panel()).toBeNull();
  });
});
