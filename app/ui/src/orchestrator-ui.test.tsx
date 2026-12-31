// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useReactFlow } from "@xyflow/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { clipboardWrite, createSession, listIssues, orchestratorText, restartSession, setOrchestrator, setUnsent, subscribe, termInput } from "./bridge";
import type { BriefInfo, Event, SessionInfo, OrchestratorText, Told, WorkspaceInfo } from "./protocol";
import { clearUnsent, hasUnsent, markInput } from "./unsent";

const rf = vi.hoisted(() => ({ zoomTo: (_zoom: number) => {}, connect: null as unknown }));
vi.mock("@xyflow/react", async (orig) => {
  const m = await orig<typeof import("@xyflow/react")>();
  const { createElement } = await import("react");
  const Spy = (p: Parameters<typeof m.ReactFlow>[0]) => {
    rf.connect = p.onConnectEnd;
    return createElement(m.ReactFlow, p);
  };
  const spied = (() => {
    const inst = m.useReactFlow();
    rf.zoomTo = (zoom) => void inst.setViewport({ x: 0, y: 0, zoom });
    return inst;
  }) as typeof useReactFlow;
  return { ...m, ReactFlow: Spy, useReactFlow: spied };
});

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
  isCreateError: (e: unknown) => typeof e === "object" && e !== null && "code" in e && "message" in e,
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
  setOrchestrator: vi.fn(),
  orchestratorText: vi.fn(),
  restartSession: vi.fn(),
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
  dismissQuestion: vi.fn(async () => {}),
}));

/** Every mounted test terminal's focus(). */
const termFocus = vi.hoisted(() => vi.fn());
vi.mock("./engine", () => ({
  savedEngine: () => "xterm",
  saveEngine: () => {},
  prepareEngine: () => Promise.resolve(),
  termOptions: () => ({ fontSize: 13, fontFamily: "Menlo", theme: { background: "#000" }, scrollback: 100, cursorBlink: false }),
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
let x = 0;
const sess = (id: string, over: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: `/s/${id}`, agent_session_id: `c-${id}`, workspace: "default",
  parent: null, position: { x: (x += 900), y: 0 }, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null,
  created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...over,
});
const told = (by: string | null, over: Partial<Told> = {}): Told => ({ orchestrator: false, answers: true, by, by_name: by, by_decides: true, instructions: null, ...over });
const LEAD = { orchestrator: true, told: told(null, { orchestrator: true }) };

const FIXED = "This session runs in cthux. Sessions below it now: none.";
const PREFILLED = "Leave their questions to the user.";
/** With the box "Answers its sessions' questions" ticked. */
const DECIDING = "You decide for the sessions below you.";

const SENTENCE = "Decide for your child sessions on design, commits and pushes, and answer them.";

const nodeEl = (id: string) => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)!;
const full = () => document.querySelector<HTMLElement>(".fullsize")!;
const update = (s: SessionInfo) => act(() => fake.emit({ type: "session_updated", session: s }));
const flush = () => act(async () => {});
const button = (el: HTMLElement, name: string | RegExp) => within(el).getByRole("button", { name });

/** A press as WebKit delivers it (React Flow's drag handler needs the `view`); whether it may move the focus. */
function press(el: Element) {
  const ev = createEvent.mouseDown(el);
  Object.defineProperty(ev, "view", { value: window });
  fireEvent(el, ev);
  return !ev.defaultPrevented;
}

async function renderApp(...sessions: SessionInfo[]) {
  fake.sessions = sessions;
  fake.workspaces = [HOME];
  render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".react-flow__node")).toHaveLength(sessions.length));
}
async function goFull(id: string) {
  press(nodeEl(id).querySelector(".session-node")!);
  fireEvent.keyDown(document.body, { key: "Enter", code: "Enter", metaKey: true });
  await waitFor(() => expect(full()).not.toBeNull());
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: query === "(prefers-reduced-motion: reduce)" }));
  vi.mocked(orchestratorText).mockReset().mockImplementation(async ({ answers }) => ({ fixed: FIXED, prefilled: answers ? DECIDING : PREFILLED }));
  vi.mocked(setOrchestrator).mockReset().mockResolvedValue(undefined);
  vi.mocked(restartSession).mockReset().mockResolvedValue(null);
  x = 0;
});
afterEach(() => {
  cleanup();
  clearUnsent("kid");
  vi.unstubAllGlobals();
});

