import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NeedsYouNotifier, needsYouNotice, shouldNotify, type Notice } from "./notify";
import type { AskedStage, Event, SessionInfo } from "./protocol";

describe("shouldNotify", () => {
  it("fires for idle -> needs_you while unfocused", () => {
    expect(shouldNotify("idle", "needs_you", false)).toBe(true);
    expect(shouldNotify(undefined, "needs_you", false)).toBe(true);
  });
  it("not when it already needed you", () => expect(shouldNotify("needs_you", "needs_you", false)).toBe(false));
  it("not when the app is focused", () => expect(shouldNotify("idle", "needs_you", true)).toBe(false));
  it("not for other states", () => expect(shouldNotify("idle", "working", false)).toBe(false));
});

const sess = (id: string, over: Partial<SessionInfo> = {}) =>
  ({ id, name: id, state: "idle", activity: null, question: null, asked: [], pulls: [], ...over }) as SessionInfo;

describe("needsYouNotice", () => {
  it("names the session and says why", () =>
    expect(needsYouNotice(sess("kid", { activity: "wants to use Bash" }))).toEqual({
      title: "kid needs you",
      body: "wants to use Bash",
    }));
  it("falls back to a fixed line without activity", () =>
    expect(needsYouNotice(sess("kid"))).toEqual({ title: "kid needs you", body: "Waiting for your answer" }));
});

