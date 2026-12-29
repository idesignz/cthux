import { describe, expect, it } from "vitest";
import { CARD, LIVE } from "./layout";
import { tidyLayout, type TidyItem } from "./tidy";

const item = (id: string, parent: string | null, size = CARD, position: TidyItem["position"] = null, createdAt: number | null = null): TidyItem => ({
  id,
  parent,
  ...size,
  position,
  createdAt,
});
const C = (id: string, parent: string | null) => item(id, parent);
const L = (id: string, parent: string | null) => item(id, parent, LIVE);

describe("tidyLayout", () => {
  it("three_children_under_a_centred_root", () => {
    const t = tidyLayout([C("main", null), C("a", "main"), C("b", "main"), C("c", "main")]);
    expect(t.at.get("main")).toEqual({ x: 252, y: 0 });
    expect(t.at.get("a")).toEqual({ x: 0, y: 192 });
    expect(t.at.get("b")).toEqual({ x: 252, y: 192 });
    expect(t.at.get("c")).toEqual({ x: 504, y: 192 });
  });

  const open = (b: TidyItem) => [C("main", null), C("a", "main"), b, C("c", "main"), C("d", "b"), C("e", "a")];

  it("an_open_card_makes_room", () => {
    const t = tidyLayout(open(L("b", "main")));
    expect(t.at.get("main")).toEqual({ x: 502, y: 0 });
    expect(t.at.get("a")).toEqual({ x: 0, y: 192 });
    expect(t.at.get("b")).toEqual({ x: 252, y: 192 });
    expect(t.at.get("c")).toEqual({ x: 1004, y: 192 });
    // a is still a card, so its child stays right below it.
    expect(t.at.get("e")).toEqual({ x: 0, y: 384 });
    expect(t.at.get("d")).toEqual({ x: 502, y: 732 });
  });

  it("closing_restores_exactly", () => {
    const before = tidyLayout(open(C("b", "main")));
    tidyLayout(open(L("b", "main")));
    expect(tidyLayout(open(C("b", "main")))).toEqual(before);
  });

  it("a_parent_never_leaves_its_span", () => {
    const t = tidyLayout([L("p", null), C("a", "p"), C("b", "p"), C("b1", "b"), C("b2", "b")]);
    expect(t.at.get("p")!.x).toBe(0);
  });

  it("trees_stand_side_by_side", () => {
    const t = tidyLayout([C("r1", null), C("r2", null), C("k1", "r1"), C("k2", "r1")]);
    expect(t.at.get("r1")).toEqual({ x: 126, y: 0 });
    expect(t.at.get("r2")).toEqual({ x: 568, y: 0 });
  });

  it("keeps_the_order_you_had", () => {
    const kids = (xs: [string, number, number][]) =>
      [C("p", null), ...xs.map(([id, x, y]) => item(id, "p", CARD, { x, y }))];
    const order = (items: TidyItem[]) =>
      ["a", "b", "c", "d"]
        .filter((id) => tidyLayout(items).at.has(id))
        .sort((i, j) => tidyLayout(items).at.get(i)!.x - tidyLayout(items).at.get(j)!.x);
    expect(order(kids([["a", 500, 0], ["b", 0, 0], ["c", 250, 0]]))).toEqual(["b", "c", "a"]);
    // equal x: by y
    expect(order(kids([["a", 0, 90], ["b", 0, 10]]))).toEqual(["b", "a"]);
    // no position last; by createdAt, null first
    const items = [
      C("p", null),
      item("a", "p", CARD, null, 5),
      item("b", "p", CARD, null, null),
      item("c", "p", CARD, { x: 900, y: 0 }, 9),
      item("d", "p", CARD, null, 2),
    ];
    expect(order(items)).toEqual(["c", "b", "d", "a"]);
  });

  it("odd_parents_become_roots", () => {
    const t = tidyLayout([C("x", "ghost"), C("a", "b"), C("b", "a"), C("self", "self"), C("k", "a")]);
    for (const id of ["x", "a", "b", "self", "k"]) {
      const p = t.at.get(id)!;
      expect(Number.isFinite(p.x) && Number.isFinite(p.y)).toBe(true);
    }
    // a is the first of its loop in list order, so it is a root; b hangs below it
    expect(t.at.get("a")!.y).toBe(0);
    expect(t.at.get("b")!.y).toBe(192);
  });

  const row = (...extra: TidyItem[]) => [C("main", null), ...["a", "b", "c", "d"].map((id) => extra.find((x) => x.id === id) ?? C(id, "main")), ...extra.filter((x) => x.id.length > 1)];

  it("four_children_make_two_lines", () => {
    const t = tidyLayout(row(), 3);
    expect(Object.fromEntries(t.at)).toEqual({
      main: { x: 284, y: 0 },
      a: { x: 32, y: 192 },
      b: { x: 284, y: 192 },
      c: { x: 536, y: 192 },
      d: { x: 32, y: 384 },
    });
    // In the strip left of the lines, from the middle of main.
    expect([...t.rail]).toEqual([["d", 16 - 394]]);
  });

  it("a_line_starts_below_the_tallest_branch", () => {
    const t = tidyLayout(row(C("b1", "b")), 3);
    expect(t.at.get("b1")).toEqual({ x: 284, y: 384 });
    expect(t.at.get("d")).toEqual({ x: 32, y: 576 });
  });

  it("an_open_terminal_moves_only_what_is_below_it", () => {
    const t = tidyLayout(row(L("b", "main"), C("a1", "a"), C("b1", "b")), 3);
    expect([t.at.get("a")!.y, t.at.get("b")!.y, t.at.get("c")!.y]).toEqual([192, 192, 192]);
    expect(t.at.get("a1")!.y).toBe(384);
    expect(t.at.get("b1")!.y).toBe(192 + 460 + 80);
    expect(t.at.get("d")!.y).toBe(192 + 460 + 80 + 112 + 80);
  });

  it("one_per_row", () => {
    const t = tidyLayout([C("main", null), C("a", "main"), C("b", "main")], 1);
    expect([t.at.get("a"), t.at.get("b")]).toEqual([{ x: 32, y: 192 }, { x: 32, y: 384 }]);
    expect([...t.rail.keys()]).toEqual(["b"]);
  });

  it("roots_never_wrap", () => {
    const t = tidyLayout(["p", "q", "r", "s"].map((id) => C(id, null)), 1);
    expect([...t.at.values()].map((p) => p.y)).toEqual([0, 0, 0, 0]);
  });

  it("nothing_to_wrap_changes_nothing", () => {
    const items = [C("m", null), C("a", "m"), C("b", "m"), C("c", "m"), C("a1", "a"), C("a2", "a"), C("c1", "c"), C("d1", "c1"), C("n", null)];
    const t = tidyLayout(items, 3);
    expect(t).toEqual(tidyLayout(items));
    const depth = { m: 0, n: 0, a: 1, b: 1, c: 1, a1: 2, a2: 2, c1: 2, d1: 3 };
    for (const [id, d] of Object.entries(depth)) expect(t.at.get(id)!.y).toBe(d * 192);
  });

  it("a_deep_chain_does_not_overflow", () => {
    const chain = Array.from({ length: 20_000 }, (_, i) => C(`n${i}`, i === 0 ? null : `n${i - 1}`));
    expect(tidyLayout(chain, 3).at.get("n19999")).toEqual({ x: 0, y: 19_999 * 192 });
  });

  it.each([1, 2, 3, Infinity])("random_trees_never_overlap: %s per row", (perRow) => {
    let seed = 12345;
    const rnd = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
    for (let n = 0; n < 200; n++) {
      const count = 2 + Math.floor(rnd() * 29);
      const items: TidyItem[] = [];
      for (let i = 0; i < count; i++) {
        const parent = i === 0 || rnd() < 0.1 ? null : `n${Math.floor(rnd() * i)}`;
        const pos = rnd() < 0.5 ? { x: Math.floor(rnd() * 2000), y: Math.floor(rnd() * 2000) } : null;
        items.push(item(`n${i}`, parent, rnd() < 0.33 ? LIVE : CARD, pos, rnd() < 0.5 ? null : Math.floor(rnd() * 100)));
      }
      const { at, rail } = tidyLayout(items, perRow);
      expect(at.size).toBe(count);
      const byId = new Map(items.map((it) => [it.id, it]));
      const rect = (it: TidyItem) => ({ ...at.get(it.id)!, w: it.w, h: it.h });
      for (let i = 0; i < count; i++) {
        for (let j = i + 1; j < count; j++) {
          const a = rect(items[i]), b = rect(items[j]);
          const hit = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
          expect(hit, `${items[i].id} overlaps ${items[j].id} in tree ${n}`).toBe(false);
        }
      }
      // siblings in order of the ranking; a parent lies within its children's extent
      const kids = new Map<string, TidyItem[]>();
      for (const it of items) if (it.parent) kids.set(it.parent, [...(kids.get(it.parent) ?? []), it]);
      for (const [pid, ks] of kids) {
        const ranked = [...ks].sort((a, b) => {
          if (!!a.position !== !!b.position) return a.position ? -1 : 1;
          if (a.position && b.position && (a.position.x !== b.position.x || a.position.y !== b.position.y))
            return a.position.x !== b.position.x ? a.position.x - b.position.x : a.position.y - b.position.y;
          if (a.createdAt !== b.createdAt) return a.createdAt === null ? -1 : b.createdAt === null ? 1 : a.createdAt - b.createdAt;
          return items.indexOf(a) - items.indexOf(b);
        });
        for (let i = 0; i < ranked.length; i += perRow) {
          const line = ranked.slice(i, i + perRow).map((k) => at.get(k.id)!);
          expect(line.map((k) => k.x)).toEqual(line.map((k) => k.x).sort((p, q) => p - q));
          expect(new Set(line.map((k) => k.y)).size).toBe(1);
          if (perRow === Infinity) break;
        }
        const p = byId.get(pid)!;
        const px = at.get(pid)!.x;
        const first = ranked.slice(0, perRow);
        const left = Math.min(...first.map((k) => at.get(k.id)!.x));
        const right = Math.max(...first.map((k) => at.get(k.id)!.x + k.w));
        // With a wide later line, an open parent may be too wide to centre over a narrow first one.
        const slack = perRow === Infinity ? 1 : p.w / 2;
        expect(px + p.w / 2).toBeGreaterThanOrEqual(left - slack);
        expect(px + p.w / 2).toBeLessThanOrEqual(right + slack);
        // Later lines hang on a rail that meets no card.
        ranked.forEach((k, i) => expect(rail.has(k.id)).toBe(i >= perRow));
        for (const k of ranked.slice(perRow)) {
          const x = px + p.w / 2 + rail.get(k.id)!;
          const [top, bottom] = [at.get(pid)!.y + p.h + 80, at.get(k.id)!.y - 80];
          expect(bottom).toBeGreaterThanOrEqual(top);
          const met = items.filter((it) => {
            const r = rect(it);
            return r.x < x + 5 && x - 5 < r.x + r.w && r.y < bottom && top < r.y + r.h;
          });
          expect(met.map((m) => m.id), `the rail to ${k.id} in tree ${n}`).toEqual([]);
        }
      }
    }
  });
});
