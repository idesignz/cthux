import { describe, expect, it } from "vitest";
import type { SessionInfo } from "./protocol";
import { sessionRows, treeLines } from "./sessionTree";

const s = (id: string, parent: string | null = null, created_at: number | null = 0, workspace: string | null = "a") =>
  ({ id, name: id, parent, created_at, workspace }) as SessionInfo;
const rows = (sessions: SessionInfo[], ws = "a") => sessionRows(sessions, ws).map((r) => `${r.depth} ${r.session.id}`);

describe("sessionRows", () => {
  it("children_follow_their_parent_oldest_first", () => {
    const list = [s("late", "main", 9), s("other", null, 5), s("main", null, 1), s("early", "main", 2), s("deep", "early", 3)];
    expect(rows(list)).toEqual(["0 main", "1 early", "2 deep", "1 late", "0 other"]);
  });

  it("without_a_date_comes_first_and_ties_keep_the_lists_order", () => {
    expect(rows([s("x", null, 1), s("y", null, 1), s("old", null, null)])).toEqual(["0 old", "0 x", "0 y"]);
  });

  it("a_parent_elsewhere_makes_a_root", () => {
    const list = [s("far", null, 0, "b"), s("k", "far"), s("lost", "gone")];
    expect(rows(list)).toEqual(["0 k", "0 lost"]);
    expect(rows([s("home", null, 0, null)], "default")).toEqual(["0 home"]);
  });

  it("a_loop_loses_nobody", () => {
    expect(rows([s("a", "b"), s("b", "a"), s("self", "self"), s("k", "b")])).toEqual(["0 a", "1 b", "2 k", "0 self"]);
  });

  it("a_deep_chain_does_not_overflow", () => {
    const chain = Array.from({ length: 5000 }, (_, i) => s(`n${i}`, i === 0 ? null : `n${i - 1}`));
    expect(sessionRows(chain, "a")[4999].depth).toBe(4999);
  });
});

describe("treeLines", () => {
  it("a_line_runs_on_until_the_last_child", () => {
    expect(treeLines([0, 1, 1, 0])).toEqual([[], [true], [false], []]);
  });

  it("a_parents_line_passes_the_children_of_its_children", () => {
    expect(treeLines([0, 1, 2, 2, 1, 2])).toEqual([[], [true], [true, true], [true, false], [false], [false, false]]);
  });

  it("another_root_ends_every_line", () => {
    expect(treeLines([0, 1, 2, 0, 1])).toEqual([[], [false], [false, false], [], [false]]);
  });
});
