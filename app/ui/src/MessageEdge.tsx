import { BaseEdge, EdgeLabelRenderer, useInternalNode, type Edge, type EdgeProps, type InternalNode } from "@xyflow/react";
import { createContext, useContext, useMemo } from "react";
import { faintPath, labelTime, type EdgeShape } from "./edgePath";
import { CARD } from "./layout";
import { PULSE_MS, type EdgeDecor, type HistoryTarget } from "./messages";
import type { SessionState } from "./protocol";
import { SummonedContext } from "./summon";
import { tendril, type Tendril } from "./tendril";
import { TendrilShape } from "./TendrilShape";

/** What edges and nodes need from the canvas about messages. */
export interface Messages {
  open: (t: HistoryTarget) => void;
  /** The newest message `id` sent, as one line. */
  reportOf: (id: string) => { to: string; line: string } | null;
  countOf: (id: string) => number;
  /** A session's name as its messages show it. */
  nameOf: (id: string) => string;
}

export const MessagesContext = createContext<Messages | null>(null);
/** The canvas's clock, for labels that say today or a date. */
export const NowContext = createContext<number>(0);

/** `a` and `b` are the two ends; `ghost` marks a faint line for a pair without a tree edge; `rail`: where the line to a further row of children runs down, from the parent's centre, else null; `root`: how far beside the parent's port the line starts; `state`: what the child's eye shows. */
export type MessageEdgeData = { a: string; b: string; ghost: boolean; rail: number | null; root: number; state: SessionState } & EdgeDecor;
export type MessageFlowEdge = Edge<MessageEdgeData, "message">;

const INTERACTION_WIDTH = 16;
/** A tendril's centre line takes the clicks and carries the pulse; what shows is its outline. */
const UNSEEN = { stroke: "none" };
const GHOST_STYLE = { strokeDasharray: "6 4", opacity: 0.25 };

/** A node's rect on the canvas; a card's size until it is measured. */
export const rectOf = (n: InternalNode) => ({
  x: n.internals.positionAbsolute.x,
  y: n.internals.positionAbsolute.y,
  w: n.measured.width ?? n.width ?? CARD.w,
  h: n.measured.height ?? n.height ?? CARD.h,
});

/**
 * Starts a pulse as it mounts. Each edge has its own `<svg>`, whose timeline
 * began when the edge did: a default `begin` of 0 s would already be over
 * for an edge drawn earlier. Module-level, so a re-render never restarts it.
 */
const startPulse = (el: SVGElement | null) => void (el as Partial<SVGAnimationElement> | null)?.beginElement?.();

/** A tree edge (a tendril) or a faint line (dashed) with a message count and a pulse from the sender. */
export function MessageEdge(props: EdgeProps<MessageFlowEdge>) {
  return props.data?.ghost ? <FaintLine {...props} /> : <Connector {...props} />;
}

function Connector(props: EdgeProps<MessageFlowEdge>) {
  const { sourceX, sourceY, targetX, targetY, data } = props;
  const rail = data?.rail ?? null;
  const root = data?.root ?? 0;
  // Messages re-render an edge that hasn't moved.
  const shape = useMemo(
    () => tendril({ x: sourceX, y: sourceY }, { x: targetX, y: targetY }, rail, root),
    [sourceX, sourceY, targetX, targetY, rail, root],
  );
  return <EdgeLine {...props} shape={shape} />;
}

/** Drawn from its cards' rects, which only a faint line needs to follow. */
function FaintLine(props: EdgeProps<MessageFlowEdge>) {
  const a = useInternalNode(props.source);
  const b = useInternalNode(props.target);
  return a && b ? <EdgeLine {...props} shape={faintPath(rectOf(a), rectOf(b))} /> : null;
}

function EdgeLine({ source, target, sourceX, sourceY, targetX, targetY, style, data, shape }: EdgeProps<MessageFlowEdge> & { shape: EdgeShape | Tendril }) {
  const { path, label } = shape;
  const ctx = useContext(MessagesContext);
  const now = useContext(NowContext);
  const summoned = useContext(SummonedContext);
  if (!data) return <BaseEdge path={path} style={style} interactionWidth={INTERACTION_WIDTH} />;
  const { a, b, count, last, pulse, root, state } = data;
  return (
    <>
      <BaseEdge path={path} style={"outline" in shape ? UNSEEN : { ...style, ...GHOST_STYLE }} interactionWidth={INTERACTION_WIDTH} />
      {"outline" in shape && (
        <TendrilShape
          id={`tendril-${target}`}
          shape={shape}
          from={{ x: sourceX + root, y: sourceY }}
          to={{ x: targetX, y: targetY }}
          state={state}
          grow={summoned.has(target) ? "out" : null}
        />
      )}
      {pulse && (
        // A new message is a new pulse: keyed, so it mounts (and starts) again.
        <circle key={`${pulse.from}@${pulse.at}`} r={4} className="msg-pulse">
          <animateMotion
            ref={startPulse}
            begin="indefinite"
            dur={`${PULSE_MS / 1000}s`}
            path={path}
            calcMode="linear"
            keyTimes="0;1"
            keyPoints={pulse.from === source ? "0;1" : "1;0"}
            fill="freeze"
          />
        </circle>
      )}
      {count > 0 && (
        <EdgeLabelRenderer>
          <button
            type="button"
            className="edge-count nodrag nopan"
            style={{ transform: `translate(-50%, -50%) translate(${label.x}px, ${label.y}px)` }}
            aria-label={`Messages between ${ctx?.nameOf(a) ?? a} and ${ctx?.nameOf(b) ?? b}`}
            onClick={(e) => {
              e.stopPropagation();
              ctx?.open({ kind: "pair", a, b });
            }}
          >
            {`✉ ${count}${last !== null ? ` · ${labelTime(last, now)}` : ""}`}
          </button>
        </EdgeLabelRenderer>
      )}
    </>
  );
}
