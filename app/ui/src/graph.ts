import { CARD, LIVE, childPosition, roomFor, rootPosition, type Rect, type Size } from "./layout";
import { DEFAULT_WORKSPACE_ID, type Pos, type SessionInfo, type SessionState, type WorkspaceInfo } from "./protocol";
import { shownState } from "./sessions";
import { rootOffset } from "./tendril";
import { tidyLayout } from "./tidy";

export type FlowNode = {
  id: string;
  type: "session";
  /** Where it is shown: in the tidy tree, or in a free workspace at home, or beside it where an open terminal needs the room. */
  position: Pos;
  /** `home`: the saved (or first) position, before room is made. In a tidy workspace, where it is shown. */
  data: { session: SessionInfo; live: boolean; selected: boolean; home: Pos };
  width: number;
  height: number;
};
/** `rail`: for a child in a further line of a tidy workspace, where its line runs down, from the source's centre; else null. `root`: how far beside the source's port it starts. `state`: what the target's eye shows. */
export type FlowEdge = { id: string; source: string; target: string; rail: number | null; root: number; state: SessionState };

export const rectOf = (n: FlowNode): Rect => ({ id: n.id, x: n.position.x, y: n.position.y, w: n.width, h: n.height });

/**
 * Where the cards of a free workspace belong. Sessions without a saved
 * position are placed here, among the other homes, whatever is open.
 */
function homesOf(inWs: SessionInfo[]): Map<string, Pos> {
  const rects = new Map<string, Rect>();
  for (const s of inWs) if (s.position) rects.set(s.id, { id: s.id, ...s.position, ...CARD });

  const homes = new Map<string, Pos>();
  for (const s of inWs) {
    if (s.position) {
      homes.set(s.id, s.position);
      continue;
    }
    const parent = s.parent ? rects.get(s.parent) : undefined;
    const p = parent
      ? childPosition(parent, [...rects.values()].filter((r) => inWs.find((x) => x.id === r.id)?.parent === s.parent))
      : rootPosition({ x: 0, y: 0 }, [...rects.values()]);
    homes.set(s.id, p);
    rects.set(s.id, { id: s.id, ...p, ...CARD });
  }
  return homes;
}

const sessionsOf = (sessions: SessionInfo[], workspace: WorkspaceInfo) => sessions.filter((s) => (s.workspace ?? DEFAULT_WORKSPACE_ID) === workspace.id);

/** Where a new child of session `parentId` goes in a free workspace: among the homes, whatever is open. Null in an arranged one, which places it itself, or without that parent. */
export function newChildPosition(sessions: SessionInfo[], workspace: WorkspaceInfo, parentId: string): Pos | null {
  if (workspace.tidy) return null;
  const inWs = sessionsOf(sessions, workspace);
  const homes = homesOf(inWs);
  const home = (s: SessionInfo): Rect => ({ id: s.id, ...homes.get(s.id)!, ...CARD });
  const parent = inWs.find((s) => s.id === parentId);
  return parent ? childPosition(home(parent), inWs.filter((s) => s.parent === parentId).map(home)) : null;
}

/** Where each child's line starts beside its parent's port: in the order the children stand on screen, so the lines don't cross there. Those of further lines leave to the left, the lowest outermost. */
function rootsOf(nodes: FlowNode[], parentHere: (s: SessionInfo) => string | null, rail: ReadonlyMap<string, number> | undefined): Map<string, number> {
  const kids = new Map<string, FlowNode[]>();
  for (const n of nodes) {
    const p = parentHere(n.data.session);
    if (p) kids.set(p, [...(kids.get(p) ?? []), n]);
  }
  const centre = (n: FlowNode) => n.position.x + n.width / 2;
  const roots = new Map<string, number>();
  for (const row of kids.values()) {
    const further = (n: FlowNode) => (rail?.has(n.id) ? n.position.y : -Infinity);
    row.sort((a, b) => (further(a) === further(b) ? 0 : further(b) - further(a)) || centre(a) - centre(b) || (a.id < b.id ? -1 : 1));
    row.forEach((n, i) => roots.set(n.id, rootOffset(i, row.length)));
  }
  return roots;
}

/**
 * The nodes and edges of one workspace's canvas. What is open (`live`, in
 * the order opened) decides only where cards are shown: in a tidy workspace
 * the tree reflows around it, in a free one the other cards make room.
 * `perRow`: how many children stand side by side in a tidy workspace.
 * `liveSize`: how big an open terminal is.
 */
export function toFlow(
  sessions: SessionInfo[],
  workspace: WorkspaceInfo,
  live: ReadonlySet<string>,
  selected: string | null,
  perRow = Infinity,
  liveSize: Size = LIVE,
): { nodes: FlowNode[]; edges: FlowEdge[] } {
  const inWs = sessionsOf(sessions, workspace);
  const ids = new Set(inWs.map((s) => s.id));
  const size = (s: SessionInfo) => (live.has(s.id) ? liveSize : CARD);
  const parentHere = (s: SessionInfo) => (s.parent && ids.has(s.parent) ? s.parent : null);
  const tidy = workspace.tidy
    ? tidyLayout(inWs.map((s) => ({ id: s.id, parent: parentHere(s), ...size(s), position: s.position, createdAt: s.created_at })), perRow)
    : null;
  const homes = tidy ? tidy.at : homesOf(inWs);
  const shown = tidy ? tidy.at : roomFor(homes, live, liveSize);

  const nodes: FlowNode[] = inWs.map((s) => ({
    id: s.id,
    type: "session",
    position: shown.get(s.id)!,
    data: { session: s, live: live.has(s.id), selected: s.id === selected, home: homes.get(s.id)! },
    ...{ width: size(s).w, height: size(s).h },
  }));
  const roots = rootsOf(nodes, parentHere, tidy?.rail);
  const edges: FlowEdge[] = inWs.flatMap((s) => {
    const source = parentHere(s);
    return source ? [{ id: `${source}->${s.id}`, source, target: s.id, rail: tidy?.rail.get(s.id) ?? null, root: roots.get(s.id)!, state: shownState(s) }] : [];
  });
  return { nodes, edges };
}
