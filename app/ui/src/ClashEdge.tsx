import { BaseEdge, EdgeLabelRenderer, useInternalNode, type Edge, type EdgeProps } from "@xyflow/react";
import { useContext } from "react";
import { ClashContext, clashLabel } from "./clashes";
import { faintPath } from "./edgePath";
import { MessagesContext, rectOf } from "./MessageEdge";

export type ClashFlowEdge = Edge<{ count: number }, "clash">;

const STYLE = { stroke: "var(--danger)", strokeWidth: 2 };
/** Below the label of a message line between the same two. */
const LABEL_DOWN = 22;

/** The red line between two sessions whose work would conflict. */
export function ClashEdge({ source, target, data }: EdgeProps<ClashFlowEdge>) {
  const a = useInternalNode(source);
  const b = useInternalNode(target);
  const open = useContext(ClashContext);
  const names = useContext(MessagesContext);
  if (!a || !b || !data) return null;
  const { path, label } = faintPath(rectOf(a), rectOf(b));
  const name = (id: string) => names?.nameOf(id) ?? id;
  return (
    <>
      <BaseEdge path={path} style={STYLE} interactionWidth={16} />
      <EdgeLabelRenderer>
        <button
          type="button"
          className="edge-count clash nodrag nopan"
          style={{ transform: `translate(-50%, -50%) translate(${label.x}px, ${label.y + LABEL_DOWN}px)` }}
          title={`${name(source)} and ${name(target)} would conflict`}
          onClick={(e) => {
            e.stopPropagation();
            open(source, target);
          }}
        >
          {clashLabel(data.count)}
        </button>
      </EdgeLabelRenderer>
    </>
  );
}
