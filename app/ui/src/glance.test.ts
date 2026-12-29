import { describe, expect, it } from "vitest";
import { glances, LOOK_X, LOOK_Y } from "./glance";
import type { MessageInfo } from "./protocol";

const m = (id: number, from: string | null, to: string | null, at = 0): MessageInfo => ({
  id, from, from_name: `${from}`, to, to_name: `${to}`, text: "", summary: null, at, read: false,
});
const at = (id: string, x: number, y: number) => ({ id, position: { x, y }, width: 220, height: 112 });
const nodes = [at("p", 0, 0), at("below", 0, 200), at("right", 400, 0)];

describe("glances", () => {
  it("both_ends_look_at_each_other", () => {
    expect(glances([m(1, "p", "below")], nodes, 100)).toEqual({ p: [0, LOOK_Y], below: [0, -LOOK_Y] });
    expect(glances([m(1, "right", "p")], nodes, 100)).toEqual({ p: [LOOK_X, 0], right: [-LOOK_X, 0] });
  });

  it("an_eye_follows_the_newest_message", () => {
    const g = glances([m(1, "p", "below"), m(2, "right", "p")], nodes, 100);
    expect(g.p).toEqual([LOOK_X, 0]);
    expect(g.below).toEqual([0, -LOOK_Y]);
  });

  it("ends_after_four_seconds", () => {
    expect(Object.keys(glances([m(1, "p", "below", 1000)], nodes, 4999))).toHaveLength(2);
    expect(glances([m(1, "p", "below", 1000)], nodes, 5000)).toEqual({});
  });

  it("needs_two_sessions_on_the_canvas", () => {
    expect(glances([m(1, "p", "gone"), m(2, null, "p"), m(3, "p", null), m(4, "p", "p")], nodes, 100)).toEqual({});
  });

  it("cards_on_the_same_spot_look_nowhere", () => {
    expect(glances([m(1, "p", "q")], [nodes[0], { ...nodes[0], id: "q" }], 100)).toEqual({});
  });
});
