// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { cancelUpdate, checkForUpdate, installUpdate, watchUpdate } from "./bridge";
import type { AskedQuestion, DialogAsk, Event, SessionInfo, UpdateState, WorkspaceInfo } from "./protocol";

const fake = vi.hoisted(() => ({
  /** Sends a state to the app, as the Rust side does. */
  send: (_s: unknown) => {},
  /** Sends an rlyehd event to the app. */
  emit: (_ev: unknown) => {},
}));
const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: true };

vi.mock("./bridge", () => ({
  isCreateError: () => false,
  listSessions: vi.fn(async () => []),
  listWorkspaces: vi.fn(async () => [{ id: "default", name: "Home", folder: "/h", tidy: true }]),
  subscribe: vi.fn(async (on: (ev: Event) => void) => {
    fake.emit = on as (ev: unknown) => void;
    on({ type: "workspace_added", workspace: HOME });
  }),
  termStyle: vi.fn(async () => null),
  homeDir: vi.fn(async () => "/h"),
  completePath: vi.fn(async () => ({ completions: [], common_prefix: "" })),
  setUnsent: vi.fn(async () => {}),
  listIssues: vi.fn(async (workspace: string) => ({ workspace, issues: [] })),
  repoAddress: vi.fn(async () => null),
  getLinear: vi.fn(async () => ({ state: "not_connected" })),
  getBriefSettings: vi.fn(async () => ({ writer: "apple", apple_problem: null })),
  watchUpdate: vi.fn(async (on: (s: unknown) => void) => {
    fake.send = on;
  }),
  checkForUpdate: vi.fn(async () => {}),
  installUpdate: vi.fn(),
  cancelUpdate: vi.fn(),
}));
vi.mock("./engine", () => ({
  savedEngine: () => "xterm",
  saveEngine: () => {},
  prepareEngine: () => Promise.resolve(),
  termOptions: () => ({ fontSize: 13, fontFamily: "Menlo", theme: {}, scrollback: 100, cursorBlink: false }),
}));

const NEW = { version: "0.2.0", notes: "- A badge for updates" };
const IDLE: UpdateState = { current: "0.1.0", supported: true, available: null, check: { state: "idle" }, install: { state: "idle" } };
const FOUND: UpdateState = { ...IDLE, available: NEW, check: { state: "done" } };

const send = (p: Partial<UpdateState> = {}) => act(async () => fake.send({ ...FOUND, ...p }));
const install = (install: UpdateState["install"]) => send({ install });

async function renderApp() {
  const r = render(<App />);
  await waitFor(() => expect(document.querySelectorAll(".ws-name")).toHaveLength(1));
  await act(async () => {});
  return r;
}
const badge = () => screen.queryByRole("button", { name: "Update 0.2.0" });
const question = () => screen.queryByRole("dialog");
const button = (name: string) => screen.queryByRole("button", { name });
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const press = (key: string) => {
  const at = document.activeElement!;
  fireEvent.keyDown(at, { key });
  fireEvent.keyUp(at, { key });
};
const ask = async () => {
  await renderApp();
  await send();
  click("Update 0.2.0");
};
const text = () => question()!.textContent;
const LOST = "What you wrote in the panel and didn't send is lost.";

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("the badge", () => {
  it("is_there_only_with_an_update", async () => {
    await renderApp();
    expect(badge()).toBeNull();
    await act(async () => fake.send(IDLE));
    expect(badge()).toBeNull();
    await send();
    expect(badge()!.closest(".sidebar-footer")).not.toBeNull();
    await act(async () => fake.send(IDLE));
    expect(badge()).toBeNull();
  });

  it("asks_only_on_a_click", async () => {
    await renderApp();
    await send();
    expect(question()).toBeNull();
    click("Update 0.2.0");
    expect(text()).toContain("Update cthux to 0.2.0? You have 0.1.0.");
    expect(text()).toContain("cthux closes and opens again. Your sessions keep running.");
    expect(text()).toContain("What's new");
    expect(question()!.querySelector("li")!.textContent).toBe("A badge for updates");
  });

  it("stands_in_the_main_area_with_the_left_menu_hidden", async () => {
    localStorage.setItem("cthux.sidebar", "hidden");
    await renderApp();
    await send();
    expect(badge()!.closest(".main")).not.toBeNull();
    // A row of its own, below what canvas, grid and full-size fill.
    expect(badge()!.closest(".main-content")).toBeNull();
    click("Update 0.2.0");
    expect(question()).not.toBeNull();
  });

  it("takes_no_focus_from_a_terminal", async () => {
    await renderApp();
    await send();
    expect(fireEvent.mouseDown(badge()!)).toBe(false);
  });

  it("is_not_there_and_nothing_breaks_if_watching_fails", async () => {
    vi.mocked(watchUpdate).mockRejectedValueOnce("unknown command");
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    await renderApp();
    expect(badge()).toBeNull();
    click("Settings");
    expect(screen.queryByText("Version")).toBeNull();
    expect(warn).toHaveBeenCalledWith("cthux: watch_update:", "unknown command");
    warn.mockRestore();
  });
});

