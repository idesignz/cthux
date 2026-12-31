// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { acceptSuggestion, dismissSuggestion, openAppleIntelligence, openLink, refreshBrief, unlinkIssue } from "./bridge";
import { AppleContext, BriefPanel } from "./BriefPanel";
import type { BriefView, ChildRow } from "./briefs";
import { PanelContext } from "./panel";
import { normalizeBrief, type BriefInfo, type IssueRef, type SessionInfo } from "./protocol";

vi.mock("./bridge", () => ({
  watchUpdate: vi.fn(async () => {}),
  checkForUpdate: vi.fn(),
  installUpdate: vi.fn(),
  cancelUpdate: vi.fn(),
  acceptSuggestion: vi.fn(async () => {}),
  openAppleIntelligence: vi.fn(async () => {}),
  dismissSuggestion: vi.fn(async () => {}),
  openLink: vi.fn(),
  refreshBrief: vi.fn(async () => {}),
  unlinkIssue: vi.fn(async () => {}),
}));

const answer = vi.fn();
const NOW = new Date(2026, 11, 23, 15, 0).getTime();
const at = (day: number, h: number, m: number) => new Date(2026, 11, day, h, m).getTime();

const sess = (id: string, over: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default", parent: null,
  position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [], ...over,
});
const issue = (n: number, title = `Issue ${n}`, over: Partial<IssueRef> = {}): IssueRef => ({ key: `#${n}`, title, url: `https://tracker.example/issues/${n}`, open: true, ...over });
const view = (b: Omit<BriefInfo, "session">, children: ChildRow[] = []): BriefView => ({ brief: normalizeBrief({ session: "s", ...b }), children });

const openSettings = vi.fn();

function show(session: SessionInfo, v: BriefView | null, problem: string | null = null) {
  const p = { onClose: vi.fn(), onShow: vi.fn(), onOpenTerminal: vi.fn() };
  const el = (s: SessionInfo, w: BriefView | null) => (
    <PanelContext value={{ open: vi.fn(), answer }}>
      <AppleContext value={{ problem, openSettings }}>
        <BriefPanel session={s} view={w} {...p} />
      </AppleContext>
    </PanelContext>
  );
  const r = render(el(session, v));
  return { ...p, again: (s: SessionInfo, w: BriefView | null) => r.rerender(el(s, w)) };
}
const panel = () => screen.getByRole("complementary", { name: "Brief" });
const button = (name: string) => within(panel()).getByRole("button", { name });
const parts = () => [...panel().querySelectorAll("h3")].map((h) => h.textContent);
/** The part under heading `title`. */
const part = (title: string) => within(panel()).getByRole("heading", { level: 3, name: title }).parentElement!;
const title = () => within(panel()).getByRole("heading", { level: 2 }).textContent;

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers({ toFake: ["Date"], now: NOW });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("without Apple's model", () => {
  const OFF = "Turn on Apple Intelligence in System Settings.";
  const PART = "What it's about";

  it("off: says so, and leads to both settings", () => {
    show(sess("s"), view({ issue: issue(1) }), OFF);
    expect(part(PART).textContent).toContain(`${OFF} It writes this summary.`);
    fireEvent.click(button("open System Settings"));
    expect(openAppleIntelligence).toHaveBeenCalledOnce();
    fireEvent.click(button("choose Claude instead"));
    expect(openSettings).toHaveBeenCalledOnce();
  });

  it("getting ready: there is nothing to turn on", () => {
    show(sess("s"), view({ issue: issue(1) }), "Apple Intelligence is still getting ready.");
    expect(part(PART).textContent).toContain("Apple Intelligence is still getting ready.");
    expect(within(panel()).queryByRole("button", { name: "open System Settings" })).toBeNull();
    button("choose Claude instead");
  });

  it("nothing where it wouldn't help", () => {
    show(sess("s"), view({ issue: issue(1) }), "This Mac doesn't support Apple Intelligence.");
    expect(parts()).not.toContain(PART);
    cleanup();
    // Written before it was turned off.
    show(sess("s"), view({ issue: issue(1), about: "A page." }), OFF);
    expect(part(PART).textContent).toBe(`${PART}A page.`);
    cleanup();
    // The session has no task yet.
    show(sess("s"), null, OFF);
    expect(parts()).toEqual([]);
  });
});