describe("new session", () => {
  const dialog = () => screen.getByRole("form", { name: "New session" });
  const box = () => within(dialog()).queryByRole("checkbox", { name: "Orchestrator" }) as HTMLInputElement | null;
  const field = () => within(dialog()).queryByLabelText("Instructions") as HTMLTextAreaElement | null;
  const answers = () => within(dialog()).queryByRole("checkbox", { name: "Answers its sessions' questions" }) as HTMLInputElement | null;
  const tickAnswers = async () => {
    fireEvent.click(answers()!);
    await flush();
  };
  /** The dialog, for a session dragged out of `parent`, or for a root. */
  async function open(parent?: string) {
    if (parent) {
      const target = document.querySelector(".react-flow__pane")!;
      act(() => (rf.connect as (e: unknown, s: unknown) => void)({ target, clientX: 9, clientY: 9 }, { fromNode: { id: parent } }));
    } else fireEvent.keyDown(document.body, { key: "t", code: "KeyT", metaKey: true });
    await screen.findByRole("form", { name: "New session" });
    fireEvent.change(within(dialog()).getByLabelText("Name"), { target: { value: "new" } });
  }
  const tick = async () => {
    fireEvent.click(box()!);
    await flush();
  };
  const create = async () => {
    vi.mocked(createSession).mockResolvedValueOnce(sess("new"));
    fireEvent.click(button(dialog(), "Create"));
    await waitFor(() => expect(screen.queryByRole("form", { name: "New session" })).toBeNull());
    return vi.mocked(createSession).mock.lastCall![3]!;
  };

  it("is no orchestrator unless ticked", async () => {
    await renderApp(sess("a"));
    await open();
    expect(box()!.checked).toBe(false);
    expect(field()).toBeNull();
    const opts = await create();
    expect(opts).not.toHaveProperty("orchestrator");
    expect(opts).not.toHaveProperty("instructions");
    expect(orchestratorText).not.toHaveBeenCalled();
  });

  it("shows both parts when ticked, and sends null for unchanged instructions", async () => {
    await renderApp(sess("a"));
    await open("a");
    await tick();
    expect(vi.mocked(orchestratorText).mock.calls).toEqual([[{ parent: "a", answers: false }]]);
    expect(within(dialog()).getByText(FIXED).closest("textarea")).toBeNull();
    expect(field()!.value).toBe(PREFILLED);
    expect(within(dialog()).queryByRole("button", { name: "Reset" })).toBeNull();
    expect(await create()).toMatchObject({ orchestrator: true, instructions: null });
  });

  it("says what auto mode needs, only when it answers questions, and copies it", async () => {
    await renderApp(sess("a"));
    await open();
    const sentence = () => within(dialog()).queryByText(SENTENCE);
    expect(sentence()).toBeNull();
    await tick();
    expect(sentence()).toBeNull();
    await tickAnswers();
    expect(sentence()).toBeTruthy();
    fireEvent.click(button(dialog(), "Copy"));
    await flush();
    expect(vi.mocked(clipboardWrite).mock.calls).toEqual([[SENTENCE]]);
    expect(button(dialog(), "Copied")).toBeTruthy();
    expect(createSession).not.toHaveBeenCalled();
    expect(termInput).not.toHaveBeenCalled();
    fireEvent.click(within(dialog()).getByRole("radio", { name: "Shell" }));
    expect(sentence()).toBeNull();
  });

  it("leaves questions to the user unless that is ticked", async () => {
    await renderApp(sess("a"));
    await open();
    expect(answers()).toBeNull();
    await tick();
    expect(answers()!.checked).toBe(false);
    expect(await create()).toMatchObject({ orchestrator: true, answers: false });
    await open();
    await tick();
    await tickAnswers();
    expect(vi.mocked(orchestratorText).mock.lastCall).toEqual([{ parent: undefined, answers: true }]);
    expect(field()!.value).toBe(DECIDING);
    expect(await create()).toMatchObject({ orchestrator: true, answers: true, instructions: null });
  });

  it("follows the box with the prefilled text only", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    fireEvent.change(field()!, { target: { value: "Ask me first." } });
    await tickAnswers();
    expect(field()!.value).toBe("Ask me first.");
    await tickAnswers();
    // Typed back to what was there: not the user's own.
    fireEvent.change(field()!, { target: { value: PREFILLED } });
    await tickAnswers();
    expect(field()!.value).toBe(DECIDING);
    expect(await create()).toMatchObject({ answers: true, instructions: null });
  });

  it("shows the text of the last setting, however late the others come", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    const send: ((t: OrchestratorText) => void)[] = [];
    vi.mocked(orchestratorText).mockImplementation(() => new Promise((r) => send.push(r)));
    await tickAnswers();
    await tickAnswers();
    await tickAnswers();
    await act(async () => send[send.length - 1]!({ fixed: FIXED, prefilled: "Last." }));
    await act(async () => send[0]!({ fixed: FIXED, prefilled: "Late." }));
    expect(field()!.value).toBe("Last.");
  });

  it("sends edited instructions, which survive unticking", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    fireEvent.change(field()!, { target: { value: "Ask me first." } });
    await tick();
    expect(field()).toBeNull();
    await tick();
    expect(field()!.value).toBe("Ask me first.");
    expect(await create()).toMatchObject({ orchestrator: true, instructions: "Ask me first." });
  });

  it("resets to the prefilled ones, and emptied ones count as those", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    fireEvent.change(field()!, { target: { value: "Ask me first." } });
    fireEvent.click(button(dialog(), "Reset"));
    expect(field()!.value).toBe(PREFILLED);
    expect(within(dialog()).queryByRole("button", { name: "Reset" })).toBeNull();
    fireEvent.change(field()!, { target: { value: " \n" } });
    expect(await create()).toMatchObject({ orchestrator: true, instructions: null });
  });

  it("offers and sends nothing for a shell", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    fireEvent.click(within(dialog()).getByRole("radio", { name: "Shell" }));
    expect(box()).toBeNull();
    expect(field()).toBeNull();
    expect(await create()).not.toHaveProperty("orchestrator");
  });

  it("says who will decide for it", async () => {
    await renderApp(sess("lead-92", LEAD), sess("mid", { parent: "lead-92" }));
    for (const [parent, says] of [["lead-92", true], ["mid", true], [undefined, false]] as const) {
      await open(parent);
      expect(within(dialog()).queryByText("lead-92 decides for it") !== null, parent).toBe(says);
      fireEvent.click(button(dialog(), "Cancel"));
    }
    update(sess("lead-92", { ...LEAD, answers: false }));
    await open("mid");
    expect(within(dialog()).getByText("lead-92 coordinates it")).toBeTruthy();
  });

  it("takes Return in the instructions as a new line", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    expect(fireEvent.keyDown(field()!, { key: "Enter", code: "Enter" })).toBe(true); // default not prevented
    await flush();
    expect(createSession).not.toHaveBeenCalled();
  });

  it("keeps the keyboard, wherever in it you click", async () => {
    await renderApp(sess("a"));
    await open();
    await tick();
    // A click on what takes no focus gives it to the nearest element around it that can.
    const around = (el: Element) => el.closest("[tabindex]");
    expect(around(within(dialog()).getByText(FIXED))).toBe(dialog());
    expect(around(box()!)).toBe(dialog());
    fireEvent.change(field()!, { target: { value: "Ask me first." } });
    fireEvent.click(button(dialog(), "Reset"));
    expect(document.activeElement).toBe(field());
    // So ⌘↩ and ⌘1 do nothing behind it.
    dialog().focus();
    fireEvent.keyDown(document.activeElement!, { key: "Enter", code: "Enter", metaKey: true });
    fireEvent.keyDown(document.activeElement!, { key: "1", code: "Digit1", metaKey: true });
    expect(field()!.value).toBe(PREFILLED);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    fireEvent.keyUp(document.activeElement!, { key: "Escape" });
    expect(screen.queryByRole("form", { name: "New session" })).toBeNull();
  });

  it("can be created though the text can't be read", async () => {
    vi.mocked(orchestratorText).mockRejectedValueOnce({ code: "bad_request", message: "no answer", suggestion: null });
    await renderApp(sess("a"));
    await open();
    await tick();
    expect(within(dialog()).getByText("Couldn't read the instructions: no answer. The usual ones apply.")).toBeTruthy();
    vi.mocked(orchestratorText).mockRejectedValueOnce({ code: "bad_request", message: "no answer", suggestion: null });
    await tickAnswers();
    expect(within(dialog()).getByText(SENTENCE)).toBeTruthy();
    expect(await create()).toMatchObject({ orchestrator: true, instructions: null });
  });
});

