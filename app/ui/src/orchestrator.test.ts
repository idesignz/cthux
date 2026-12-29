import { describe, expect, it } from "vitest";
import { cannotRestart, disconnectHint, ledBy, orchestratorOf, restartLine, restartReasons, toldBy, untilRestart } from "./orchestrator";
import { normalizeSession, type SessionInfo, type Told } from "./protocol";

/** An idle Claude; `*` at the end of `id`: an orchestrator. */
const sess = (id: string, parent: string | null = null, p: Partial<SessionInfo> = {}): SessionInfo => {
  const name = id.replace("*", "");
  return normalizeSession({
    id: name, name, agent: "claude", cwd: "/w", state: "idle", socket: "s", agent_session_id: "c", parent, orchestrator: name !== id, ...p,
  });
};
const told = (by: string | null, p: Partial<Told> = {}): Told => ({ orchestrator: false, answers: true, by, by_name: by, by_decides: true, instructions: null, ...p });
const reasons = (all: SessionInfo[], id: string) => restartReasons(all, all.find((s) => s.id === id)!);

describe("orchestratorOf", () => {
  const above = (all: SessionInfo[]) => Object.fromEntries(all.map((s) => [s.id, orchestratorOf(all, s)?.id ?? null]));

  it("is the nearest one above", () => {
    expect(above([sess("a*"), sess("b*", "a"), sess("c", "b"), sess("d", "c")])).toEqual({ a: null, b: "a", c: "b", d: "b" });
  });

  it("is nobody past a missing parent, and a loop ends", () => {
    expect(above([sess("a*"), sess("c", "gone")])).toEqual({ a: null, c: null });
    expect(above([sess("a*", "b"), sess("b", "a"), sess("c", "d"), sess("d", "c"), sess("e", "c")])).toEqual({ a: null, b: "a", c: null, d: null, e: null });
  });
});

describe("restartReasons", () => {
  it("is empty while its Claude knows what applies", () => {
    expect(reasons([sess("lead*", null, { told: told(null, { orchestrator: true }) })], "lead")).toEqual([]);
    expect(reasons([sess("lead*"), sess("kid", "lead", { told: told("lead") })], "kid")).toEqual([]);
    expect(reasons([sess("kid")], "kid")).toEqual([]);
  });

  it("gives each reason alone", () => {
    expect(reasons([sess("lead*"), sess("kid", "lead", { told: told(null) })], "kid")).toEqual(["let lead decide"]);
    // From before this version: told nothing.
    expect(reasons([sess("lead*"), sess("kid", "lead", { told: null })], "kid")).toEqual(["let lead decide"]);
    expect(reasons([sess("kid", null, { told: told("lead") })], "kid")).toEqual(["end lead's say"]);
    expect(reasons([sess("lead*", null, { told: told(null) })], "lead")).toEqual(["become orchestrator"]);
    expect(reasons([sess("lead", null, { told: told(null, { orchestrator: true, instructions: "0a" }) })], "lead")).toEqual(["stop being orchestrator"]);
  });

  it("asks for a restart after the instructions were edited, or set back", () => {
    const lead = (now: string | null, then: string | null) =>
      reasons([sess("lead*", null, { instructions_hash: now, told: told(null, { orchestrator: true, instructions: then }) })], "lead");
    expect(lead("0b", "0a")).toEqual(["use its new instructions"]);
    expect(lead("0b", null)).toEqual(["use its new instructions"]);
    expect(lead(null, "0a")).toEqual(["use its new instructions"]);
    expect(lead("0a", "0a")).toEqual([]);
    // It becomes one with them: nothing new.
    expect(reasons([sess("lead*", null, { instructions_hash: "0b", told: told(null) })], "lead")).toEqual(["become orchestrator"]);
  });

  it("says whether the one above decides or only coordinates", () => {
    const kid = (answers: boolean, by: string | null, by_decides: boolean) =>
      reasons([sess("lead*", null, { answers }), sess("kid", "lead", { told: told(by, { by_decides }) })], "kid");
    expect(kid(false, null, false)).toEqual(["let lead coordinate"]);
    expect(kid(false, "other", true)).toEqual(["let lead coordinate"]);
    expect(kid(false, "lead", false)).toEqual([]);
    expect(kid(false, "lead", true)).toEqual(["ask you instead of lead"]);
    expect(kid(true, "lead", false)).toEqual(["let lead decide"]);
    expect(reasons([sess("kid", null, { told: told("lead", { by_decides: false }) })], "kid")).toEqual(["leave lead"]);
  });

  it("asks an orchestrator for a restart when its box changes", () => {
    const lead = (now: boolean, was: boolean) =>
      reasons([sess("lead*", null, { answers: now, told: told(null, { orchestrator: true, answers: was }) })], "lead");
    expect(lead(true, false)).toEqual(["answer its sessions' questions"]);
    expect(lead(false, true)).toEqual(["leave its sessions' questions to you"]);
    expect(lead(false, false)).toEqual([]);
    expect(reasons([sess("lead*", null, { answers: false, told: told(null) })], "lead")).toEqual(["become orchestrator"]);
  });

  it("names only the new one when another orchestrator takes over", () => {
    expect(reasons([sess("b*"), sess("kid", "b", { told: told("a") })], "kid")).toEqual(["let b decide"]);
  });

  it("says who decides until then, unless the line names that one", () => {
    const until = (all: SessionInfo[]) => untilRestart(all, all.find((s) => s.id === "kid")!);
    expect(until([sess("a*"), sess("b", "a"), sess("kid", "b", { told: told("b") })])).toBe("b decides until then");
    expect(until([sess("a*"), sess("kid", "a", { told: told(null) })])).toBeNull();
    expect(until([sess("kid", null, { told: told("b") })])).toBeNull();
    expect(until([sess("a*"), sess("kid", "a", { told: told("a") })])).toBeNull();
    expect(until([sess("a*"), sess("kid", "a", { told: told("b"), state: "unknown" })])).toBeNull();
    // The one that only coordinated decided nothing; the one that no longer may still does.
    expect(until([sess("a*"), sess("kid", "a", { told: told("b", { by_decides: false }) })])).toBeNull();
    expect(until([sess("a*", null, { answers: false }), sess("kid", "a", { told: told("a") })])).toBe("a decides until then");
    expect(until([sess("a*"), sess("kid", "a", { told: told("a", { by_decides: false }) })])).toBeNull();
  });

  it("joins two", () => {
    const all = [sess("lead*"), sess("mid*", "lead")];
    expect(reasons(all, "mid")).toEqual(["let lead decide", "become orchestrator"]);
    expect(restartLine(all, all[1]!)).toBe("Restart to let lead decide and become orchestrator");
  });

  it("is empty where no Claude runs, or one that hasn't started yet", () => {
    const kid = (p: Partial<SessionInfo>) => reasons([sess("lead*"), sess("kid", "lead", p)], "kid");
    // Claude ended, and its shell goes on.
    expect(kid({ running: "shell", told: told("gone") })).toEqual([]);
    expect(kid({ agent: "shell" })).toEqual([]);
    expect(kid({ state: "unknown" })).toEqual([]);
    // Behind Claude's question whether to trust the folder.
    expect(kid({ state: "needs_you", agent_session_id: null })).toEqual([]);
  });

  it("asks to start a Claude typed in a shell again", () => {
    const all = [sess("lead*"), sess("kid", "lead", { agent: "shell", running: "claude" })];
    expect(restartLine(all, all[1]!)).toBe("Start claude again to let lead decide");
    expect(restartLine([sess("a")], sess("a"))).toBeNull();
  });
});

