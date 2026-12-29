import { createContext, useEffect, useState } from "react";
import type { FlowEdge, FlowNode } from "./graph";
import type { Pos } from "./protocol";
import { motionOn } from "./useSlide";

/** A little longer than the animations in styles.css. */
const SUMMON_MS = 450;
const BANISH_MS = 350;

/** The card of a session that ended, where it was shown, and its line. `parent`: its parent's card at that time. */
export type Gone = { node: FlowNode; line: { edge: FlowEdge; parent: FlowNode } | null };

/** The sessions that have just appeared. */
export const SummonedContext = createContext<ReadonlySet<string>>(new Set());

type Flow = { nodes: FlowNode[]; edges: FlowEdge[] };
const NONE: { summoned: ReadonlySet<string>; banished: Gone[] } = { summoned: new Set(), banished: [] };

/**
 * Who has just appeared on the canvas and who has just left it, each for a
 * moment. `shown`: the cards as they are on screen, which still have the
 * place of one that left. The first canvas summons nobody.
 */
export function useSummon(flow: Flow, shown: { id: string; position: Pos }[]) {
  const [was, setWas] = useState(flow);
  const [now, setNow] = useState(NONE);
  // While rendering, so that no frame shows the finished card first.
  if (was !== flow) {
    setWas(flow);
    const next = motionOn() ? changed(was, flow, shown, now) : NONE;
    if (next !== now) setNow(next);
  }
  // Another one restarts the time of all: their animations are over by then.
  useEffect(() => {
    if (now === NONE) return;
    const timer = setTimeout(() => setNow(NONE), now.summoned.size > 0 ? SUMMON_MS : BANISH_MS);
    return () => clearTimeout(timer);
  }, [now]);
  return now;
}

function changed(was: Flow, flow: Flow, shown: { id: string; position: Pos }[], now: typeof NONE): typeof NONE {
  const before = new Set(was.nodes.map((n) => n.id));
  const here = new Set(flow.nodes.map((n) => n.id));
  const added = flow.nodes.filter((n) => !before.has(n.id));
  const left = was.nodes.filter((n) => !here.has(n.id));
  if (added.length === 0 && left.length === 0) return now;
  const at = new Map(shown.map((n) => [n.id, n.position]));
  const place = (n: FlowNode): FlowNode => ({ ...n, position: at.get(n.id) ?? n.position });
  const gone = left.map((n): Gone => {
    const edge = was.edges.find((e) => e.target === n.id);
    const parent = edge && was.nodes.find((p) => p.id === edge.source);
    return { node: place(n), line: edge && parent ? { edge, parent: place(parent) } : null };
  });
  return {
    summoned: new Set([...now.summoned, ...added.map((n) => n.id)].filter((id) => here.has(id))),
    banished: [...now.banished.filter((g) => !here.has(g.node.id)), ...gone],
  };
}