describe("recognising it", () => {
  const lead = () => sess("lead-92", LEAD);
  const kid = (over: Partial<SessionInfo> = {}) => sess("kid", { parent: "lead-92", told: told("lead-92"), ...over });

  it("has a badge and a switch on card, open terminal and full-size", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["live"]));
    await renderApp(lead(), sess("live", LEAD), kid(), sess("sh", { agent: "shell" }));
    const check = (el: HTMLElement, on: boolean) => {
      expect(within(el).queryByTitle("Orchestrator")?.textContent ?? null).toBe(on ? "◆ ORCHESTRATOR" : null);
      const b = button(el, "Orchestrator");
      expect([b.textContent, b.getAttribute("aria-pressed"), b.title]).toEqual(
        on ? ["◆", "true", "Orchestrator: decides for the sessions below it"] : ["◇", "false", "Make it the orchestrator of the sessions below it"],
      );
    };
    act(() => rf.zoomTo(1));
    check(nodeEl("lead-92"), true);
    check(nodeEl("live"), true);
    check(nodeEl("kid"), false);
    expect(nodeEl("lead-92").querySelector(".session-node.orchestrator")).not.toBeNull();
    expect(nodeEl("kid").querySelector(".orchestrator")).toBeNull();
    // Left of the done mark.
    expect(button(nodeEl("kid"), "Orchestrator").nextElementSibling!.className).toContain("done-toggle");
    expect(within(nodeEl("sh")).queryByRole("button", { name: "Orchestrator" })).toBeNull();
    await goFull("lead-92");
    check(full().querySelector(".full-header")!, true);
  });

  it("says so where one only coordinates", async () => {
    const asks = kid({ told: told("lead-92", { by_decides: false }) });
    await renderApp({ ...lead(), answers: false, told: told(null, { orchestrator: true, answers: false }) }, asks);
    expect(button(nodeEl("lead-92"), "Orchestrator").title).toBe("Orchestrator: coordinates the sessions below it");
    const mark = (el: HTMLElement) => within(el).queryByTitle("lead-92 coordinates this session")?.textContent ?? null;
    expect(mark(nodeEl("kid"))).toBe("↑ lead-92");
    // What its Claude knows, until it restarts.
    update({ ...lead(), told: told(null, { orchestrator: true, answers: false }) });
    expect(mark(nodeEl("kid"))).toBe("↑ lead-92");
    expect(button(nodeEl("kid"), "Restart to let lead-92 decide")).toBeTruthy();
    expect(button(nodeEl("lead-92"), "Restart to answer its sessions' questions")).toBeTruthy();
    await goFull("kid");
    expect(mark(full())).toBe("↑ lead-92");
  });

  it("keeps the badge's size on screen, and only its symbol far out", async () => {
    await renderApp(lead());
    const badge = () => within(nodeEl("lead-92")).getByTitle("Orchestrator");
    for (const [zoom, text] of [[1, "◆ ORCHESTRATOR"], [0.5, "◆ ORCHESTRATOR"], [0.4, "◆"], [0.2, "◆"]] as const) {
      act(() => rf.zoomTo(zoom));
      await waitFor(() => expect(badge().style.transform).toContain(`scale(${1 / zoom})`));
      expect(badge().textContent).toBe(text);
    }
  });

  it("marks a child once its Claude was told, wherever it shows", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["live"]));
    await renderApp(lead(), kid(), sess("live", { parent: "lead-92", told: told("lead-92") }));
    const mark = (el: HTMLElement) => within(el).queryByTitle("lead-92 decides for this session")?.textContent ?? null;
    expect([mark(nodeEl("kid")), mark(nodeEl("live")), mark(nodeEl("lead-92"))]).toEqual(["↑ lead-92", "↑ lead-92", null]);
    update(kid({ told: told(null) }));
    expect(mark(nodeEl("kid"))).toBeNull();
    update(kid());
    // The orchestrator alone changes.
    update({ ...lead(), orchestrator: false });
    expect(mark(nodeEl("kid"))).toBeNull();
    expect(button(nodeEl("kid"), "Restart to end lead-92's say")).toBeTruthy();
    update(lead());
    await goFull("kid");
    expect(mark(full())).toBe("↑ lead-92");
  });

  it("marks it in the issue list, also when only the flag changes", async () => {
    vi.mocked(listIssues).mockResolvedValueOnce({
      workspace: "default",
      issues: [{ key: "#92", title: "Orchestrators", url: "u", updated_at: "2026-12-01T00:00:00Z" }],
    });
    await renderApp(lead());
    const brief: BriefInfo = { session: "lead-92", issue: { key: "#92", title: "Orchestrators", url: "u", open: true } };
    act(() => fake.emit({ type: "brief", brief }));
    const row = () => screen.getByRole("button", { name: "in lead-92" }).closest(".issue-in")!.textContent;
    expect(row()).toBe("in ◆ lead-92");
    update({ ...lead(), orchestrator: false });
    expect(row()).toBe("in lead-92");
  });
});

