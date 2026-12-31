// @vitest-environment jsdom
import { act, cleanup, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { attach, detach } from "./bridge";
import type { TermOptions } from "./engine";
import { Grid, type GridHandle } from "./Grid";
import { LEAD_COLORS } from "./leadColors";
import type { SessionInfo, WorkspaceInfo } from "./protocol";

vi.mock("./bridge", () => ({
  isCreateError: () => false,
  attach: vi.fn(async () => 1),
  detach: vi.fn(),
  termInput: vi.fn(),
  termResize: vi.fn(),
  termAck: vi.fn(),
  inputSeen: vi.fn(async () => {}),
  clipboardWrite: vi.fn(),
  openLink: vi.fn(),
}));

/** The hosts whose terminal took the focus, in turn. */
const focused = vi.hoisted(() => [] as (string | null)[]);
vi.mock("./engine", () => ({
  createTerminal: () => {
    let host: HTMLElement;
    return {
      engine: "xterm",
      cols: 80,
      rows: 24,
      open(h: HTMLElement) {
        host = h;
        h.innerHTML = `<div class="term-engine"><div><textarea></textarea></div></div>`;
      },
      fit() {},
      write(_d: Uint8Array, parsed?: () => void) {
        parsed?.();
      },
      paste() {},
      focus() {
        focused.push(host.closest("[data-session-drop]")!.getAttribute("data-session-drop"));
        host.querySelector("textarea")!.focus();
      },
      hasSelection: () => false,
      getSelection: () => "",
      onData: () => ({ dispose() {} }),
      onResize: () => ({ dispose() {} }),
      setKeyHandler() {},
      setLinkHandler() {},
      dispose() {},
    };
  },
}));

const sess = (id: string, p: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "shell", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent: null, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...p,
});

const HOME: WorkspaceInfo = { id: "default", name: "Home", folder: "/h", tidy: false };
const TERM = { engine: "xterm" as const, options: { theme: { background: "#000" } } as unknown as TermOptions };

