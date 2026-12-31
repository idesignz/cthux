// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setTitle } from "./bridge";
import type { Briefs } from "./briefs";
import { normalizeBrief, normalizeSession, type BriefInfo, type SessionInfo } from "./protocol";
import { SessionList } from "./SessionList";
import { autoTitle, EditableName, RenameContext, titleOf, TitlesContext, useTitles } from "./titles";

vi.mock("./bridge", () => ({
  isCreateError: (e: unknown) => typeof e === "object" && e !== null && "code" in e,
  setTitle: vi.fn(async () => {}),
}));

const sess = (id: string, title: string | null = null): SessionInfo =>
  normalizeSession({ id, name: id, agent: "claude", cwd: "/h", state: "idle", socket: "/s", agent_session_id: null, workspace: "w", title } as SessionInfo);
const brief = (session: string, p: Partial<BriefInfo>) => normalizeBrief({ session, ...p } as BriefInfo);
const issue = (title: string) => ({ key: "#7", title }) as unknown as BriefInfo["issue"];
const WS = [{ id: "w", name: "Shop", folder: "/h", tidy: true }];

const failed = vi.fn();
function Host({ sessions, briefs, where = "canvas" }: { sessions: SessionInfo[]; briefs: Briefs; where?: string }) {
  const { titles, rename, menu } = useTitles(sessions, briefs, where, failed);
  return (
    <TitlesContext value={titles}>
      <RenameContext value={rename}>
        <textarea aria-label="terminal" />
        <SessionList workspaces={WS} sessions={sessions} selected="w" session={null} onSelect={() => {}} onRemove={() => {}} onGoTo={() => {}} />
        <header onContextMenu={(e) => rename.menu(e, "a", "canvas")}>{sessions[0] && <EditableName session={sessions[0]} />}</header>
        {menu}
      </RenameContext>
    </TitlesContext>
  );
}
const AUTO: Briefs = new Map([["a", brief("a", { name: "PDF layout" })]]);
const show = (sessions = [sess("a")], briefs: Briefs = AUTO) => {
  const r = render(<Host sessions={sessions} briefs={briefs} />);
  terminal().focus();
  return (s = sessions, b = briefs, where?: string) => r.rerender(<Host sessions={s} briefs={b} where={where} />);
};
const terminal = () => screen.getByLabelText("terminal");
const row = () => document.querySelector<HTMLElement>(".sess")!;
const field = () => screen.queryByRole<HTMLInputElement>("textbox", { name: "Title of a" });
const item = () => screen.queryByRole("menuitem", { name: "Rename…" });
const openField = () => {
  fireEvent.contextMenu(row());
  fireEvent.click(item()!);
};
const type = (value: string) => fireEvent.change(field()!, { target: { value } });
const key = (key: string, more: object = {}) => {
  const at = document.activeElement!;
  const went = fireEvent.keyDown(at, { key, code: key, ...more });
  fireEvent.keyUp(document.activeElement!, { key, code: key });
  return went;
};

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("the title", () => {
  it("is_the_users_words_or_else_what_the_brief_says", () => {
    expect(autoTitle(undefined)).toBeNull();
    expect(autoTitle(brief("a", { issue: issue("Export as PDF") }))).toBe("Export as PDF");
    expect(autoTitle(brief("a", { issue: issue("Export as PDF"), name: "PDF" }))).toBe("PDF");
    expect(titleOf(sess("a", "mine"), AUTO.get("a"))).toBe("mine");
    expect(titleOf(sess("a"), AUTO.get("a"))).toBe("PDF layout");
    expect(titleOf(sess("a"), null)).toBeNull();
    expect(titleOf(sess("a"), brief("a", { name: "a" }))).toBeNull();
  });

  it("stands_in_the_list_beside_the_name_which_stays", () => {
    const again = show();
    expect(row().querySelector(".sess-name")!.textContent).toBe("a");
    expect(row().querySelector(".sess-title")!.textContent).toBe("PDF layout");
    expect(row().title).toContain("PDF layout");
    again([sess("a", "mine")]);
    expect(row().querySelector(".sess-title")!.textContent).toBe("mine");
    again([sess("a")], new Map());
    expect(row().querySelector(".sess-title")).toBeNull();
  });
});

