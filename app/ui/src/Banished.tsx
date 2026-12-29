import { ViewportPortal } from "@xyflow/react";
import type { FlowNode } from "./graph";
import type { Pos } from "./protocol";
import { StatusEye } from "./StatusEye";
import type { Gone } from "./summon";
import { tendril } from "./tendril";
import { TendrilShape } from "./TendrilShape";

/** How far a card's ports stick out of it: a line runs between them. */
const PORT = 4;

type Shown = { id: string; position: Pos }[];

/** Where it is by now: a tree that moves as a whole takes it along with its parent, which may have left as well. */
function placed({ node, line }: Gone, shown: Shown): { at: Pos; parent: Pos | null } {
  if (!line) return { at: node.position, parent: null };
  const was = line.parent.position;
  const parent = shown.find((n) => n.id === line.parent.id)?.position ?? was;
  return { at: { x: node.position.x + parent.x - was.x, y: node.position.y + parent.y - was.y }, parent };
}

/** The cards that have just left the canvas, fading behind the others: a picture only. */
export function Banished({ gone, shown }: { gone: Gone[]; shown: Shown }) {
  if (gone.length === 0) return null;
  const all = gone.map((g) => ({ ...g, ...placed(g, shown) }));
  return (
    <ViewportPortal>
      <div className="banished" aria-hidden>
        <svg>{all.map(({ node, line, at, parent }) => line && parent && <Line key={node.id} node={node} at={at} line={line} parent={parent} />)}</svg>
        {all.map(({ node: { id, width, height, data }, at }) => (
          <div key={id} className="session-node session-card" style={{ width, height, transform: `translate(${at.x}px, ${at.y}px)` }}>
            <div className="node-title">
              <StatusEye state="idle" />
              <span className="node-name">{data.session.name}</span>
            </div>
          </div>
        ))}
      </div>
    </ViewportPortal>
  );
}

function Line({ node, at, line, parent }: { node: FlowNode; at: Pos; line: NonNullable<Gone["line"]>; parent: Pos }) {
  const { rail, root } = line.edge;
  const from = { x: parent.x + line.parent.width / 2, y: parent.y + line.parent.height + PORT };
  const to = { x: at.x + node.width / 2, y: at.y - PORT };
  return <TendrilShape id={`banished-${node.id}`} shape={tendril(from, to, rail, root)} from={{ x: from.x + root, y: from.y }} to={to} state="idle" grow="back" />;
}