/** The observer of the grid's tiles, which jsdom hasn't. */
let observer: { report: (id: string, near: boolean) => Promise<void>; options?: IntersectionObserverInit };
class Observer {
  constructor(cb: IntersectionObserverCallback, options?: IntersectionObserverInit) {
    observer = {
      options,
      report: (id, isIntersecting) => act(async () => cb([{ target: tile(id), isIntersecting } as unknown as IntersectionObserverEntry], this as unknown as IntersectionObserver)),
    };
  }
  observe() {}
  unobserve() {}
  disconnect() {}
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-session-drop="${id}"]`)!;
const header = (id: string) => tile(id).querySelector<HTMLElement>(".live-header")!;
const scroller = () => document.querySelector<HTMLElement>(".grid-scroll")!;
const attached = () => vi.mocked(attach).mock.calls.map((c) => c[0]);
const intoView = vi.fn();

function show(sessions: SessionInfo[], more: Partial<Parameters<typeof Grid>[0]> = {}) {
  const ref = createRef<GridHandle>();
  const props = {
    ref, workspace: HOME, sessions, perRow: 3, selected: null, term: TERM, active: true, briefs: new Map(), briefFor: null, onBrief: vi.fn(),
    scroll: { current: 0 }, waiting: null, onNext: vi.fn(), onSelect: vi.fn(), onFull: vi.fn(), onGoTo: vi.fn(), onBack: vi.fn(), onAppAction: vi.fn(),
  };
  const r = render(<Grid {...props} {...more} />);
  return { ...props, again: (p: typeof more) => act(async () => r.rerender(<Grid {...props} {...more} {...p} />)) };
}

beforeEach(() => {
  vi.clearAllMocks();
  focused.length = 0;
  vi.stubGlobal("IntersectionObserver", Observer);
  Element.prototype.scrollIntoView = intoView;
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("shows_every_session_of_the_workspace_in_the_menus_order", () => {
  show([sess("late", { created_at: 3 }), sess("far", { workspace: "b" }), sess("kid", { parent: "early", created_at: 4 }), sess("early", { created_at: 1 })]);
  expect(screen.getAllByRole("group").map((t) => t.getAttribute("aria-label"))).toEqual(["early", "kid", "late"]);
});

it("puts_so_many_in_a_row_at_most", async () => {
  const many = ["a", "b", "c", "d"].map((id) => sess(id));
  const { again } = show(many);
  const columns = () => document.querySelector<HTMLElement>(".grid-tiles")!.style.getPropertyValue("--per-row");
  expect(columns()).toBe("3");
  await again({ sessions: [...many.slice(0, 2), sess("far", { workspace: "b" })] });
  expect(columns()).toBe("2");
  await again({ sessions: [] });
  expect(columns()).toBe("1");
});

it("a_terminal_connects_when_its_tile_comes_near_and_stays", async () => {
  show([sess("a"), sess("b")]);
  await act(async () => {});
  expect(attached()).toEqual([]);
  expect(observer.options?.root).toBe(scroller());
  await observer.report("b", true);
  expect(attached()).toEqual(["b"]);
  await observer.report("b", false);
  expect(detach).not.toHaveBeenCalled();
  expect(tile("b").querySelector(".term-host")).not.toBeNull();
});

it("the_selected_one_connects_at_once", async () => {
  show([sess("a"), sess("b")], { selected: "b" });
  await act(async () => {});
  expect(attached()).toEqual(["b"]);
  expect(focused).toEqual(["b"]);
});

it("tiles_have_their_orchestrators_color", () => {
  show([sess("lead", { orchestrator: true, agent: "claude" }), sess("kid", { parent: "lead" }), sess("alone")]);
  const color = (id: string) => tile(id).style.getPropertyValue("--lead");
  expect([color("lead"), color("kid"), color("alone")]).toEqual([LEAD_COLORS[0], LEAD_COLORS[0], ""]);
  expect(header("kid").title).toContain("Led by lead");
  expect(header("lead").title).not.toContain("Led by");
});

it("a_press_selects_and_beside_the_tiles_deselects", () => {
  const { onSelect } = show([sess("a")]);
  fireEvent.mouseDown(header("a"));
  expect(onSelect.mock.calls).toEqual([["a"]]);
  fireEvent.mouseDown(tile("a").querySelector(".live-body")!);
  expect(onSelect.mock.calls).toEqual([["a"], ["a"]]);
  fireEvent.mouseDown(document.querySelector(".grid-tiles")!);
  expect(onSelect.mock.lastCall).toEqual([null]);
});

it("full_size_by_button_and_by_double_click", () => {
  const { onFull, onSelect } = show([sess("a")]);
  const button = screen.getByRole("button", { name: "Full-size" });
  fireEvent.mouseDown(button);
  fireEvent.click(button);
  expect(onSelect).not.toHaveBeenCalled();
  fireEvent.doubleClick(header("a"));
  expect(onFull.mock.calls).toEqual([["a"], ["a"]]);
  fireEvent.doubleClick(button);
  fireEvent.doubleClick(tile("a").querySelector(".live-body")!);
  expect(onFull).toHaveBeenCalledTimes(2);
});

it("only_the_terminal_in_use_keeps_the_keyboard", async () => {
  const { again } = show([sess("a")], { selected: "a" });
  await act(async () => {});
  expect(tile("a").contains(document.activeElement)).toBe(true);
  expect(tile("a").querySelector(".live-body")!.classList.contains("nowheel")).toBe(true);
  await again({ selected: null });
  expect(document.activeElement).toBe(document.body);
  expect(tile("a").querySelector(".live-body")!.classList.contains("nowheel")).toBe(false);
});

it("show_scrolls_and_selects", async () => {
  const { ref, onSelect, again } = show([sess("a"), sess("c")]);
  intoView.mockClear();
  act(() => ref.current!.show("c"));
  expect(intoView.mock.instances).toEqual([tile("c")]);
  expect(intoView).toHaveBeenCalledWith({ block: "nearest" });
  expect(onSelect).toHaveBeenCalledWith("c");
  await again({ selected: "c" });
  expect(focused).toEqual(["c"]);
  await act(async () => ref.current!.show("c"));
  expect(focused).toEqual(["c", "c"]);
});

it("comes_back_where_it_was", () => {
  const scroll = { current: 300 };
  show([sess("a")], { scroll });
  expect(scroller().scrollTop).toBe(300);
  scroller().scrollTop = 500;
  fireEvent.scroll(scroller());
  expect(scroll.current).toBe(500);
});

it("done_is_dimmed_and_needs_you_marked", () => {
  show([sess("a", { done: true }), sess("b", { state: "needs_you" })]);
  expect(tile("a").classList.contains("done")).toBe(true);
  expect(tile("b").classList.contains("needs_you")).toBe(true);
});

it("a_brief_opens_beside_the_tiles", async () => {
  const { again } = show([sess("a")]);
  expect(screen.queryByRole("complementary", { name: "Brief" })).toBeNull();
  await again({ briefFor: "a" });
  expect(screen.getByRole("complementary", { name: "Brief" })).toBeTruthy();
});

it("says_when_there_is_nothing", () => {
  const { onBack } = show([]);
  expect(screen.getByText("No sessions in this workspace.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Back to canvas" }));
  expect(onBack).toHaveBeenCalled();
});

it("show_closes_the_brief_that_could_cover_the_terminal", () => {
  const { ref, onBrief } = show([sess("a"), sess("c")], { briefFor: "a" });
  act(() => ref.current!.show("c"));
  expect(onBrief.mock.calls).toEqual([[null]]);
});

it("a_press_on_the_header_in_use_gives_the_keyboard_back", async () => {
  show([sess("a")], { selected: "a" });
  await act(async () => {});
  (document.activeElement as HTMLElement).blur();
  fireEvent.mouseDown(header("a"));
  await act(async () => {});
  expect(focused).toEqual(["a", "a"]);
});

it("closing_the_brief_gives_the_keyboard_back_to_the_terminal_in_use", async () => {
  const { onBrief } = show([sess("a")], { selected: "a", briefFor: "a" });
  await act(async () => {});
  (document.activeElement as HTMLElement).blur();
  fireEvent.click(screen.getByRole("button", { name: "close" }));
  await act(async () => {});
  expect(onBrief).toHaveBeenCalledWith(null);
  expect(focused).toEqual(["a", "a"]);
});

it("a_terminal_that_gets_the_keyboard_by_tab_is_selected", async () => {
  const { onSelect } = show([sess("a"), sess("b")], { selected: "a" });
  await observer.report("b", true);
  // One terminal a frame.
  await waitFor(() => expect(attached()).toContain("b"));
  act(() => tile("b").querySelector("textarea")!.focus());
  expect(onSelect.mock.calls).toEqual([["b"]]);
});

it("a_press_on_the_scrollbar_keeps_the_terminal_in_use", () => {
  const { onSelect } = show([sess("a")], { selected: "a" });
  Object.defineProperty(scroller(), "clientWidth", { value: 500 });
  const at = (offsetX: number) => {
    const e = createEvent.mouseDown(scroller());
    Object.defineProperty(e, "offsetX", { value: offsetX });
    fireEvent(scroller(), e);
  };
  at(505);
  expect(onSelect).not.toHaveBeenCalled();
  at(400);
  expect(onSelect).toHaveBeenCalledWith(null);
});

it("a_nested_orchestrator_says_who_leads_it", () => {
  show([sess("lead", { orchestrator: true }), sess("sub", { parent: "lead", orchestrator: true })]);
  expect(header("sub").title).toContain("Led by lead");
});

it("a_press_before_the_terminal_is_there_does_not_take_the_keyboard_from_it", async () => {
  show([sess("a")]);
  const body = tile("a").querySelector(".live-body")!;
  // Prevented: the browser would move the focus after the terminal has taken it.
  expect(fireEvent.mouseDown(body)).toBe(false);
  await observer.report("a", true);
  expect(fireEvent.mouseDown(body.querySelector("textarea")!)).toBe(true);
});

it("a_press_on_the_edge_of_a_terminal_gives_it_the_keyboard", async () => {
  show([sess("a")], { selected: "a" });
  await act(async () => {});
  for (const edge of [".live-body", ".term-host", ".term-engine"]) {
    (document.activeElement as HTMLElement).blur();
    expect(fireEvent.mouseDown(tile("a").querySelector(edge)!), edge).toBe(false);
    expect(tile("a").contains(document.activeElement), edge).toBe(true);
  }
});