describe("the version badge", () => {
  const version = () => screen.queryByRole("button", { name: "Version 0.1.0" });

  it("gives_way_to_an_update_and_comes_back", async () => {
    await renderApp();
    expect(version()).toBeNull();
    await act(async () => fake.send(IDLE));
    expect(version()!.textContent).toBe("0.1.0");
    expect(version()!.closest(".sidebar-footer")).not.toBeNull();
    await send();
    expect(version()).toBeNull();
    expect(badge()).not.toBeNull();
    await act(async () => fake.send(IDLE));
    expect(version()).not.toBeNull();
  });

  it("opens_the_settings", async () => {
    await renderApp();
    await act(async () => fake.send(IDLE));
    click("Version 0.1.0");
    expect(screen.queryByRole("dialog", { name: "Settings" })).not.toBeNull();
  });

  it("takes_no_focus_from_a_terminal", async () => {
    await renderApp();
    await act(async () => fake.send(IDLE));
    expect(fireEvent.mouseDown(version()!)).toBe(false);
  });

  it("is_there_in_a_build_that_does_not_update_itself", async () => {
    await renderApp();
    await act(async () => fake.send({ ...IDLE, supported: false }));
    expect(version()).not.toBeNull();
  });

  it("is_not_in_the_main_area_with_the_left_menu_hidden", async () => {
    localStorage.setItem("cthux.sidebar", "hidden");
    await renderApp();
    await act(async () => fake.send(IDLE));
    expect(document.querySelector(".main .version-badge, .main .update-row")).toBeNull();
  });
});

