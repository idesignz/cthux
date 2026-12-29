import { describe, expect, it } from "vitest";
import type { FlowNode } from "./graph";
import { miniEdge, minimapRects } from "./minimap";
import type { SessionInfo, SessionState } from "./protocol";

const node = (id: string, x: number, y: number, w = 220, h = 112, state: SessionState = "idle"): FlowNode => ({
  id,
  type: "session",
  position: { x, y },
  width: w,
  height: h,
  data: { session: { id, state, asked: [] as SessionInfo["asked"] } as SessionInfo, live: false, selected: false, home: { x, y } },
});

const BOX = { w: 160, h: 100 };

describe("minimapRects", () => {
  it("gives [] for no nodes", () => expect(minimapRects([], BOX)).toEqual([]));

  it("centres a single node and fills the box along one side", () => {
    const [r] = minimapRects([node("a", 500, -300)], BOX);
    expect(r.x + r.w / 2).toBeCloseTo(80);
    expect(r.y + r.h / 2).toBeCloseTo(50);
    expect(r.w / r.h).toBeCloseTo(220 / 112);
    expect(r.w).toBeCloseTo(160);
    expect(r.h).toBeLessThanOrEqual(100);
  });

  it("preserves the aspect ratio and keeps ids and states", () => {
    // Bounding box 1220 × 860: the height limits the scale.
    const nodes = [node("a", 0, 0), node("b", 1000, 0, 220, 112, "working"), node("c", 0, 400, 720, 460, "needs_you")];
    const rs = minimapRects(nodes, BOX);
    const s = 100 / 860;
    const left = (160 - 1220 * s) / 2;
    const at = (id: string) => rs.find((r) => r.id === id)!;
    expect(rs.map((r) => [r.id, r.state])).toEqual([
      ["a", "idle"],
      ["b", "working"],
      ["c", "needs_you"],
    ]);
    expect(at("a").x).toBeCloseTo(left);
    expect(at("a").y).toBeCloseTo(0);
    expect(at("b").x - at("a").x).toBeCloseTo(1000 * s);
    expect(at("c").y - at("a").y).toBeCloseTo(400 * s);
    expect(at("c").y + at("c").h).toBeCloseTo(100);
    for (const r of rs) {
      const n = nodes.find((x) => x.id === r.id)!;
      expect(r.w).toBeCloseTo(n.width * s);
      expect(r.h).toBeCloseTo(n.height * s);
    }
  });
});

describe("miniEdge", () => {
  const nodes = [node("p", 284, 0), node("a", 32, 192), node("b", 284, 192), node("d", 32, 384)];
  const rects = minimapRects(nodes, BOX);
  const edge = (target: string, rail: number | null) =>
    miniEdge({ id: target, source: "p", target, rail, root: 0, state: "idle" }, nodes, rects)
      .split(" ")
      .map((p) => p.split(",").map(Number));
  const at = (id: string) => rects.find((r) => r.id === id)!;

  it("runs straight from card to card", () => {
    const [from, to] = edge("a", null);
    expect(from).toEqual([at("p").x + at("p").w / 2, at("p").y + at("p").h]);
    expect(to).toEqual([at("a").x + at("a").w / 2, at("a").y]);
  });

  it("runs beside the cards to a further row", () => {
    const pts = edge("d", 16 - 394);
    expect(pts).toHaveLength(4);
    expect(pts[1][0]).toBeCloseTo(pts[2][0]);
    expect(pts[1][0]).toBeLessThan(at("a").x);
    expect(pts[1][1]).toBeLessThanOrEqual(at("a").y + 0.01);
    expect(pts[2][1]).toBeGreaterThanOrEqual(at("a").y + at("a").h - 0.01);
  });

  it("is empty when a card is missing", () => expect(miniEdge({ id: "x", source: "p", target: "gone", rail: null, root: 0, state: "idle" }, nodes, rects)).toBe(""));
});
