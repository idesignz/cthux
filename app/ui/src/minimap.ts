import type { FlowEdge, FlowNode } from "./graph";
import type { SessionState } from "./protocol";
import { shownState } from "./sessions";
import { ROW_GAP } from "./tidy";

export type MiniRect = { id: string; x: number; y: number; w: number; h: number; state: SessionState };

/**
 * The nodes' bounding box scaled into `box`, keeping its aspect ratio and
 * centred along the side it doesn't fill. Pure; [] for no nodes.
 */
export function minimapRects(nodes: FlowNode[], box: { w: number; h: number }): MiniRect[] {
  if (nodes.length === 0) return [];
  const minX = Math.min(...nodes.map((n) => n.position.x));
  const minY = Math.min(...nodes.map((n) => n.position.y));
  const bw = Math.max(...nodes.map((n) => n.position.x + n.width)) - minX;
  const bh = Math.max(...nodes.map((n) => n.position.y + n.height)) - minY;
  const scale = Math.min(box.w / bw, box.h / bh);
  const ox = (box.w - bw * scale) / 2;
  const oy = (box.h - bh * scale) / 2;
  return nodes.map((n) => ({
    id: n.id,
    x: ox + (n.position.x - minX) * scale,
    y: oy + (n.position.y - minY) * scale,
    w: n.width * scale,
    h: n.height * scale,
    state: shownState(n.data.session),
  }));
}

/** A connector on the mini-map, as an SVG polyline's points; one to a further row runs beside the cards, as on the canvas. */
export function miniEdge(edge: FlowEdge, nodes: FlowNode[], rects: MiniRect[]): string {
  const a = rects.find((r) => r.id === edge.source);
  const b = rects.find((r) => r.id === edge.target);
  const source = nodes.find((n) => n.id === edge.source);
  if (!a || !b || !source) return "";
  const scale = a.w / source.width;
  const from = [a.x + a.w / 2, a.y + a.h];
  const to = [b.x + b.w / 2, b.y];
  const gap = ROW_GAP * scale;
  const via =
    edge.rail === null
      ? []
      : [
          [from[0] + edge.rail * scale, from[1] + gap],
          [from[0] + edge.rail * scale, to[1] - gap],
        ];
  return [from, ...via, to].map((p) => p.join(",")).join(" ");
}