describe("renaming", () => {
  it("enter_saves_and_gives_the_keyboard_back", () => {
    show();
    openField();
    expect(field()!.value).toBe("PDF layout");
    expect(document.activeElement).toBe(field());
    type("  my words ");
    key("Enter");
    expect(setTitle).toHaveBeenCalledExactlyOnceWith("a", "my words");
    expect(field()).toBeNull();
    expect(document.activeElement).toBe(terminal());
  });

  it("the_enter_held_down_is_not_typed_into_the_terminal", () => {
    show();
    openField();
    type("x");
    fireEvent.keyDown(field()!, { key: "Enter", code: "Enter" });
    expect(document.activeElement).toBe(terminal());
    expect(fireEvent.keyDown(terminal(), { key: "Enter", code: "Enter", repeat: true })).toBe(false);
  });

  it("esc_saves_nothing", () => {
    show();
    openField();
    type("x");
    key("Escape");
    expect(setTitle).not.toHaveBeenCalled();
    expect(field()).toBeNull();
    expect(document.activeElement).toBe(terminal());
  });

  it("a_click_elsewhere_saves_and_leaves_the_keyboard_there", () => {
    show();
    openField();
    type("x");
    act(() => row().ownerDocument.querySelector<HTMLElement>(".title-edit")!.focus());
    expect(setTitle).toHaveBeenCalledExactlyOnceWith("a", "x");
    expect(document.activeElement).not.toBe(terminal());
  });

  it("empty_or_the_automatic_text_brings_the_automatic_title_back", () => {
    for (const text of [" ", "PDF layout"]) {
      show([sess("a", "mine")]);
      openField();
      type(text);
      key("Enter");
      expect(setTitle).toHaveBeenLastCalledWith("a", null);
      cleanup();
    }
    expect(setTitle).toHaveBeenCalledTimes(2);
  });

  it("nothing_changed_saves_nothing_also_if_the_brief_changed_meanwhile", () => {
    const again = show();
    openField();
    again(undefined, new Map([["a", brief("a", { name: "Other" })]]));
    expect(field()!.value).toBe("PDF layout");
    key("Enter");
    expect(setTitle).not.toHaveBeenCalled();
  });

  it("an_enter_that_ends_a_composition_does_not_save", () => {
    show();
    openField();
    type("x");
    key("Enter", { keyCode: 229 });
    expect(field()).not.toBeNull();
    expect(setTitle).not.toHaveBeenCalled();
  });

  it("keys_go_nowhere_else", () => {
    show();
    openField();
    const heard = vi.fn();
    window.addEventListener("keydown", heard);
    for (const k of ["ArrowLeft", " ", "Delete", "a"]) key(k);
    expect(heard).not.toHaveBeenCalled();
    window.removeEventListener("keydown", heard);
  });

  it("the_field_goes_with_its_session_and_the_keyboard_goes_back", () => {
    const again = show();
    openField();
    type("x");
    again([]);
    expect(field()).toBeNull();
    expect(document.activeElement).toBe(terminal());
    expect(setTitle).not.toHaveBeenCalled();
  });

  it("the_field_does_not_wait_in_a_view_that_was_left", () => {
    const again = show();
    openField();
    again(undefined, undefined, "grid");
    expect(field()).toBeNull();
  });

  it("says_why_it_failed", async () => {
    vi.mocked(setTitle).mockRejectedValueOnce({ code: "bad_request", message: "no session" });
    show();
    openField();
    type("x");
    key("Enter");
    await act(async () => {});
    expect(failed).toHaveBeenCalledExactlyOnceWith("Couldn't rename a", "no session");
  });

  it("a_terminals_name_on_the_canvas_opens_the_field_by_double_click_and_button", () => {
    show();
    const header = document.querySelector("header")!;
    fireEvent.doubleClick(header.querySelector(".node-name")!);
    expect(header.contains(field())).toBe(true);
    key("Escape");
    fireEvent.click(screen.getByRole("button", { name: "Rename a" }));
    expect(header.contains(field())).toBe(true);
    // Only there, although the list shows the session, too.
    expect(row().querySelector("input")).toBeNull();
  });
});

describe("the menu", () => {
  it("esc_and_a_press_elsewhere_close_it", () => {
    show();
    expect(fireEvent.contextMenu(row())).toBe(false);
    expect(document.activeElement).toBe(item());
    key("Escape");
    expect(item()).toBeNull();
    expect(document.activeElement).toBe(terminal());
    fireEvent.contextMenu(row());
    fireEvent.pointerDown(document.body);
    expect(item()).toBeNull();
  });

  it("leaves_a_text_field_its_own_menu", () => {
    show();
    fireEvent.doubleClick(document.querySelector("header .node-name")!);
    expect(fireEvent.contextMenu(field()!)).toBe(true);
    expect(item()).toBeNull();
  });
});