describe("cannotRestart", () => {
  it("only while it's idle, as shown", () => {
    expect(cannotRestart(sess("a"))).toBeNull();
    for (const state of ["working", "needs_you", "unknown"] as const) expect(cannotRestart(sess("a", null, { state }))).toBe("Only while it's idle");
    expect(cannotRestart(sess("a", null, { question: { line: "Ok?", text: "Ok?", context: null } }))).toBe("Only while it's idle");
  });

  it("a registered question doesn't block it, a plain one does", () => {
    const asked = [{ number: 1, text: "Which?", steps: [], about: null, about_name: null, at: 1, stage: "open" as const, context: null }];
    expect(cannotRestart(sess("a", null, { asked }))).toBeNull();
    expect(cannotRestart(sess("a", null, { asked, question: { line: "Ok?", text: "Ok?", context: null } }))).toBe("Only while it's idle");
    expect(cannotRestart(sess("a", null, { asked, state: "working" }))).toBe("Only while it's idle");
  });
});

describe("who was told", () => {
  it("lists the running Claudes it was said to decide for", () => {
    const all = [sess("lead"), sess("asks", "lead", { told: told("lead", { by_decides: false }) }), sess("a", null, { told: told("lead") }), sess("b", "lead", { told: told("x") }), sess("c", "lead", { told: told("lead"), running: "shell" })];
    expect(toldBy(all, "lead").map((s) => s.id)).toEqual(["a"]);
  });

  it("an orchestrator decides once the session was told of it", () => {
    const by = (lead: string, p: Partial<SessionInfo>) => {
      const kid = sess("kid", "lead", p);
      return ledBy([sess(lead), kid], kid)?.name ?? null;
    };
    expect(by("lead*", { told: told("lead") })).toBe("lead");
    expect(by("lead*", {})).toBeNull();
    expect(by("lead*", { told: told("other") })).toBeNull();
    expect(by("lead", { told: told("lead") })).toBeNull();
    expect(by("lead*", { told: told("lead"), running: "shell" })).toBeNull();
  });

  it("is open while a new Claude starts: the note is from the last one", () => {
    for (const p of [{ state: "unknown" }, { state: "needs_you", agent_session_id: null }] as const) {
      const kid = sess("kid", "lead", { told: told("lead"), ...p });
      expect(ledBy([sess("lead*"), kid], kid)).toBeNull();
      expect(toldBy([sess("lead*"), kid], "lead")).toEqual([]);
    }
  });
});

it("disconnecting says who still decides, as the card then does", () => {
  const hint = (kid: SessionInfo) => disconnectHint([sess("lead*"), sess("mid", "lead"), kid], kid);
  expect(hint(sess("kid", "lead", { told: told("lead") }))).toBe("kid will have no parent. Restart to end lead's say. lead decides until then.");
  expect(hint(sess("kid", "mid", { told: told("lead") }))).toBe("kid will have no parent. Restart to end lead's say. lead decides until then.");
  expect(hint(sess("kid", "lead", { agent: "shell", running: "claude", told: told("lead") }))).toBe(
    "kid will have no parent. Start claude again to end lead's say. lead decides until then.",
  );
  expect(hint(sess("kid", "lead", { told: told("lead", { by_decides: false }) }))).toBe("kid will have no parent. Restart to leave lead.");
  // Its Claude knows of nobody, or has ended.
  expect(hint(sess("kid", "lead"))).toBe("kid will have no parent.");
  expect(hint(sess("kid", "lead", { told: told("lead"), running: "shell" }))).toBe("kid will have no parent.");
});