describe("the question", () => {
  it("later_has_the_focus_and_changes_nothing", async () => {
    await ask();
    expect(document.activeElement).toBe(button("Later"));
    click("Later");
    expect(question()).toBeNull();
    click("Update 0.2.0");
    press("Escape");
    expect(question()).toBeNull();
    expect(installUpdate).not.toHaveBeenCalled();
    expect(badge()).not.toBeNull();
  });

  it("update_shows_the_progress_and_cancel_stops_it", async () => {
    await ask();
    click("Update");
    expect(installUpdate).toHaveBeenCalledTimes(1);
    await install({ state: "loading", percent: 40 });
    expect(screen.getByRole("status").textContent).toBe("Loading… 40%");
    await install({ state: "loading", percent: null });
    expect(screen.getByRole("status").textContent).toBe("Loading…");
    expect(button("Later")).toBeNull();
    expect(button("Update")).toBeNull();
    click("Cancel");
    expect(cancelUpdate).toHaveBeenCalledTimes(1);
    await install({ state: "idle" });
    expect(question()).toBeNull();
    expect(badge()).not.toBeNull();
  });

  // The second click of a double click lands on Cancel, which stands where the button was.
  it.each(["Update", "Try again"])("a_double_click_on_%s_does_not_cancel", async (name) => {
    let now = 1000;
    const clock = vi.spyOn(performance, "now").mockImplementation(() => now);
    await ask();
    if (name === "Try again") {
      click("Update");
      await install({ state: "loading", percent: null });
      await install({ state: "failed", why: "No." });
    }
    fireEvent.click(button(name)!, { detail: 1 });
    await install({ state: "loading", percent: null });
    const overlay = () => document.querySelector(".overlay")!;
    now += 100;
    fireEvent.click(button("Cancel")!, { detail: 2 });
    // A first click, but too soon to be meant.
    fireEvent.click(button("Cancel")!, { detail: 1 });
    fireEvent.mouseDown(overlay(), { detail: 2 });
    now += 399;
    await install({ state: "loading", percent: 40 });
    fireEvent.click(button("Cancel")!, { detail: 1 });
    expect(cancelUpdate).not.toHaveBeenCalled();
    expect(question()).not.toBeNull();
    now += 1;
    // Still the second of a pair, however slow the pair.
    fireEvent.click(button("Cancel")!, { detail: 2 });
    expect(cancelUpdate).not.toHaveBeenCalled();
    fireEvent.click(button("Cancel")!, { detail: 1 });
    expect(cancelUpdate).toHaveBeenCalledTimes(1);
    expect(question()).toBeNull();
    clock.mockRestore();
  });

  it("the_keyboard_cancels_a_load_at_once", async () => {
    await ask();
    click("Update");
    await install({ state: "loading", percent: null });
    press("Enter");
    expect(cancelUpdate).toHaveBeenCalledTimes(1);
    expect(question()).toBeNull();
  });

  it("esc_cancels_a_load_also_after_update_by_key", async () => {
    await ask();
    press("Tab");
    expect(document.activeElement).toBe(button("Update"));
    press("Enter");
    expect(installUpdate).toHaveBeenCalledTimes(1);
    await install({ state: "loading", percent: null });
    press("Escape");
    expect(cancelUpdate).toHaveBeenCalledTimes(1);
    // What was on its way before the cancel.
    await install({ state: "loading", percent: 50 });
    await install({ state: "idle" });
    expect(question()).toBeNull();
  });

  it("there_is_no_way_out_while_installing", async () => {
    await ask();
    click("Update");
    await install({ state: "loading", percent: 100 });
    await install({ state: "installing" });
    expect(screen.getByRole("status").textContent).toBe("Installing…");
    press("Escape");
    fireEvent.click(button("Cancel")!);
    fireEvent.mouseDown(document.querySelector(".overlay")!);
    expect(question()).not.toBeNull();
    expect(cancelUpdate).not.toHaveBeenCalled();
  });

  it("is_open_after_a_reload_during_an_update", async () => {
    await renderApp();
    await install({ state: "loading", percent: 10 });
    expect(text()).toContain("Loading… 10%");
    await install({ state: "failed", why: "The download broke off." });
    expect(text()).toContain("The download broke off.");
  });

  it("a_failure_says_why_and_can_be_tried_again", async () => {
    await ask();
    click("Update");
    await install({ state: "loading", percent: null });
    await install({ state: "failed", why: "The download broke off." });
    expect(text()).toContain("The download broke off.");
    click("Try again");
    expect(installUpdate).toHaveBeenCalledTimes(2);
    await install({ state: "loading", percent: null });
    await install({ state: "failed", why: "Not allowed." });
    click("Close");
    expect(question()).toBeNull();
    expect(badge()).not.toBeNull();
    // The plain question again, also after another state with the old failure.
    click("Update 0.2.0");
    await install({ state: "failed", why: "Not allowed." });
    expect(text()).not.toContain("Not allowed.");
    expect(button("Later")).not.toBeNull();
    expect(button("Update")).not.toBeNull();
  });

  it("a_failure_with_nothing_offered_any_more_can_only_be_closed", async () => {
    await ask();
    click("Update");
    await install({ state: "loading", percent: null });
    await send({ available: null, install: { state: "failed", why: "There is no update any more." } });
    expect(text()).toContain("There is no update any more.");
    expect(button("Try again")).toBeNull();
    click("Close");
    expect(question()).toBeNull();
    expect(badge()).toBeNull();
  });

  it("closes_when_nothing_is_offered_any_more_and_stays_closed", async () => {
    await ask();
    await send({ available: null });
    expect(question()).toBeNull();
    await send();
    expect(question()).toBeNull();
  });

  it("shows_the_version_that_the_state_names", async () => {
    await ask();
    click("Update");
    await install({ state: "loading", percent: null });
    await send({ available: { version: "0.3.0", notes: "- newer" }, install: { state: "failed", why: "No." } });
    expect(text()).toContain("Update cthux to 0.3.0? You have 0.1.0.");
  });

  it("shortcuts_wait", async () => {
    await renderApp();
    await send();
    const newSession = () => fireEvent.keyDown(document.activeElement!, { key: "t", code: "KeyT", metaKey: true });
    click("Update 0.2.0");
    newSession();
    expect(document.querySelectorAll(".overlay")).toHaveLength(1);
    click("Later");
    newSession();
    expect(document.querySelectorAll(".overlay")).toHaveLength(1);
  });
});

