import { describe, expect, it } from "vitest";
import type { MessageInfo } from "./protocol";
import { edgeDecor, ghostPairs, historyOf, latestReport, messageCount, nextExpiry, nodeHistory, pairHistory, pairKey, reduceMessages } from "./messages";

const m = (id: number, from: string, to: string, p: Partial<MessageInfo> = {}): MessageInfo => ({
  id, from, from_name: `n-${from}`, to, to_name: `n-${to}`, text: `t${id}`, summary: null, at: 0, read: false, ...p,
});

describe("reduceMessages", () => {
  it("upserts by id and keeps the order", () => {
    const a = m(1, "a", "b"), b = m(2, "b", "a"), c = m(3, "a", "b");
    const upd = { ...b, read: true };
    expect(reduceMessages([a, b, c], { type: "message", message: upd })).toEqual([a, upd, c]);
    expect(reduceMessages([c, a], { type: "message", message: b }).map((x) => x.id)).toEqual([1, 2, 3]);
  });
  it("ignores other events", () => {
    const ms = [m(1, "a", "b")];
    expect(reduceMessages(ms, { type: "session_removed", id: "x" })).toBe(ms);
  });
});

describe("history", () => {
  const ms = [m(1, "a", "b"), m(2, "b", "a"), m(3, "a", "c"), m(4, "c", "b")];
  it("pairKey is order independent", () => expect(pairKey("a", "b")).toBe(pairKey("b", "a")));
  it("pairHistory excludes third parties", () => {
    expect(pairHistory(ms, "b", "a").map((x) => x.id)).toEqual([1, 2]);
  });
  it("nodeHistory is from or to", () => {
    expect(nodeHistory(ms, "c").map((x) => x.id)).toEqual([3, 4]);
    expect(messageCount(ms, "a")).toBe(3);
  });
  it("historyOf dispatches", () => {
    expect(historyOf(ms, { kind: "pair", a: "a", b: "b" })).toHaveLength(2);
    expect(historyOf(ms, { kind: "node", id: "b" })).toHaveLength(3);
  });
});

describe("latestReport", () => {
  it("prefers the summary", () => {
    expect(latestReport([m(1, "a", "b", { summary: "sum", text: "x" })], "a")).toEqual({ to: "n-b", line: "sum" });
  });
  it("else the first non-empty line", () => {
    expect(latestReport([m(1, "a", "b", { text: "\n\nl1\nl2" })], "a")?.line).toBe("l1");
  });
  it("takes the newest send; null without sends", () => {
    const ms = [m(1, "a", "b", { text: "old" }), m(2, "a", "c", { text: "new" }), m(3, "b", "a")];
    expect(latestReport(ms, "a")).toEqual({ to: "n-c", line: "new" });
    expect(latestReport(ms, "c")).toBeNull();
  });
});

describe("edgeDecor", () => {
  const ms = [m(1, "a", "b", { at: 1000 }), m(2, "b", "a", { at: 2000 }), m(3, "a", "c", { at: 2000 })];
  it("pulses below PULSE_MS only, from the newest sender", () => {
    expect(edgeDecor(ms, "a", "b", 2000 + 1199)).toEqual({ count: 2, last: 2000, pulse: { from: "b", at: 2000 } });
    expect(edgeDecor(ms, "a", "b", 2000 + 1200).pulse).toBeNull();
  });
  it("last is the newest message's time", () => expect(edgeDecor(ms, "a", "b", 99_999).last).toBe(2000));
  it("no messages", () => expect(edgeDecor(ms, "b", "c", 0)).toEqual({ count: 0, last: null, pulse: null }));
});

describe("ghostPairs", () => {
  const ms = [m(1, "a", "b", { at: 100_000 }), m(2, "a", "c", { at: 100_000 }), m(3, "b", "d", { at: 100_000 }), m(4, "c", "b", { at: 10_000 })];
  const on = new Set(["a", "b", "c"]);
  it("excludes tree pairs, off-canvas ends and old pairs", () => {
    const r = ghostPairs(ms, on, new Set([pairKey("a", "b")]), 110_000);
    expect(r.map((g) => [g.a, g.b, g.newest.id])).toEqual([["a", "c", 2]]);
  });
  it("drops pairs older than 60 s", () => {
    expect(ghostPairs(ms, on, new Set(), 160_000)).toEqual([]);
  });
});

describe("nextExpiry", () => {
  it("gives the soonest end of a pulse, a glance or a ghost", () => {
    const ms = [m(1, "a", "b", { at: 1000 }), m(2, "a", "c", { at: 5000 })];
    expect(nextExpiry(ms, 5500)).toBe(6200);
    // The end of a glance.
    expect(nextExpiry(ms, 6500)).toBe(9000);
    expect(nextExpiry(ms, 1_000_000)).toBeNull();
    expect(nextExpiry([], 0)).toBeNull();
  });
});
