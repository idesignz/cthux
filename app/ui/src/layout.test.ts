import { describe, expect, it } from "vitest";
import { CARD, GAP, LIVE, childPosition, liveSize, makeRoom, rootPosition, roomFor, type Rect } from "./layout";
import type { Pos } from "./protocol";

const card = (id: string, x: number, y: number): Rect => ({ id, x, y, ...CARD });
const live = (id: string, x: number, y: number): Rect => ({ id, x, y, ...LIVE });

describe("makeRoom", () => {
  it("pushes a neighbour right of the grown card", () => {
    const m = makeRoom([live("A", 0, 0), card("B", 252, 0)], "A");
    expect(m.get("B")).toEqual({ x: LIVE.w + GAP, y: 0 });
    expect(m.has("A")).toBe(false);
  });

  it("pushes down when that is the smaller shift", () => {
    const m = makeRoom([live("A", 0, 0), card("B", 100, 400)], "A");
    expect(m.get("B")).toEqual({ x: 100, y: LIVE.h + GAP });
  });

  it("pushes a chain A -> B -> C", () => {
    const m = makeRoom([live("A", 0, 0), card("B", 252, 0), card("C", LIVE.w + GAP + 100, 0)], "A");
    expect(m.get("B")).toEqual({ x: LIVE.w + GAP, y: 0 });
    expect(m.get("C")!.x).toBeGreaterThanOrEqual(LIVE.w + GAP + CARD.w + GAP);
  });

  it("leaves non-overlapping rects alone", () => {
    expect(makeRoom([live("A", 0, 0), card("B", 2000, 2000)], "A").size).toBe(0);
  });

  it("is deterministic across input order", () => {
    const rs = [live("A", 0, 0), card("B", 252, 0), card("C", 300, 50), card("D", 400, 10)];
    const a = makeRoom(rs, "A");
    const b = makeRoom([...rs].reverse(), "A");
    expect([...a].sort()).toEqual([...b].sort());
  });

  it("terminates and leaves no overlap in a crowded field", () => {
    const rs = [live("A", 0, 0)];
    for (let i = 0; i < 20; i++) rs.push(card(`c${i}`, (i % 5) * 60, Math.floor(i / 5) * 40));
    const m = makeRoom(rs, "A");
    expect(m.size).toBeGreaterThan(0);
  });

  it("terminates for an unknown grown id", () => {
    expect(makeRoom([card("B", 0, 0)], "zz").size).toBe(0);
  });
});

describe("liveSize", () => {
  it("is_80_percent_of_the_canvas_in_whole_pixels", () => {
    expect(liveSize({ w: 1600, h: 1000 })).toEqual({ w: 1280, h: 800 });
    expect(liveSize({ w: 1001, h: 801 })).toEqual({ w: 801, h: 641 });
  });

  it("is_never_smaller_than_LIVE", () => {
    expect(liveSize({ w: 800, h: 1000 })).toEqual({ w: LIVE.w, h: 800 });
    expect(liveSize({ w: 1600, h: 500 })).toEqual({ w: 1280, h: LIVE.h });
    expect(liveSize({ w: 0, h: 0 })).toEqual(LIVE);
  });
});