// What was written outlives the test, as it outlives a closed panel: each has its own session and numbers.
describe("what an update would lose", () => {
  const session = (id: string, p: Partial<SessionInfo>): SessionInfo => ({
    id, name: id, agent: "claude", cwd: "/h", state: "needs_you", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
    parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
  });
  const asked = (number: number, steps: string[] = []): AskedQuestion => ({ number, text: "Is it blue?", steps, about: null, about_name: null, at: 1, stage: "open", context: null });
  const emit = (ev: Event) => act(async () => fake.emit(ev));
  /** The panel of the session, as ⌘J opens it. */
  const panel = async (s: SessionInfo, dialog?: DialogAsk) => {
    await renderApp();
    await emit({ type: "session_added", session: s });
    if (dialog) await emit({ type: "dialogs", session: s.id, dialogs: [{ id: 1, at: 1, background: false, said: null, cut: false, ask: dialog }] });
    await act(async () => void fireEvent.keyDown(document.body, { key: "j", code: "KeyJ", metaKey: true }));
  };
  const type = (name: string | RegExp, value: string) => fireEvent.change(screen.getByRole("textbox", { name }), { target: { value } });
  const tick = (role: "checkbox" | "radio", name: string | RegExp) => fireEvent.click(screen.getByRole(role, { name }));
  const lost = async () => {
    await send();
    click("Update 0.2.0");
    const there = text()!.includes(LOST);
    click("Later");
    return there;
  };
  const choice: DialogAsk = { kind: "choice", questions: [{ text: "Which one?", header: null, multiple: false, options: [{ label: "Blue", description: null }] }] };
  const permission: DialogAsk = { kind: "permission", tool: "Bash", note: null, warnings: [], detail: { kind: "command", command: "ls" } };

  it("an_answer_in_the_panel", async () => {
    await panel(session("answer", { asked: [asked(11)] }));
    type(/^Answer:/, "  \n");
    expect(await lost()).toBe(false);
    type(/^Answer:/, "half");
    expect(await lost()).toBe(true);
  });

  it("an_answer_to_a_question_in_plain_text", async () => {
    await panel(session("plain", { question: { line: "Is it blue?", text: "Is it blue?", context: null } }));
    type(/^Answer:/, "half");
    expect(await lost()).toBe(true);
  });

  it("not_an_answer_to_a_question_that_was_answered_elsewhere", async () => {
    const s = session("elsewhere", { asked: [asked(12)] });
    await panel(s);
    type(/^Answer:/, "half");
    await emit({ type: "session_updated", session: { ...s, asked: [], state: "idle" } });
    expect(await lost()).toBe(false);
  });

  it("not_an_answer_to_a_session_that_has_ended", async () => {
    await panel(session("ended", { asked: [asked(13)] }));
    type(/^Answer:/, "half");
    await emit({ type: "session_removed", id: "ended" });
    expect(await lost()).toBe(false);
  });

  it("a_signoff_remark_but_no_ticks", async () => {
    const s = session("signoff", { asked: [asked(14, ["Open it"])] });
    await panel(s);
    tick("checkbox", "Tried: Open it");
    expect(await lost()).toBe(false);
    type("What isn't right?", "  ");
    expect(await lost()).toBe(false);
    type("What isn't right?", "The colour");
    expect(await lost()).toBe(true);
    await emit({ type: "session_updated", session: { ...s, asked: [] } });
    expect(await lost()).toBe(false);
  });

  it("the_reason_in_a_dialog", async () => {
    const s = session("reason", { dialogs: 1 });
    await panel(s, permission);
    type("Why not?", "  ");
    expect(await lost()).toBe(false);
    type("Why not?", "Not there");
    expect(await lost()).toBe(true);
    await emit({ type: "dialogs", session: s.id, dialogs: [] });
    expect(await lost()).toBe(false);
  });

  it("something_else_in_a_dialog_but_no_picks", async () => {
    await panel(session("choice", { dialogs: 1 }), choice);
    tick("radio", "Blue");
    expect(await lost()).toBe(false);
    tick("radio", "Something else");
    expect(await lost()).toBe(false);
    type("Something else: Which one?", "Green");
    expect(await lost()).toBe(true);
  });
});

