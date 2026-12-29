import { describe, expect, it } from "vitest";
import { connectedPair, connection } from "./connect";
import { normalizeSession, type SessionInfo } from "./protocol";

const sess = (id: string, parent: string | null = null): SessionInfo =>
  normalizeSession({ id, name: id.toUpperCase(), agent: "shell", cwd: "/w", state: "idle", socket: "s", agent_session_id: null, parent });

const all = [sess("a"), sess("b", "a"), sess("c", "b"), sess("x"), sess("y", "gone")];

describe("a connection dragged from one card to another", () => {
  it("makes a child, in the place of a parent it has", () => {
    expect(connection(all, "a", "x")).toEqual({ ok: true, label: "Child of A" });
    expect(connection(all, "x", "c")).toEqual({ ok: true, label: "Child of X instead of B" });
    expect(connection(all, "a", "c")).toEqual({ ok: true, label: "Child of A instead of B" });
    // Its parent isn't here to be named.
    expect(connection(all, "a", "y")).toEqual({ ok: true, label: "Child of A" });
  });
  it("makes no loop", () => {
    expect(connection(all, "b", "a")).toEqual({ ok: false, label: "B is below A already" });
    expect(connection(all, "c", "a")).toEqual({ ok: false, label: "C is below A already" });
  });
  it("does nothing on itself, on its child, or without one of the two", () => {
    expect(connection(all, "a", "a")).toBeNull();
    expect(connection(all, "a", "b")).toBeNull();
    expect(connection(all, "a", "nobody")).toBeNull();
    expect(connection(all, "nobody", "a")).toBeNull();
  });
  it("ends at a loop that is there", () => {
    expect(connection([sess("a", "b"), sess("b", "a"), sess("c")], "a", "c")).toEqual({ ok: true, label: "Child of A" });
  });
});

it("tells which of two is the child", () => {
  const ids = (a: string, b: string) => {
    const p = connectedPair(all, a, b);
    return p && [p.parent.id, p.child.id];
  };
  expect(ids("a", "b")).toEqual(["a", "b"]);
  expect(ids("b", "a")).toEqual(["a", "b"]);
  expect(ids("a", "c")).toBeNull();
  expect(ids("y", "gone")).toBeNull();
});