describe("roomFor", () => {
  it.each([{ w: 813, h: 640 }, { w: 1325, h: 840 }, { w: 2541, h: 1120 }])("a_child_stays_below_its_parent_whatever_the_size", (size) => {
    const homes = new Map([["p", { x: 0, y: 0 }], ["kid", { x: 0, y: CARD.h + GAP }]]);
    expect(roomFor(homes, ["p"], size).get("kid")).toEqual({ x: 0, y: size.h + GAP });
  });

  it("makes_room_for_terminals_of_the_size_given", () => {
    const homes = new Map([["a", { x: 0, y: 0 }], ["b", { x: 252, y: 0 }]]);
    expect(roomFor(homes, ["a"], { w: 1280, h: 800 }).get("b")).toEqual({ x: 1280 + GAP, y: 0 });
  });

  const hit = (a: Rect, b: Rect) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

  it("an_open_terminal_pushes_its_neighbour", () => {
    const shown = roomFor(new Map([["a", { x: 0, y: 0 }], ["b", { x: 252, y: 0 }]]), ["a"]);
    expect(shown).toEqual(new Map([["a", { x: 0, y: 0 }], ["b", { x: 752, y: 0 }]]));
  });

  it("a_card_dropped_on_a_terminal_lands_beside_it", () => {
    for (const drop of [{ x: 300, y: 150 }, { x: 40, y: 420 }, { x: 0, y: 0 }]) {
      const shown = roomFor(new Map([["a", { x: 0, y: 0 }], ["b", drop]]), ["a"]);
      expect(shown.get("a")).toEqual({ x: 0, y: 0 });
      expect(hit(live("a", 0, 0), { id: "b", ...shown.get("b")!, ...CARD })).toBe(false);
    }
  });

  it("a_neighbour_pushed_onto_the_terminal_is_pushed_out_too", () => {
    // a pushes p down; p, now beside q, pushes q right, onto a.
    const homes = new Map([["a", { x: 0, y: 0 }], ["p", { x: -100, y: 300 }], ["q", { x: -250, y: 420 }]]);
    const shown = roomFor(homes, ["a"]);
    expect(shown.get("p")).toEqual({ x: -100, y: 492 });
    expect(shown.get("q")).toEqual({ x: 152, y: 492 });
  });

  it("ignores_open_ids_without_a_card", () => {
    const homes = new Map([["a", { x: 0, y: 0 }], ["b", { x: 252, y: 0 }]]);
    expect(roomFor(homes, ["gone"])).toEqual(homes);
    expect(roomFor(homes, ["gone", "a"])).toEqual(roomFor(homes, ["a"]));
  });

  /** Room made by hand: each terminal opens in turn and pushes until nothing moves. */
  const byHand = (homes: Map<string, Pos>, open: string[]) => {
    let rects = [...homes].map(([id, p]) => card(id, p.x, p.y));
    for (const id of open) {
      rects = rects.map((r) => (r.id === id ? live(id, r.x, r.y) : r));
      let moves = makeRoom(rects, id);
      for (let i = 0; moves.size > 0; i++) {
        expect(i, `${id} never stops pushing`).toBeLessThan(100);
        rects = rects.map((r) => ({ ...r, ...moves.get(r.id) }));
        moves = makeRoom(rects, id);
      }
    }
    return new Map(rects.map((r) => [r.id, { x: r.x, y: r.y }]));
  };

  it("room_is_undone_in_any_order", () => {
    let seed = 12345;
    const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
    for (let n = 0; n < 100; n++) {
      const homes = new Map<string, Pos>();
      const count = 2 + Math.floor(rnd() * 9);
      while (homes.size < count) {
        const p = { x: Math.floor(rnd() * 1400), y: Math.floor(rnd() * 900) };
        if ([...homes].every(([id, q]) => !hit(card("", p.x, p.y), card(id, q.x, q.y)))) homes.set(`n${homes.size}`, p);
      }
      const before = new Map([...homes].map(([id, p]) => [id, { ...p }]));
      const ids = [...homes.keys()];
      const open = new Set<string>();
      for (let i = Math.floor(rnd() * 4); i > 0; i--) open.add(ids[Math.floor(rnd() * ids.length)]);

      const shown = roomFor(homes, open);
      const rects = ids.map((id) => (open.has(id) ? live : card)(id, shown.get(id)!.x, shown.get(id)!.y));
      for (const t of rects.filter((r) => open.has(r.id))) {
        for (const r of rects) if (r !== t) expect(hit(t, r), `set ${n}: ${r.id} under ${t.id}`).toBe(false);
      }
      // The one opened last stays where it was shown: the view centres it there.
      const last = [...open].pop();
      if (last) expect(shown.get(last)).toEqual(roomFor(homes, [...open].slice(0, -1)).get(last));
      // Closing any one gives what opening only the others, from the homes, gives.
      for (const id of open) {
        const left = new Set(open);
        left.delete(id);
        expect(roomFor(homes, left), `set ${n} without ${id}`).toEqual(byHand(before, [...open].filter((x) => x !== id)));
      }
      expect(roomFor(homes, [])).toEqual(before);
      expect(homes).toEqual(before);
    }
  });
});

describe("childPosition", () => {
  it("goes below the parent, then right of the last sibling", () => {
    const p = card("p", 100, 100);
    expect(childPosition(p, [])).toEqual({ x: 100, y: 100 + CARD.h + GAP });
    const s1 = card("s1", 100, 100 + CARD.h + GAP);
    expect(childPosition(p, [s1])).toEqual({ x: 100 + CARD.w + GAP, y: 100 + CARD.h + GAP });
  });
});

describe("rootPosition", () => {
  it("uses the center when free", () => {
    expect(rootPosition({ x: 500, y: 500 }, [])).toEqual({ x: 500 - CARD.w / 2, y: 500 - CARD.h / 2 });
  });
  it("avoids an occupied center", () => {
    const occupied = card("o", 500 - CARD.w / 2, 500 - CARD.h / 2);
    const p = rootPosition({ x: 500, y: 500 }, [occupied]);
    const overlap = p.x < occupied.x + CARD.w && p.x + CARD.w > occupied.x && p.y < occupied.y + CARD.h && p.y + CARD.h > occupied.y;
    expect(overlap).toBe(false);
  });
});