describe("Settings", () => {
  const open = async (p: Partial<UpdateState> = {}) => {
    await renderApp();
    await act(async () => fake.send({ ...IDLE, ...p }));
    click("Settings");
  };
  const settings = () => screen.getByRole("dialog", { name: "Settings" });
  const line = () => within(settings()).getByRole("status").textContent;

  it("shows_the_version_and_checks", async () => {
    await open();
    expect(settings().textContent).toContain("Version");
    expect(settings().textContent).toContain("0.1.0");
    expect(line()).toBe("");
    click("Check for updates");
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  it("says_how_the_check_went", async () => {
    await open();
    const state = async (p: Partial<UpdateState>) => act(async () => fake.send({ ...IDLE, ...p }));
    await state({ check: { state: "checking" } });
    expect(line()).toBe("Checking…");
    await state({ check: { state: "done" } });
    expect(line()).toBe("cthux is up to date.");
    await state({ check: { state: "failed", why: "No network." } });
    expect(line()).toBe("Couldn't check: No network.");
    await state({ check: { state: "done" }, available: NEW });
    expect(line()).toBe("0.2.0 is available.");
    expect(button("Check for updates")).toBeNull();
    // A check that fails by itself takes nothing away.
    await state({ check: { state: "failed", why: "No network." }, available: NEW });
    expect(line()).toBe("0.2.0 is available.");
  });

  it("a_click_shows_a_spinner_long_enough_to_see_and_then_the_result", async () => {
    await open({ check: { state: "done" } });
    vi.useFakeTimers();
    try {
      const spinner = () => settings().querySelector(".spinner");
      const after = (ms: number) => act(async () => vi.advanceTimersByTime(ms));
      expect(spinner()).toBeNull();
      click("Check for updates");
      expect(spinner()).not.toBeNull();
      expect(line()).toBe("Checking…");
      // The answer is there at once.
      await act(async () => fake.send({ ...IDLE, check: { state: "checking" } }));
      await act(async () => fake.send({ ...IDLE, check: { state: "done" }, available: NEW }));
      await after(699);
      expect(spinner()).not.toBeNull();
      click("Check for updates");
      expect(checkForUpdate).toHaveBeenCalledTimes(1);
      await after(1);
      expect(spinner()).toBeNull();
      expect(line()).toBe("0.2.0 is available.");
    } finally {
      vi.useRealTimers();
    }
  });

  it("the_spinner_stays_while_the_check_takes", async () => {
    await open();
    vi.useFakeTimers();
    try {
      click("Check for updates");
      await act(async () => fake.send({ ...IDLE, check: { state: "checking" } }));
      await act(async () => vi.advanceTimersByTime(5000));
      expect(settings().querySelector(".spinner")).not.toBeNull();
      await act(async () => fake.send({ ...IDLE, check: { state: "failed", why: "No network." } }));
      expect(settings().querySelector(".spinner")).toBeNull();
      expect(line()).toBe("Couldn't check: No network.");
    } finally {
      vi.useRealTimers();
    }
  });

  it("update_leads_to_the_question", async () => {
    await open({ available: NEW });
    click("Update…");
    await act(async () => {});
    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
    expect(text()).toContain("Update cthux to 0.2.0? You have 0.1.0.");
    expect(document.activeElement).toBe(button("Later"));
  });

  it("a_build_that_does_not_update_itself", async () => {
    await open({ supported: false });
    expect(settings().textContent).toContain("0.1.0");
    expect(settings().textContent).toContain("This build doesn't update itself.");
    expect(button("Check for updates")).toBeNull();
    expect(button("Update…")).toBeNull();
  });
});