describe("switching it", () => {
  const dialog = () => screen.getByRole("form", { name: "Orchestrator" });
  const gone = () => expect(screen.queryByRole("form", { name: "Orchestrator" })).toBeNull();
  const field = () => within(dialog()).getByLabelText("Instructions") as HTMLTextAreaElement;
  const ANSWERS = "Answers its sessions' questions";
  const answers = () => within(dialog()).getByRole("checkbox", { name: ANSWERS }) as HTMLInputElement;
  const tickAnswers = async () => {
    fireEvent.click(answers());
    await flush();
  };
  const open = async (id: string) => {
    fireEvent.click(button(nodeEl(id), "Orchestrator"));
    await flush();
  };
  const click = async (name: string) => {
    fireEvent.click(button(dialog(), name));
    await flush();
  };

  it("makes one, with the prefilled or edited instructions", async () => {
    await renderApp(sess("kid"));
    await open("kid");
    expect(vi.mocked(orchestratorText).mock.calls).toEqual([[{ id: "kid", answers: false }]]);
    expect(within(dialog()).getByText(FIXED)).toBeTruthy();
    expect(field().value).toBe(PREFILLED);
    await click("Make orchestrator");
    gone();
    await open("kid");
    fireEvent.change(field(), { target: { value: "Ask me first." } });
    await click("Make orchestrator");
    expect(vi.mocked(setOrchestrator).mock.calls).toEqual([["kid", true, false, null], ["kid", true, false, "Ask me first."]]);
  });

  it("shows and changes whether it answers questions", async () => {
    await renderApp(sess("lead", LEAD), sess("kid", { answers: true }));
    await open("kid");
    expect(answers().checked).toBe(false);
    await click("Cancel");
    await open("lead");
    expect(answers().checked).toBe(true);
    expect(field().value).toBe(DECIDING);
    const save = () => button(dialog(), "Save") as HTMLButtonElement;
    expect(save().disabled).toBe(true);
    await tickAnswers();
    expect(save().disabled).toBe(false);
    expect(field().value).toBe(PREFILLED);
    expect(within(dialog()).queryByText(SENTENCE)).toBeNull();
    await click("Save");
    expect(vi.mocked(setOrchestrator).mock.calls).toEqual([["lead", true, false, null]]);
    gone();
  });

  it("doesn't bring its own instructions back after a Reset", async () => {
    await renderApp(sess("lead", { ...LEAD, instructions: "Mine." }));
    await open("lead");
    await click("Reset");
    await tickAnswers();
    expect(field().value).toBe(PREFILLED);
    await click("Save");
    expect(vi.mocked(setOrchestrator).mock.calls).toEqual([["lead", true, false, null]]);
  });

  it("says what auto mode needs, before and after, and copies it", async () => {
    await renderApp(sess("kid"), sess("lead-92", LEAD));
    for (const id of ["kid", "lead-92"]) {
      await open(id);
      if (!answers().checked) await tickAnswers();
      expect(within(dialog()).getByText(SENTENCE), id).toBeTruthy();
      await click("Copy");
      expect(vi.mocked(clipboardWrite).mock.lastCall, id).toEqual([SENTENCE]);
      await click("Cancel");
    }
    expect(clipboardWrite).toHaveBeenCalledTimes(2);
    expect(setOrchestrator).not.toHaveBeenCalled();
    expect(termInput).not.toHaveBeenCalled();
  });

  it("changes nothing on Cancel and Esc", async () => {
    await renderApp(sess("kid"));
    await open("kid");
    await click("Cancel");
    gone();
    await open("kid");
    // Where the focus is: the dialog has the keyboard.
    expect(dialog().contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    // Held, its repeats must not reach the terminal behind.
    fireEvent.keyDown(document.activeElement!, { key: "Escape", repeat: true });
    expect(dialog()).toBeTruthy();
    fireEvent.keyUp(document.activeElement!, { key: "Escape" });
    gone();
    expect(setOrchestrator).not.toHaveBeenCalled();
  });

  it("edits the instructions in use", async () => {
    await renderApp(sess("lead", { ...LEAD, instructions: "Mine." }));
    await open("lead");
    expect(field().value).toBe("Mine.");
    const save = () => button(dialog(), "Save") as HTMLButtonElement;
    expect(save().disabled).toBe(true);
    fireEvent.change(field(), { target: { value: "Yours." } });
    expect(save().disabled).toBe(false);
    fireEvent.change(field(), { target: { value: "Mine." } });
    expect(save().disabled).toBe(true);
    await click("Reset");
    expect(field().value).toBe(DECIDING);
    await click("Save");
    expect(vi.mocked(setOrchestrator).mock.calls).toEqual([["lead", true, true, null]]);
    gone();
  });

  it("stops it, and names those it can still decide for", async () => {
    await renderApp(sess("lead-92", LEAD), sess("kid-1", { told: told("lead-92") }), sess("kid-2", { told: told("lead-92") }), sess("other", { parent: "lead-92" }));
    await open("lead-92");
    expect(within(dialog()).getByText("Until they restart, lead-92 can still decide for: kid-1, kid-2.")).toBeTruthy();
    await click("Stop being orchestrator");
    expect(vi.mocked(setOrchestrator).mock.calls).toEqual([["lead-92", false, false]]);
    gone();
  });

  it("names nobody where nobody was told", async () => {
    await renderApp(sess("lead-92", LEAD), sess("kid", { parent: "lead-92" }));
    await open("lead-92");
    expect(within(dialog()).queryByText(/Until they restart/)).toBeNull();
    await click("Cancel");
    await open("kid");
    expect(within(dialog()).queryByRole("button", { name: "Stop being orchestrator" })).toBeNull();
  });

  it("keeps the text when it fails, and can't be sent twice", async () => {
    let fail = (_e: unknown) => {};
    vi.mocked(setOrchestrator).mockReturnValueOnce(new Promise((_, no) => (fail = no)));
    await renderApp(sess("kid"));
    await open("kid");
    fireEvent.change(field(), { target: { value: "Long." } });
    await click("Make orchestrator");
    await click("Make orchestrator");
    fireEvent.keyDown(dialog(), { key: "Escape" });
    fireEvent.keyUp(dialog(), { key: "Escape" });
    expect(setOrchestrator).toHaveBeenCalledTimes(1);
    await act(async () => fail({ code: "bad_request", message: "The instructions are longer than 8,000 characters.", suggestion: null }));
    expect(within(dialog()).getByText("The instructions are longer than 8,000 characters.")).toBeTruthy();
    expect(field().value).toBe("Long.");
    await click("Make orchestrator");
    gone();
  });

  it("closes with its session, and works in full-size", async () => {
    await renderApp(sess("kid"), sess("b"));
    await goFull("kid");
    fireEvent.click(button(full(), "Orchestrator"));
    await flush();
    expect(field().value).toBe(PREFILLED);
    act(() => fake.emit({ type: "session_removed", id: "kid" }));
    gone();
  });
});

describe("restarting", () => {
  const LINE = "Restart to let lead decide";
  const lead = () => sess("lead", LEAD);
  const kid = (over: Partial<SessionInfo> = {}) => sess("kid", { parent: "lead", ...over });
  const dialog = () => screen.getByRole("dialog");
  const ask = () => fireEvent.click(button(nodeEl("kid"), LINE));
  const confirm = async () => {
    fireEvent.click(button(dialog(), "Restart"));
    await flush();
  };

  it("is offered only while it's idle", async () => {
    await renderApp(lead(), kid({ state: "working" }));
    const b = () => button(nodeEl("kid"), LINE);
    expect([b().getAttribute("aria-disabled"), b().title]).toEqual(["true", `${LINE}. Only while it's idle.`]);
    ask();
    expect(screen.queryByRole("dialog")).toBeNull();
    update(kid());
    expect([b().getAttribute("aria-disabled"), b().title]).toEqual(["false", LINE]);
    ask();
    expect(dialog().textContent).toContain("Restart kid? Its conversation goes on. Commands it runs in the background end.");
    expect(dialog().textContent).not.toContain("is lost");
    expect(document.activeElement).toBe(button(dialog(), "Cancel"));
    fireEvent.click(button(dialog(), "Cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(restartSession).not.toHaveBeenCalled();
  });

  it("restarts once, shows that it's under way, and forgets the unsent text", async () => {
    let done = (_: null) => {};
    vi.mocked(restartSession).mockReturnValueOnce(new Promise((r) => (done = r)));
    markInput("kid", "half a tho");
    await renderApp(lead(), kid());
    ask();
    expect(within(dialog()).getByText("The text you typed there and didn't send is lost.")).toBeTruthy();
    await confirm();
    const busy = button(dialog(), "Restarting…");
    fireEvent.click(busy);
    fireEvent.click(button(dialog(), "Cancel"));
    expect(dialog()).toBeTruthy();
    expect(vi.mocked(restartSession).mock.calls).toEqual([["kid"]]);
    expect(hasUnsent("kid")).toBe(true);
    await act(async () => done(null));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(hasUnsent("kid")).toBe(false);
  });

  it("says why it couldn't, and keeps the unsent mark", async () => {
    vi.mocked(restartSession).mockResolvedValueOnce({ reason: "working" });
    markInput("kid", "x");
    await renderApp(lead(), kid());
    ask();
    await confirm();
    expect(within(dialog()).getByText("kid is working right now. Restart it when it's idle.")).toBeTruthy();
    expect(hasUnsent("kid")).toBe(true);
    vi.mocked(restartSession).mockRejectedValueOnce({ code: "bad_request", message: "Can't restart kid: /w is missing.", suggestion: null });
    await confirm();
    expect(within(dialog()).getByText("Can't restart kid: /w is missing.")).toBeTruthy();
    expect(within(dialog()).queryByText(/is working right now/)).toBeNull();
  });

  it("still says why when the session is gone by then", async () => {
    let fail = (_e: unknown) => {};
    vi.mocked(restartSession).mockReturnValueOnce(new Promise((_, no) => (fail = no)));
    await renderApp(lead(), kid());
    ask();
    await confirm();
    act(() => fake.emit({ type: "session_removed", id: "kid" }));
    await act(async () => fail({ code: "bad_request", message: "Couldn't restart kid: x.", suggestion: null }));
    expect(within(dialog()).getByText("Couldn't restart kid: x.")).toBeTruthy();
    expect(within(dialog()).queryByRole("button", { name: "Restart" })).toBeNull();
    fireEvent.click(button(dialog(), "Close"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("closes when the session ends before it was asked for", async () => {
    await renderApp(lead(), kid());
    ask();
    act(() => fake.emit({ type: "session_removed", id: "kid" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(restartSession).not.toHaveBeenCalled();
  });

  describe("as rlyehd announces a new session", () => {
    const state = (id: string, state: SessionInfo["state"]) => act(() => fake.emit({ type: "state_changed", id, state }));
    const line = (id: string) => nodeEl(id).querySelector(".restart-line")?.textContent ?? null;
    /** Just created: its Claude hasn't reported yet. */
    const fresh = (id: string, over: Partial<SessionInfo> = {}) => sess(id, { state: "unknown", agent_session_id: null, ...over });
    const add = (s: SessionInfo) => act(() => fake.emit({ type: "session_added", session: s }));
    /** `SessionStart`: the state, then the session with its id. */
    const started = (s: SessionInfo) => {
      state(s.id, "idle");
      update({ ...s, state: "idle", agent_session_id: "u1" });
    };

    it("offers it once an orchestrator is switched on above a plain child", async () => {
      await renderApp();
      const [a, b] = [fresh("lead"), fresh("kid", { parent: "lead" })];
      add(a);
      add(b);
      started(a);
      started(b);
      expect([line("lead"), line("kid")]).toEqual([null, null]);
      update({ ...a, state: "idle", agent_session_id: "u1", orchestrator: true });
      expect([line("lead"), line("kid")]).toEqual(["Restart to become orchestrator", LINE]);
    });

    it("offers it once a session switched on at the trust question has started", async () => {
      await renderApp();
      const s = fresh("lead");
      add(s);
      state("lead", "needs_you");
      const on = { ...s, orchestrator: true };
      update({ ...on, state: "needs_you" });
      // Its file may say so by the time it starts.
      expect(line("lead")).toBeNull();
      started(on);
      expect(line("lead")).toBe("Restart to become orchestrator");
    });
  });

  it("has no button for a claude typed in a shell", async () => {
    await renderApp(lead(), kid({ agent: "shell", running: "claude" }));
    expect(within(nodeEl("kid")).getByText("Start claude again to let lead decide").closest("button")).toBeNull();
    expect(within(nodeEl("kid")).queryByRole("button", { name: /Restart/ })).toBeNull();
  });

  it("is offered in an open terminal and full-size as well", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["kid"]));
    await renderApp(lead(), kid());
    expect(button(nodeEl("kid"), LINE)).toBeTruthy();
    await goFull("kid");
    fireEvent.click(button(full(), LINE));
    await confirm();
    expect(restartSession).toHaveBeenCalledWith("kid");
  });

  it("clears the unsent mark after any restart, whoever asked for it", async () => {
    await renderApp(kid({ run: 1 }));
    markInput("kid", "x");
    update(kid({ run: 1, activity: "news" }));
    expect(hasUnsent("kid")).toBe(true);
    update(kid({ run: 2 }));
    expect(hasUnsent("kid")).toBe(false);
  });

  it("clears the mark after a restart that the first list of sessions already shows", async () => {
    await renderApp(kid());
    markInput("kid", "x");
    cleanup();
    // It hears of no session but by that list.
    vi.mocked(subscribe).mockImplementationOnce(async () => {});
    fake.sessions = [kid({ run: 1 })];
    render(<App />);
    await waitFor(() => expect(hasUnsent("kid")).toBe(false));
  });

  it("names in its tooltip who decides until then", async () => {
    const all = [sess("a", LEAD), sess("b", { parent: "a" }), kid({ parent: "b", told: told("b") })];
    await renderApp(...all);
    const line = (el: HTMLElement) => button(el, "Restart to let a decide").title;
    expect(line(nodeEl("kid"))).toBe("Restart to let a decide. b decides until then.");
    update({ ...all[2]!, state: "working" });
    expect(line(nodeEl("kid"))).toBe("Restart to let a decide. b decides until then. Only while it's idle.");
    await goFull("kid");
    expect(line(full())).toBe("Restart to let a decide. b decides until then. Only while it's idle.");
  });
});

describe("the keyboard", () => {
  it("stays in the terminal in use, except for a dialog, and comes back after it", async () => {
    localStorage.setItem("cthux.live.default", JSON.stringify(["kid"]));
    await renderApp(sess("lead", LEAD), sess("kid", { parent: "lead" }), sess("busy", { parent: "lead", state: "working" }));
    press(nodeEl("kid").querySelector(".live-header")!);
    await waitFor(() => expect(nodeEl("kid").querySelector(".nowheel")).not.toBeNull());
    for (const id of ["kid", "busy"]) {
      expect(press(button(nodeEl(id), "Orchestrator")), id).toBe(false);
      expect(press(button(nodeEl(id), /^Restart/)), id).toBe(false);
    }
    // Pressing them on another card selects nothing.
    fireEvent.click(button(nodeEl("busy"), /^Restart/));
    expect(nodeEl("kid").querySelector(".nowheel")).not.toBeNull();
    // A dialog has the keyboard meanwhile.
    fireEvent.click(button(nodeEl("busy"), "Orchestrator"));
    await flush();
    expect(nodeEl("kid").querySelector(".nowheel")).toBeNull();
    termFocus.mockClear();
    fireEvent.click(button(screen.getByRole("form", { name: "Orchestrator" }), "Cancel"));
    expect(termFocus).toHaveBeenCalled();
  });

  it("opens no settings over its dialogs", async () => {
    await renderApp(sess("lead", LEAD), sess("kid", { parent: "lead" }));
    const comma = (target: Element) => fireEvent.keyDown(target, { key: ",", code: "Comma", metaKey: true });
    for (const name of ["Orchestrator", /^Restart/]) {
      fireEvent.click(button(nodeEl("kid"), name));
      await flush();
      comma(document.activeElement!);
      comma(document.body);
      expect(document.querySelectorAll(".overlay"), String(name)).toHaveLength(1);
      expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
      fireEvent.click(button(document.querySelector<HTMLElement>(".overlay")!, "Cancel"));
    }
    comma(document.body);
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });
});

it("tells rlyehd of unsent text, and again when it has reconnected", async () => {
  const kid = sess("kid");
  await renderApp(kid);
  await flush();
  vi.mocked(setUnsent).mockClear();
  markInput("kid", "x");
  await flush();
  expect(vi.mocked(setUnsent).mock.calls).toEqual([["kid", true]]);
  act(() => fake.emit({ type: "session_added", session: kid }));
  await flush();
  expect(vi.mocked(setUnsent).mock.calls).toEqual([["kid", true], ["kid", true]]);
});

it("knows of unsent text from before the app was closed", async () => {
  localStorage.setItem("cthux.unsent", JSON.stringify({ kid: 0, gone: 0 }));
  await renderApp(sess("kid"));
  await flush();
  expect(vi.mocked(setUnsent).mock.calls).toContainEqual(["kid", true]);
  expect(vi.mocked(setUnsent).mock.calls).not.toContainEqual(["kid", false]);
  expect(JSON.parse(localStorage.getItem("cthux.unsent")!)).toEqual({ kid: 0 });
});
