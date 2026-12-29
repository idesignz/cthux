import { useReactFlowStoreApi, type OnNodesChange, type ReactFlowInstance, type Viewport } from "@xyflow/react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { rectOf, type FlowNode } from "./graph";
import type { Pos } from "./protocol";
import type { SessionFlowNode } from "./SessionNode";
import { samePos } from "./sessions";
import { centredOn, FIT_OPTIONS, fitViewport, keepInPlace, panIntoView, SLIDE_MS, slideAt, viewAt } from "./view";

/**
 * Where the view is to go: the whole tree, or one card in the middle at 1:1,
 * or one card just inside, or (`uncover`) that only if a panel covers it and
 * no terminal is in use.
 */
type Aim = { all: true } | { centre: string } | { show: string } | { uncover: string };

/** A slide under way. */
interface Slide {
  from: ReadonlyMap<string, Pos>;
  to: ReadonlyMap<string, Pos>;
  /** `last`: where the last frame put the view. Null once the view is the user's. */
  view: { from: Viewport; to: Viewport; last: Viewport } | null;
  kept: string | null;
  aim: Aim | null;
  started: number;
  frame: number;
}

const sameView = (a: Viewport, b: Viewport) => a.x === b.x && a.y === b.y && a.zoom === b.zoom;
const placesOf = (nodes: { id: string; position: Pos }[]) => new Map(nodes.map((n) => [n.id, n.position]));

/** Off with "reduce motion", and where there is no way to tell. */
export const motionOn = () => typeof window.matchMedia === "function" && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * The layout's nodes, shown at `at`, keeping what React Flow tracks per
 * node: the measured size (while the size is unchanged) and the position of
 * a node being dragged. Unchanged nodes stay the same objects.
 */
function syncNodes(prev: SessionFlowNode[], next: FlowNode[], at: ReadonlyMap<string, Pos>): SessionFlowNode[] {
  const old = new Map(prev.map((n) => [n.id, n]));
  const nodes = next.map((n) => {
    const o = old.get(n.id);
    const position = o?.dragging ? o.position : at.get(n.id)!;
    const sameSize = o !== undefined && o.width === n.width && o.height === n.height;
    const same =
      sameSize &&
      o.data.session === n.data.session &&
      o.data.live === n.data.live &&
      o.data.selected === n.data.selected &&
      samePos(o.data.home, n.data.home) &&
      samePos(o.position, position);
    if (same) return o;
    return {
      ...n,
      position,
      dragging: o?.dragging,
      measured: sameSize ? o.measured : undefined,
      dragHandle: n.data.live ? ".live-header" : undefined,
    };
  });
  return nodes.length === prev.length && nodes.every((n, i) => n === prev[i]) ? prev : nodes;
}

/** One frame of a slide: only positions change, and never a dragged node's. */
function moveNodes(nodes: SessionFlowNode[], at: ReadonlyMap<string, Pos>): SessionFlowNode[] {
  return nodes.map((n) => {
    const p = at.get(n.id);
    return !p || n.dragging || samePos(n.position, p) ? n : { ...n, position: p };
  });
}

/**
 * The card that keeps its place on screen, from what changed between `was`
 * and `now`. `typing`: the selected terminal has the keyboard, so it stays
 * under your eyes even when someone else's new card would move it. `before`:
 * the card kept by the slide this change interrupts.
 */
function keptCard(was: FlowNode[], now: FlowNode[], tidy: boolean, typing: boolean, before: string | null): string | null {
  const old = new Map(was.map((n) => [n.id, n]));
  const closed = now.find((n) => !n.data.live && old.get(n.id)?.data.live);
  if (closed) return closed.id;
  const terminal = now.find((n) => n.data.selected && n.data.live);
  if (terminal && typing) return terminal.id;
  const ids = new Set(now.map((n) => n.id));
  const parentOfNew = now
    .filter((n) => !old.has(n.id))
    .map((n) => n.data.session.parent)
    .find((id) => id !== null && ids.has(id) && old.has(id));
  if (parentOfNew) return parentOfNew;
  if (before && ids.has(before)) return before;
  if (terminal) return terminal.id;
  if (!tidy || now.length === 0) return null;
  // The first root: the top row's leftmost card.
  return now.reduce((a, b) => (b.position.y - a.position.y || b.position.x - a.position.x) < 0 ? b : a).id;
}

/**
 * The canvas's nodes, and its view as far as it follows them. When the
 * layout changes, cards slide to their new places and the view pans so that
 * one card keeps its place on screen, unless it is sent somewhere (`aimAt`).
 * `covered`: how much of the view's right side, in screen pixels, is hidden
 * behind a panel: a card brought into view stays clear of it.
 */
