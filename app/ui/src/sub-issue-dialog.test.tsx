// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { normalizeSession, type IssueInfo, type SessionInfo, type SubIssueInfo, type SubIssueList } from "./protocol";
import { SubIssueDialog } from "./SubIssueDialog";

const issue = (n: number, over: Partial<IssueInfo> = {}): IssueInfo => ({ key: `#${n}`, title: `Title ${n}`, url: "u", updated_at: "", ...over });
const sub = (n: number, over: Partial<SubIssueInfo> = {}): SubIssueInfo => ({ issue: issue(n), writing: false, ...over });
const sess = (id: string) => normalizeSession({ id, name: id, agent: "claude", cwd: "/w", state: "idle", socket: "s" });
const LEAD = sess("web-11");

/** Calls that wait for the test to answer. */
let leads: { keys: string[]; yes: () => Promise<void>; no: (why: string) => Promise<void> }[];
let kids: { key: string; lead: string; yes: () => Promise<void>; no: (why: string) => Promise<void> }[];
const onDone = vi.fn();
const onLateError = vi.fn();
const onOneSession = vi.fn();
const onClose = vi.fn();
const settle = (f: () => void) => act(async () => f());

beforeEach(() => {
  leads = [];
  kids = [];
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

function show(list: Partial<SubIssueList> = {}, lead: SessionInfo | null = null, taken: Record<string, SessionInfo> = {}) {
  return render(
    <SubIssueDialog
      issue={issue(11)}
      list={{ issues: [sub(12), sub(14), sub(15)], elsewhere: 0, ...list }}
      lead={lead}
      workerOn={(key) => taken[key] ?? null}
      onLead={(keys) => new Promise((yes, no) => leads.push({ keys, yes: () => settle(() => yes(LEAD)), no: (why) => settle(() => no(new Error(why))) }))}
      onChild={(i, l) => new Promise((yes, no) => kids.push({ key: i.key, lead: l.id, yes: () => settle(yes), no: (why) => settle(() => no(new Error(why))) }))}
      onDone={onDone}
      onLateError={onLateError}
      onOneSession={onOneSession}
      onClose={onClose}
    />,
  );
}

const box = (n: number) => screen.getByRole<HTMLInputElement>("checkbox", { name: new RegExp(`#${n}`) });
const all = () => screen.getByRole<HTMLInputElement>("checkbox", { name: "Select all" });
const row = (n: number) => box(n).closest<HTMLElement>("li")!;
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const start = () => button(/^Start( \d+ sessions?)?$|^Starting…$/);
const pick = (...ns: number[]) => ns.forEach((n) => fireEvent.click(box(n)));

describe("choosing sub-issues", () => {
  it("nothing_is_ticked_at_first", () => {
    show();
    expect([12, 14, 15].map((n) => box(n).checked)).toEqual([false, false, false]);
    expect(start().disabled).toBe(true);
    pick(12);
    expect(start().textContent).toBe("Start 1 session");
    pick(14);
    expect(start().textContent).toBe("Start 2 sessions");
    expect(start().disabled).toBe(false);
  });

  it("select_all_leaves_out_what_is_taken", () => {
    show({}, null, { "#14": sess("web-14") });
    expect(row(14).textContent).toContain("in web-14");
    expect(box(14).disabled).toBe(true);
    pick(12);
    expect(all().indeterminate).toBe(true);
    fireEvent.click(all());
    expect([12, 14, 15].map((n) => box(n).checked)).toEqual([true, false, true]);
    expect([all().checked, all().indeterminate]).toEqual([true, false]);
    fireEvent.click(all());
    expect(start().disabled).toBe(true);
  });

  it("one_that_is_taken_meanwhile_isnt_started", () => {
    const { rerender } = show();
    pick(12, 14);
    const props = { issue: issue(11), list: { issues: [sub(12), sub(14)], elsewhere: 0 }, lead: LEAD, onLead: vi.fn(), onChild: vi.fn(async () => {}), onDone, onLateError, onOneSession, onClose };
    rerender(<SubIssueDialog {...props} workerOn={(key) => (key === "#14" ? sess("web-14") : null)} />);
    expect(start().textContent).toBe("Start 1 session");
  });

  it("each_says_what_it_is_about", () => {
    show({ issues: [sub(12, { about: "Links go home.", start: "The links." }), sub(14, { writing: true, start: "Search." }), sub(15, { start: "Fix it." }), sub(16)] });
    expect(row(12).textContent).toContain("Links go home.");
    expect(row(12).textContent).not.toContain("The links.");
    expect(row(14).textContent).toContain("Writing…");
    expect(row(15).textContent).toContain("“Fix it.”");
    expect(row(16).querySelector(".sub-about")).toBeNull();
  });

  it("shows_the_status_and_open_sub_issues", () => {
    show({ issues: [sub(12, { issue: issue(12, { status: "In Review", subs: { done: 1, total: 3 } }) }), sub(14, { issue: issue(14, { subs: { done: 1, total: 2 } }) })] });
    expect(row(12).textContent).toContain("In Review");
    expect(row(12).textContent).toContain("2 open sub-issues");
    expect(row(14).textContent).toContain("1 open sub-issue");
    expect(row(14).textContent).not.toContain("1 open sub-issues");
  });

  it("says_how_many_are_elsewhere", () => {
    show({ elsewhere: 2 });
    screen.getByText("2 more are in other projects.");
    cleanup();
    show({ elsewhere: 1 });
    screen.getByText("1 more is in another project.");
  });

  it("says_where_they_go", () => {
    show();
    screen.getByText("Below a new orchestrator");
    cleanup();
    show({}, LEAD);
    screen.getByText("Below web-11");
  });
});

describe("starting them", () => {
  it("first_the_orchestrator_then_one_after_the_other", async () => {
    show();
    pick(14, 12);
    fireEvent.click(start());
    expect(leads.map((l) => l.keys)).toEqual([["#12", "#14"]]);
    expect(kids).toEqual([]);
    expect(box(12).disabled && all().disabled && button("One session for all").disabled).toBe(true);
    await leads[0]!.yes();
    expect(kids.map((k) => [k.key, k.lead])).toEqual([["#12", "web-11"]]);
    within(row(12)).getByText("Starting…");
    await kids[0]!.yes();
    within(row(12)).getByText("Started");
    expect(kids.map((k) => k.key)).toEqual(["#12", "#14"]);
    expect(onDone).not.toHaveBeenCalled();
    await kids[1]!.yes();
    expect(onDone.mock.calls).toEqual([[LEAD]]);
  });

  it("below_an_orchestrator_that_is_there", async () => {
    show({}, LEAD);
    pick(12);
    fireEvent.click(start());
    expect(leads).toEqual([]);
    expect(kids.map((k) => k.key)).toEqual(["#12"]);
    await kids[0]!.yes();
    expect(onDone).toHaveBeenCalledTimes(1);
  });

  it("without_the_orchestrator_there_are_no_children", async () => {
    show();
    pick(12);
    fireEvent.click(start());
    await leads[0]!.no("No room.");
    screen.getByText("Couldn't start the orchestrator: No room.");
    expect(kids).toEqual([]);
    expect(start().disabled).toBe(false);
    fireEvent.click(start());
    expect(leads).toHaveLength(2);
    expect(screen.queryByText(/No room/)).toBeNull();
  });

  it("only_what_failed_is_tried_again", async () => {
    show();
    pick(12, 14);
    fireEvent.click(start());
    await leads[0]!.yes();
    await kids[0]!.no("GitHub didn't answer.");
    expect(kids.map((k) => k.key)).toEqual(["#12", "#14"]);
    await kids[1]!.yes();
    within(row(12)).getByText("GitHub didn't answer.");
    expect(onDone).not.toHaveBeenCalled();
    screen.getByText("Below web-11");
    expect(box(14).disabled).toBe(true);
    expect(button("One session for all").disabled).toBe(true);
    expect(start().textContent).toBe("Start 1 session");
    fireEvent.click(start());
    expect(leads).toHaveLength(1);
    expect(kids.map((k) => k.key)).toEqual(["#12", "#14", "#12"]);
    await kids[2]!.yes();
    expect(onDone).toHaveBeenCalledTimes(1);
  });
});

describe("leaving", () => {
  it("cancel_and_esc_start_nothing", () => {
    show();
    pick(12);
    fireEvent.click(button("Cancel"));
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(box(12), { key: "Escape" });
    fireEvent.keyUp(box(12), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
    expect([leads, kids]).toEqual([[], []]);
  });

  it("one_session_for_all", () => {
    show();
    fireEvent.click(button("One session for all"));
    expect(onOneSession).toHaveBeenCalledTimes(1);
  });

  it("hidden_it_says_that_there_is_no_orchestrator", async () => {
    vi.useFakeTimers();
    const { unmount } = show();
    pick(12);
    fireEvent.click(start());
    act(() => void vi.advanceTimersByTime(15_000));
    fireEvent.click(button("Hide"));
    unmount();
    await leads[0]!.no("No room.");
    expect(onLateError.mock.calls).toEqual([[[{ key: "#11", why: "No room." }]]]);
  });

  it("hidden_it_goes_on", async () => {
    vi.useFakeTimers();
    const { unmount } = show();
    pick(12, 14);
    fireEvent.click(start());
    act(() => void vi.advanceTimersByTime(15_000));
    fireEvent.click(button("Hide"));
    expect(onClose).toHaveBeenCalledTimes(1);
    unmount();
    await leads[0]!.yes();
    await kids[0]!.no("No room.");
    expect(onLateError).not.toHaveBeenCalled();
    await kids[1]!.no("Too late.");
    // Once, with all of them: a second one would take the place of the first.
    expect(onLateError.mock.calls).toEqual([[[{ key: "#12", why: "No room." }, { key: "#14", why: "Too late." }]]]);
    expect(onDone).not.toHaveBeenCalled();
  });
});