describe("the brief panel", () => {
  it("parts_in_order_and_empty_ones_left_out", () => {
    const kid: ChildRow = { session: sess("k", { name: "orders", state: "working" }), label: "#803 Orders", line: "Bash npm test" };
    const { again } = show(
      sess("s", { name: "landing", state: "needs_you" }),
      view(
        {
          issue: issue(799, "New public landing page", { subs: { done: 8, total: 12 } }),
          name: "Landing page",
          about: "A public page that wins new customers.",
          questions: [{ text: "Which one?" }],
          report: { text: "The hero is done.", at: at(23, 14, 3) },
          so_far: [{ text: "The hero is done.", at: at(23, 14, 3) }, { text: "The worktree is ready.", at: at(22, 9, 5) }],
          written_at: at(23, 14, 3),
          written_by: "apple",
        },
        [kid],
      ),
    );
    expect(parts()).toEqual(["Needs you", "What it's about", "Now", "Sessions", "So far"]);
    expect(panel().querySelector("header")!.textContent).toContain("landing · needs you");
    // The issue's own title, not the short name.
    expect(title()).toBe("#799 ↗ New public landing page");
    expect(part("What it's about").textContent).toContain("A public page that wins new customers.");
    // Now starts with the issue's progress, then the report's own words and their time.
    expect(part("Now").textContent).toMatch(/^Now8 of 12 sub-issues closed.*The hero is done\..*last report, 14:03$/);
    expect(within(part("Sessions")).getByRole("button").textContent).toMatch(/#803 Orders.*orders.*Bash npm test/);
    // A child's state is named, not only drawn.
    expect(within(part("Sessions")).getByRole("img", { name: "working" }).classList.contains("eye")).toBe(true);
    // Now has the newest line already.
    expect([...part("So far").querySelectorAll("li")].map((l) => l.textContent)).toEqual(["22 Dec The worktree is ready."]);
    const written = within(panel()).getByText("Written 14:03");
    expect(written.title).toBe("Written by Apple Intelligence from the issue.");

    // Without them: no headings, no time, and nothing to unlink.
    again(sess("s", { name: "landing" }), view({ name: "Fix the tests" }));
    expect(parts()).toEqual([]);
    expect(title()).toBe("Fix the tests");
    expect(within(panel()).queryByText(/^Written/)).toBeNull();
    expect(within(panel()).queryByRole("button", { name: "unlink" })).toBeNull();
    expect(button("refresh")).toBeTruthy();
    expect(button("open terminal")).toBeTruthy();
  });

  it("the_activity_stands_in_now_only_while_it_works", () => {
    const b = view({ report: { text: "Half of it is done.", at: NOW } });
    const { again } = show(sess("s", { state: "working", activity: "Bash npm test" }), b);
    expect(part("Now").textContent).toMatch(/^NowBash npm test.*Half of it is done\./);
    again(sess("s", { state: "idle", activity: "Bash npm test" }), b);
    expect(part("Now").textContent).not.toContain("npm test");
    // Before the first report there is no Now.
    again(sess("s", { state: "working", activity: "Bash npm test" }), view({ issue: issue(1, "t", { subs: { done: 1, total: 2 } }) }));
    expect(parts()).toEqual([]);
  });

  it("so_far_gives_way_to_done", () => {
    const b = { report: { text: "Hero.", at: NOW }, so_far: [{ text: "Hero.", at: NOW }, { text: "Cards.", at: NOW }] };
    const { again } = show(sess("s"), view(b));
    expect(parts()).toEqual(["Now", "So far"]);
    again(sess("s"), view({ ...b, done: ["Hero with login", "Four cards"], next: ["The PR"] }));
    expect(parts()).toEqual(["Now", "Done", "Next"]);
    expect([...part("Done").querySelectorAll("li")].map((l) => l.textContent)).toEqual(["Hero with login", "Four cards"]);
    again(sess("s"), view({ ...b, next: ["The PR"] }));
    expect(parts()).toEqual(["Now", "Next"]);
  });

  it("no_line_twice", () => {
    const lines = () => [...part("So far").querySelectorAll("li span")].map((l) => l.textContent);
    const earlier = { text: "The worktree is ready.", at: NOW };
    const newest = (text: string) => ({ text, at: NOW });
    const { again } = show(sess("s"), view({ report: newest("The hero is done."), so_far: [newest("The hero is done."), earlier] }));
    expect(lines()).toEqual(["The worktree is ready."]);
    // With or without the full stop, on either side.
    again(sess("s"), view({ report: newest("The hero is done\n"), so_far: [newest("The hero is done."), earlier] }));
    expect(lines()).toEqual(["The worktree is ready."]);
    again(sess("s"), view({ report: newest("The hero is done."), so_far: [newest("The hero is done"), earlier] }));
    expect(lines()).toEqual(["The worktree is ready."]);
    // Nothing else to show: no part.
    again(sess("s"), view({ report: newest("The hero is done."), so_far: [newest("The hero is done.")] }));
    expect(parts()).toEqual(["Now"]);
    // Now shows only the end of it, or something else.
    again(sess("s"), view({ report: newest("The hero is done.\n\nThe cards come next."), so_far: [newest("The hero is done."), earlier] }));
    expect(lines()).toEqual(["The hero is done.", "The worktree is ready."]);
    again(sess("s"), view({ report: newest("The hero is done. The cards come next."), so_far: [newest("The hero is done."), earlier] }));
    expect(lines()).toEqual(["The hero is done.", "The worktree is ready."]);
    // An earlier line with the same words is another report.
    again(sess("s"), view({ report: newest("Pushed."), so_far: [newest("The hero is done."), newest("Pushed.")] }));
    expect(lines()).toEqual(["The hero is done.", "Pushed."]);
  });

  it("needs_you_word_for_word_with_choices", () => {
    const questions = [
      { text: "Should the old address\nlead to the new page?", choices: ["Yes, for good", "Leave as is"] },
      { text: "And *new* ones?" },
    ];
    const { again } = show(sess("s", { state: "needs_you" }), view({ questions }));
    const box = part("Needs you");
    expect(box.textContent).toContain("Should the old address\nlead to the new page?");
    expect(box.textContent).toContain("And *new* ones?");
    expect([...box.querySelectorAll("li")].map((l) => l.textContent)).toEqual(["Yes, for good", "Leave as is"]);
    fireEvent.click(within(box).getByRole("button", { name: "Answer" }), { detail: 1 });
    expect(answer.mock.calls).toEqual([["s", false]]);
    again(sess("s", { state: "working" }), view({ questions }));
    expect(parts()).toEqual([]);
  });

  it("a_question_in_plain_text_shows_its_paragraph", () => {
    const question = { line: "Which one?", text: "Two ways.\nWhich one?", context: null };
    const { again } = show(sess("s", { question }), view({ name: "Landing" }));
    expect(parts()).toEqual(["Needs you"]);
    expect(part("Needs you").textContent).toContain("Two ways.\nWhich one?");
    expect(panel().querySelector(".brief-state")!.textContent).toContain("needs you");
    // A dialog's question goes first.
    again(sess("s", { state: "needs_you", question }), view({ questions: [{ text: "Allow it?" }] }));
    expect(part("Needs you").textContent).toBe("Needs youAllow it?Answer");
    again(sess("s"), view({ name: "Landing" }));
    expect(parts()).toEqual([]);
  });

  it("show_all_shows_the_whole_report", () => {
    const report = { text: "First paragraph.\n\nSecond.\n\nThe last one.", at: at(22, 23, 59) };
    const { again } = show(sess("a"), view({ report }));
    expect(part("Now").textContent).toContain("last report, 22 Dec · show all");
    expect(part("Now").textContent).not.toContain("First paragraph.");
    fireEvent.click(button("show all"));
    expect(part("Now").textContent).toContain("First paragraph.\n\nSecond.\n\nThe last one.");
    fireEvent.click(button("show less"));
    expect(part("Now").textContent).not.toContain("First paragraph.");
    // Nothing left out: nothing to unfold.
    again(sess("a"), view({ report: { text: "Just this.", at: NOW } }));
    expect(within(panel()).queryByRole("button", { name: /show/ })).toBeNull();
  });

  it("another_session_starts_folded_and_at_the_top", () => {
    const report = { text: "First.\n\nLast.", at: NOW };
    const { again } = show(sess("a"), view({ report }));
    const body = () => panel().querySelector<HTMLElement>(".brief-body")!;
    fireEvent.click(button("show all"));
    body().scrollTop = 80;
    // News of the same session leaves both.
    again(sess("a", { state: "working" }), view({ report: { ...report } }));
    expect(button("show less")).toBeTruthy();
    expect(body().scrollTop).toBe(80);
    again(sess("b"), view({ report }));
    expect(button("show all")).toBeTruthy();
    expect(body().scrollTop).toBe(0);
  });

  it("suggestion_links_on_click_only", () => {
    const { again } = show(sess("s"), view({ suggestion: { issue: issue(803), switch: false } }));
    expect(within(panel()).getByText("Mentions #803. Link it?")).toBeTruthy();
    expect(acceptSuggestion).not.toHaveBeenCalled();
    fireEvent.click(button("link"));
    expect(vi.mocked(acceptSuggestion).mock.calls).toEqual([["s"]]);
    again(sess("s"), view({ issue: issue(799), suggestion: { issue: issue(803), switch: true } }));
    expect(within(panel()).getByText("Now on #803?")).toBeTruthy();
    expect(acceptSuggestion).toHaveBeenCalledTimes(1);
    fireEvent.click(button("switch"));
    expect(acceptSuggestion).toHaveBeenCalledTimes(2);
  });

  it("a_suggestion_can_be_dismissed", () => {
    const { again } = show(sess("s"), view({ suggestion: { issue: issue(803), switch: false } }));
    fireEvent.click(button("dismiss"));
    expect(vi.mocked(dismissSuggestion).mock.calls).toEqual([["s"]]);
    again(sess("s"), view({ issue: issue(799), suggestion: { issue: issue(803), switch: true } }));
    // Beside the other one, which comes first.
    const note = within(panel()).getByText("Now on #803?").parentElement!;
    expect(within(note).getAllByRole("button").map((b) => b.textContent)).toEqual(["switch", "dismiss"]);
    fireEvent.click(button("dismiss"));
    expect(dismissSuggestion).toHaveBeenCalledTimes(2);
    expect(acceptSuggestion).not.toHaveBeenCalled();
    again(sess("s"), view({ issue: issue(799) }));
    expect(within(panel()).queryByRole("button", { name: "dismiss" })).toBeNull();
  });

  it("reading_while_the_first_text_is_written", () => {
    const { again } = show(sess("s"), view({ issue: issue(799), writing: true }));
    expect(part("What it's about").textContent).toContain("Reading the issue…");
    again(sess("s"), view({ writing: true }));
    expect(part("What it's about").textContent).toContain("Reading the task…");
    again(sess("s"), view({ writing: true, about: "Fix it." }));
    expect(part("What it's about").textContent).toBe("What it's aboutFix it.");
  });

  it("failed_and_not_picked_up", () => {
    const { again, onOpenTerminal } = show(sess("s"), view({ issue: issue(799), about: "The issue's start.", failed: true }));
    expect(part("What it's about").textContent).toMatch(/The issue's start\..*Couldn't write the summary/);
    fireEvent.click(button("try again"));
    expect(vi.mocked(refreshBrief).mock.calls).toEqual([["s"]]);
    // Without any text, the line stands alone.
    again(sess("s"), view({ failed: true }));
    expect(part("What it's about").textContent).toContain("Couldn't write the summary");
    expect(within(panel()).queryByText(/hasn't picked/)).toBeNull();

    again(sess("s", { name: "landing" }), view({ issue: issue(799), not_picked_up: true }));
    const note = within(panel()).getByText("landing hasn't picked this up yet").parentElement!;
    fireEvent.click(within(note).getByRole("button", { name: "open terminal" }));
    expect(onOpenTerminal.mock.calls).toEqual([["s"]]);
  });

  it("a_closed_issue_says_so_after_its_number", () => {
    show(sess("s"), view({ issue: issue(799, "Landing", { open: false }) }));
    expect(title()).toBe("#799 ↗ closed Landing");
  });

  it("the_issue_link_opens_in_the_browser", () => {
    show(sess("s"), view({ issue: issue(799) }));
    fireEvent.click(within(panel()).getByRole("link", { name: /#799/ }));
    expect(vi.mocked(openLink).mock.calls).toEqual([["https://tracker.example/issues/799"]]);
  });

  it("unlink_and_refresh", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const { onOpenTerminal, onClose } = show(sess("s"), view({ issue: issue(799), about: "x" }));
    fireEvent.click(button("refresh"));
    expect(vi.mocked(refreshBrief).mock.calls).toEqual([["s"]]);
    vi.mocked(unlinkIssue).mockRejectedValueOnce("gone");
    fireEvent.click(button("unlink"));
    expect(vi.mocked(unlinkIssue).mock.calls).toEqual([["s"]]);
    await act(async () => {});
    expect(warn).toHaveBeenCalledWith("cthux: unlink_issue:", "gone");
    // The event updates the panel, not the click.
    expect(title()).toContain("#799");
    fireEvent.click(button("open terminal"));
    expect(onOpenTerminal).toHaveBeenCalledWith("s");
    fireEvent.click(button("close"));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("a_child_opens_its_own_brief", () => {
    const rows: ChildRow[] = [
      { session: sess("k1", { name: "landing", state: "needs_you" }), label: "#799 Landing page", line: "Ask them?" },
      { session: sess("k2", { name: "docs" }), label: "docs", line: "" },
    ];
    const { onShow } = show(sess("p", { name: "main" }), { brief: null, children: rows });
    // A parent without a task: its name, and just its sessions.
    expect(title()).toBe("main");
    expect(parts()).toEqual(["Sessions"]);
    expect(within(panel()).queryByRole("button", { name: "refresh" })).toBeNull();
    const [first, second] = within(part("Sessions")).getAllByRole("button");
    expect(within(first).getByRole("img", { name: "needs you" })).toBeTruthy();
    // The line is cut after two; its tooltip has all of it.
    expect(first.querySelector("small")!.title).toBe("landing · Ask them?");
    // Its name isn't said twice.
    expect(second.textContent).toBe("docs");
    fireEvent.click(first);
    expect(onShow.mock.calls).toEqual([["k1"]]);
  });

  it("no_task_yet", () => {
    show(sess("s", { name: "fixes" }), null);
    expect(within(panel()).getByText("No task yet.")).toBeTruthy();
    expect(parts()).toEqual([]);
    expect(within(panel()).queryByRole("button", { name: "refresh" })).toBeNull();
    expect(button("open terminal")).toBeTruthy();
  });

  it("issue_text_is_never_html", () => {
    const evil = "<img src=x onerror=alert(1)> **bold** [a](javascript:alert(1))";
    show(
      sess("s", { state: "needs_you" }),
      view(
        {
          issue: issue(799, evil),
          about: evil,
          questions: [{ text: evil, choices: [evil] }],
          report: { text: evil, at: NOW },
          so_far: [{ text: evil, at: NOW }],
        },
        [{ session: sess("k"), label: evil, line: evil }],
      ),
    );
    expect(panel().querySelector("img, a, script, strong")).toBeNull();
    expect(title()).toBe(`#799 ↗ ${evil}`);
    expect(part("What it's about").textContent).toContain(evil);
  });

  it("its_buttons_leave_the_keyboard_where_it_is_and_its_text_can_be_selected", () => {
    show(sess("s"), view({ issue: issue(799), about: "Some text." }, [{ session: sess("k"), label: "k", line: "" }]));
    // False: the default, which would move the focus, is prevented.
    for (const b of [...within(panel()).getAllByRole("button"), within(panel()).getByRole("link")]) expect(fireEvent.mouseDown(b)).toBe(false);
    expect(fireEvent.mouseDown(screen.getByText("Some text."))).toBe(true);
  });
});