export function useSlide(rf: ReactFlowInstance<SessionFlowNode>, layout: FlowNode[], tidy: boolean, typing: boolean, covered: number) {
  const { viewportStore } = useReactFlowStoreApi();
  const [nodes, setNodes] = useState(() => syncNodes([], layout, placesOf(layout)));
  const nodesRef = useRef(nodes);
  nodesRef.current = nodes;
  const onNodesChange = useCallback<OnNodesChange<SessionFlowNode>>((changes) => setNodes((ns) => changes.applyTo(ns)), []);

  const slide = useRef<Slide | null>(null);
  const stop = useCallback(() => {
    if (slide.current) cancelAnimationFrame(slide.current.frame);
    slide.current = null;
  }, []);
  useEffect(() => stop, [stop]);

  /** The slide under way. A pan, a zoom or a drag of yours since its last frame takes the view over. */
  const current = useCallback(() => {
    const s = slide.current;
    if (s?.view && (nodesRef.current.some((n) => n.dragging) || !sameView(rf.getViewport(), s.view.last))) {
      s.view = null;
      s.aim = null;
    }
    return s;
  }, [rf]);

  const step = useCallback(() => {
    const s = current();
    if (!s) return;
    const t = Math.min(1, (performance.now() - s.started) / SLIDE_MS);
    // Before anything renders: a layout change rendered along with this
    // frame starts the next slide.
    if (t < 1) s.frame = requestAnimationFrame(step);
    else slide.current = null;
    if (s.view) {
      const v = viewAt(s.view.from, s.view.to, t);
      if (!sameView(v, s.view.last)) void rf.setViewport(v);
      s.view.last = v;
    }
    // React Flow moves the view at once, the nodes when React renders. Both
    // must be in the same paint, or the kept card would tremble.
    if (s.from.size > 0) flushSync(() => setNodes((ns) => moveNodes(ns, slideAt(s.from, s.to, t))));
  }, [rf, current]);

  // What the next layout change (or `again`) is about.
  const [again, setAgain] = useState(0);
  const aim = useRef<Aim | null>(null);
  const drop = useRef(false);
  const last = useRef(layout);

  // Before the paint, so that no frame shows the new layout half applied.
  useLayoutEffect(() => {
    const was = last.current;
    last.current = layout;
    const isDrop = drop.current;
    drop.current = false;
    const asked = aim.current && "uncover" in aim.current && typing ? null : aim.current;
    aim.current = null;

    const running = current();
    const shown = placesOf(nodes);
    const to = placesOf(layout);
    const moving = motionOn();
    // Other news of the sessions while the cards are on their way there: the slide goes on.
    if (running && moving && !isDrop && !asked && layout.every((n) => samePos(running.to.get(n.id) ?? n.position, n.position))) {
      setNodes((ns) => syncNodes(ns, layout, slideAt(shown, to, 0)));
      return;
    }
    stop();

    // A drag, or a drop, moves no view: the card is under the pointer.
    const still = isDrop || nodes.some((n) => n.dragging);
    const goal = still ? null : (asked ?? running?.aim ?? null);
    const kept = still ? null : keptCard(was, layout, tidy, typing, running?.kept ?? null);
    const view = rf.getViewport();
    const { width: w, height: h } = viewportStore.getState();
    let end = view;
    const [keptWas, keptIs] = [kept && shown.get(kept), kept && to.get(kept)];
    if (keptWas && keptIs) end = keepInPlace(view, keptWas, keptIs);
    const card = (id: string) => layout.find((n) => n.id === id);
    const centre = goal && "centre" in goal ? card(goal.centre) : undefined;
    const show = goal && "show" in goal ? card(goal.show) : undefined;
    const uncover = goal && "uncover" in goal ? card(goal.uncover) : undefined;
    const free = { w: w - covered, h };
    if (centre) {
      const r = rectOf(centre);
      end = centredOn(r, free);
      // Wider than the room beside a panel: its left edge shows.
      if (covered > 0 && r.w > free.w) end = { ...end, x: panIntoView(end, r, free).x };
    } else if (show) end = panIntoView(end, rectOf(show), free);
    else if (uncover && (uncover.position.x + uncover.width) * end.zoom + end.x > free.w) end = panIntoView(end, rectOf(uncover), free);
    else if (goal && "all" in goal && layout.length > 0) end = fitViewport(layout.map(rectOf), { w, h });

    if (!moving) {
      setNodes((ns) => syncNodes(ns, layout, to));
      if (centre && covered === 0) void rf.setCenter(centre.position.x + centre.width / 2, centre.position.y + centre.height / 2, { zoom: 1 });
      else if (!sameView(view, end)) void rf.setViewport(end);
      return;
    }
    // A drop point is saved rounded: that card is where it belongs.
    const there = (p: Pos, q: Pos) => samePos(p, q) || (isDrop && Math.hypot(p.x - q.x, p.y - q.y) < 1);
    const from = new Map([...shown].filter(([id, p]) => to.has(id) && !there(p, to.get(id)!)));
    setNodes((ns) => syncNodes(ns, layout, slideAt(from, to, 0)));
    if (from.size === 0 && sameView(view, end)) return;
    slide.current = {
      from,
      to,
      view: still ? null : { from: view, to: end, last: view },
      kept,
      aim: goal,
      started: performance.now(),
      frame: requestAnimationFrame(step),
    };
    // `nodes`, `tidy`, `typing` and `covered` are read as of the change.
  }, [layout, again]);

  /** Sends the view there, along with the layout change this event makes, if any. */
  const aimAt = useCallback((to: Aim) => {
    aim.current = to;
    setAgain((n) => n + 1);
  }, []);
  /** Cards were dropped: call it with the moves this makes. A card that didn't move goes back to its place. */
  const dropped = useCallback(() => {
    drop.current = true;
    setAgain((n) => n + 1);
  }, []);
  /** The whole tree in view; with cards on their way, where it will be. */
  const fit = useCallback(() => {
    if (slide.current) aimAt({ all: true });
    else void rf.fitView(FIT_OPTIONS);
  }, [rf, aimAt]);
  /** Where the view is, or will be at the end of a slide. */
  const viewport = useCallback(() => slide.current?.view?.to ?? rf.getViewport(), [rf]);

  return { nodes, onNodesChange, aimAt, dropped, fit, viewport };
}