describe("NeedsYouNotifier", () => {
  let sent: Notice[];
  let focused: boolean;
  let n: NeedsYouNotifier;
  const added = (s: SessionInfo): Event => ({ type: "session_added", session: s });
  const updated = (s: SessionInfo): Event => ({ type: "session_updated", session: s });
  const state = (id: string, st: SessionInfo["state"]): Event => ({ type: "state_changed", id, state: st });
  /** Events after the first sync. */
  const live = (...evs: Event[]) => evs.forEach((ev) => n.apply(ev, true));

  beforeEach(() => {
    vi.useFakeTimers();
    sent = [];
    focused = false;
    n = new NeedsYouNotifier((x) => sent.push(x), () => focused);
    n.apply(added(sess("a", { name: "main", activity: "Read main.rs" })), false);
  });
  afterEach(() => {
    n.dispose();
    vi.useRealTimers();
  });

  it("waits for the reason rlyehd sends right after the state", () => {
    // rlyehd's order: StateChanged, then SessionUpdated with the new activity.
    live(state("a", "needs_you"));
    expect(sent).toEqual([]);
    live(updated(sess("a", { name: "main", state: "needs_you", activity: "wants to use Bash" })));
    expect(sent).toEqual([{ title: "main needs you", body: "wants to use Bash" }]);
    vi.advanceTimersByTime(1000);
    expect(sent).toHaveLength(1);
  });

  it("without a new activity, sends after 250 ms with the fixed line, never the older activity", () => {
    n.apply(added(sess("b", { name: "kid" })), false);
    live(state("a", "needs_you"), state("b", "needs_you"));
    vi.advanceTimersByTime(249);
    expect(sent).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(sent).toEqual([
      { title: "main needs you", body: "Waiting for your answer" },
      { title: "kid needs you", body: "Waiting for your answer" },
    ]);
  });

  it("an update that leaves the activity as it was gives the fixed line", () => {
    live(state("a", "needs_you"));
    live(updated(sess("a", { name: "main", state: "needs_you", activity: "Read main.rs", agent_cwd: "/src" })));
    expect(sent).toEqual([{ title: "main needs you", body: "Waiting for your answer" }]);
  });

  it("nothing when it leaves needs_you or ends before sending", () => {
    n.apply(added(sess("b")), false);
    live(state("a", "needs_you"), state("a", "working"));
    live(state("b", "needs_you"), { type: "session_removed", id: "b" });
    vi.advanceTimersByTime(1000);
    expect(sent).toEqual([]);
  });

  it("nothing before the first sync, for unknown or re-announced sessions, or while focused", () => {
    n.apply(state("a", "needs_you"), false);
    n.apply(state("a", "idle"), false);
    live(state("zz", "needs_you"));
    live(added(sess("a", { name: "main", state: "needs_you" })), state("a", "needs_you"));
    live(updated(sess("c", { state: "needs_you" })));
    live(state("a", "idle"));
    focused = true;
    live(state("a", "needs_you"));
    vi.advanceTimersByTime(1000);
    expect(sent).toEqual([]);
  });

  it("one notice per spell of needs_you", () => {
    live(state("a", "needs_you"), state("a", "needs_you"));
    vi.advanceTimersByTime(250);
    live(updated(sess("a", { name: "main", state: "needs_you", activity: "wants to use Edit" })));
    expect(sent).toHaveLength(1);
    live(state("a", "working"), state("a", "needs_you"));
    live(updated(sess("a", { name: "main", state: "needs_you", activity: "wants to use Bash" })));
    expect(sent).toHaveLength(2);
    expect(sent[1].body).toBe("wants to use Bash");
  });

  it("a question in plain text notifies once, with the question", () => {
    const asks = (line: string, over: Partial<SessionInfo> = {}) => sess("a", { name: "main", activity: "Two ways.", question: { line, text: line, context: null }, ...over });
    live(state("a", "idle"), updated(asks("Which?")));
    expect(sent).toEqual([{ title: "main needs you", body: "Which?" }]);
    // Still open: other news, a turn another session starts, a reconnect.
    live(updated(asks("Which?", { activity: "message from kid" })), state("a", "working"), state("a", "idle"), added(asks("Which?")), updated(asks("Which?")));
    vi.advanceTimersByTime(1000);
    expect(sent).toHaveLength(1);
    live(updated(asks("And now?")));
    expect(sent[1]).toEqual({ title: "main needs you", body: "And now?" });
    // Answered, then the same again.
    live(updated(asks("And now?", { question: null })), updated(asks("And now?")));
    expect(sent).toHaveLength(3);
  });

  it("no notice for a plain question before the sync, of an unknown session, or while focused", () => {
    const question = { line: "Which?", text: "Which?", context: null };
    n.apply(updated(sess("a", { question })), false);
    live(updated(sess("zz", { question })), updated(sess("a")));
    focused = true;
    live(updated(sess("a", { question })));
    expect(sent).toEqual([]);
  });

  const texts = ["Which?", "And the icon?", "Merge it?"];
  const asking = (...stages: AskedStage[]) =>
    updated(sess("a", { name: "main", asked: stages.map((stage, i) => ({ number: i + 1, text: texts[i]!, steps: [], about: null, about_name: null, at: 1, stage, context: null })) }));

  it("one notice for the questions of a turn, once it has ended", () => {
    live(asking("writing"), asking("writing", "writing", "writing"));
    expect(sent).toEqual([]);
    live(asking("open", "open", "open"));
    expect(sent).toEqual([{ title: "main needs you", body: "Which? (+2)" }]);
    live(asking("open", "open", "open"), asking("open", "open"));
    expect(sent).toHaveLength(1);
  });

  it("a question that is open without having been seen written notifies, alone without a count", () => {
    live(asking("open"));
    live(asking("open", "open"));
    expect(sent).toEqual([
      { title: "main needs you", body: "Which?" },
      { title: "main needs you", body: "And the icon?" },
    ]);
  });

  it("none when a replied question counts again", () => {
    n.apply(asking("open", "open"), false);
    live(asking("replied", "replied"), asking("open", "open"));
    expect(sent).toEqual([]);
  });

  it("none when a registered question closes and one in plain text stays open", () => {
    const question = { line: "Go on?", text: "Go on?", context: null };
    n.apply(updated(sess("a", { name: "main", question })), false);
    live(updated(sess("a", { name: "main", question, asked: [{ number: 1, text: "Which?", steps: [], about: null, about_name: null, at: 1, stage: "open", context: null }] })));
    expect(sent).toEqual([{ title: "main needs you", body: "Which?" }]);
    live(updated(sess("a", { name: "main", question })));
    expect(sent).toHaveLength(1);
  });

  it("no notice for a registered question before the sync, of an unknown session, or while focused", () => {
    n.apply(asking("open"), false);
    live(updated(sess("zz", { asked: [{ number: 9, text: "Which?", steps: [], about: null, about_name: null, at: 1, stage: "open", context: null }] })));
    focused = true;
    live(asking("open", "open"));
    expect(sent).toEqual([]);
  });

  it("dispose drops what is pending", () => {
    live(state("a", "needs_you"));
    n.dispose();
    vi.advanceTimersByTime(1000);
    expect(sent).toEqual([]);
  });
});
