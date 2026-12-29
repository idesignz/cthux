import { describe, expect, it } from "vitest";
import { CARD, LIVE } from "./layout";
import { centredOn, fitViewport, keepInPlace, panIntoView, slideAt, viewAt } from "./view";

const VIEW = { w: 1000, h: 800 };
const card = (x: number, y: number) => ({ id: "c", x, y, ...CARD });
const live = (x: number, y: number) => ({ id: "t", x, y, ...LIVE });

describe("slideAt", () => {
  const from = new Map([["a", { x: 0.1, y: 10 }], ["b", { x: 50, y: 50 }]]);
  const to = new Map([["a", { x: 100.3, y: -30 }], ["b", { x: 50, y: 50 }], ["new", { x: 7, y: 8 }]]);

  it("slide_starts_and_ends_exactly", () => {
    expect(slideAt(from, to, 0)).toEqual(new Map([...from, ["new", { x: 7, y: 8 }]]));
    expect(slideAt(from, to, 1)).toEqual(to);
    const half = slideAt(from, to, 0.5);
    expect(half.get("a")!.x).toBeGreaterThan(50.2);
    expect(half.get("a")!.x).toBeLessThan(100.3);
    expect(half.get("a")!.y).toBeLessThan(-10);
    expect(half.get("b")).toEqual({ x: 50, y: 50 });
    expect(half.get("new")).toEqual({ x: 7, y: 8 });
  });

  it("cards_that_are_gone_are_left_out", () => {
    expect([...slideAt(from, new Map([["b", { x: 0, y: 0 }]]), 0.5).keys()]).toEqual(["b"]);
  });
});

describe("keepInPlace", () => {
  it("keep_in_place", () => {
    expect(keepInPlace({ x: 10, y: 5, zoom: 0.5 }, { x: 0, y: 0 }, { x: 100, y: 40 })).toEqual({ x: -40, y: -15, zoom: 0.5 });
  });

  it("the_kept_card_holds_at_every_step_of_a_slide", () => {
    const from = new Map([["a", { x: 13, y: 700 }]]);
    const to = new Map([["a", { x: 640, y: 192 }]]);
    const start = { x: -31.7, y: 12.25, zoom: 0.7 };
    const end = keepInPlace(start, from.get("a")!, to.get("a")!);
    for (const t of [0, 0.1, 0.37, 0.5, 0.93, 1]) {
      const p = slideAt(from, to, t).get("a")!;
      const v = viewAt(start, end, t);
      expect(p.x * v.zoom + v.x).toBeCloseTo(13 * 0.7 - 31.7, 9);
      expect(p.y * v.zoom + v.y).toBeCloseTo(700 * 0.7 + 12.25, 9);
    }
    expect(viewAt(start, end, 0)).toEqual(start);
    expect(viewAt(start, end, 1)).toEqual(end);
  });
});

describe("panIntoView", () => {
  it("pan_into_view_moves_as_little_as_needed", () => {
    const v = { x: 0, y: 0, zoom: 1 };
    expect(panIntoView(v, card(300, 300), VIEW)).toEqual(v);
    // Its right edge 100 px past the view's.
    expect(panIntoView(v, card(VIEW.w + 100 - CARD.w, 300), VIEW)).toEqual({ x: -124, y: 0, zoom: 1 });
    expect(panIntoView(v, card(-50, VIEW.h), VIEW)).toEqual({ x: 74, y: -(CARD.h + 24), zoom: 1 });
    // A terminal larger than the view: its top left.
    expect(panIntoView(v, live(900, 700), { w: 600, h: 400 })).toEqual({ x: 24 - 900, y: 24 - 700, zoom: 1 });
  });

  it("margins_are_screen_pixels_at_any_zoom", () => {
    const v = panIntoView({ x: 0, y: 0, zoom: 0.5 }, card(2000, -100), VIEW);
    expect(v).toEqual({ x: 1000 - 24 - (2000 + CARD.w) * 0.5, y: 24 + 50, zoom: 0.5 });
  });
});

describe("fitViewport", () => {
  it("fit_never_zooms_past_1", () => {
    expect(fitViewport([card(0, 0)], VIEW)).toEqual({ x: 390, y: 344, zoom: 1 });
  });

  it("fit_shows_every_card_with_room_around", () => {
    const rects = [card(-400, 0), live(1500, 900)];
    const v = fitViewport(rects, VIEW);
    // As wide as 15 % on each side allow; in height there is more room.
    expect(v.zoom).toBeCloseTo((0.7 * VIEW.w) / (400 + 1500 + LIVE.w), 9);
    expect(-400 * v.zoom + v.x).toBeCloseTo(150, 6);
    expect((1500 + LIVE.w) * v.zoom + v.x).toBeCloseTo(850, 6);
    expect(v.y).toBeGreaterThan(120);
    expect((900 + LIVE.h) * v.zoom + v.y).toBeLessThan(VIEW.h - 120);
  });

  it("fit_stops_at_the_smallest_zoom", () => {
    expect(fitViewport([card(0, 0), card(90_000, 0)], VIEW).zoom).toBe(0.1);
  });
});

describe("centredOn", () => {
  it("centres_a_card_at_1_to_1", () => {
    expect(centredOn(live(100, 50), VIEW)).toEqual({ x: 500 - 460, y: 400 - 280, zoom: 1 });
  });
});
