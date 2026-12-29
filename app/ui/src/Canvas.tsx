import {
  Background,
  BackgroundVariant,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type FinalConnectionState,
  type OnNodeDrag,
  type Viewport,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent, type Ref } from "react";
import { AlertDialog } from "./AlertDialog";
import { isCreateError, setDone, setParent, setPosition, setTidy } from "./bridge";
import { BriefPanel, BriefsContext } from "./BriefPanel";
import { briefView, type Briefs } from "./briefs";
import { CanvasCorner } from "./CanvasCorner";
import { routeWheel } from "./canvasWheel";
import { connectedPair, connection } from "./connect";
import { sessionAt, useConnectDrag } from "./ConnectDrag";
import { rectOf, toFlow, type FlowNode } from "./graph";
import type { AppAction } from "./keymap";
import { CARD, rootPosition, type Size } from "./layout";
import { NewSessionDialog } from "./NewSessionDialog";
import { MessageEdge, MessagesContext, NowContext, type Messages, type MessageFlowEdge } from "./MessageEdge";
import { ClashEdge, type ClashFlowEdge } from "./ClashEdge";
import { clashBetween, clashPairs, ClashContext } from "./clashes";
import { ClashPanel } from "./ClashPanel";
import { MessagePanel, PANEL_WIDTH } from "./MessagePanel";
import { disconnectHint } from "./orchestrator";
import { SessionsContext } from "./OrchestratorBadge";
import { edgeDecor, ghostPairs, historyOf, latestReport, messageCount, nameOf, nextExpiry, nextMidnight, pairKey, type HistoryTarget } from "./messages";
import type { MessageInfo, Pos, SessionInfo, WorkspaceInfo } from "./protocol";
import { DRAG_THRESHOLD, NodeActionsContext, SessionNode, type NodeActions, type SessionFlowNode } from "./SessionNode";
import type { Moves } from "./sessions";
import { Banished } from "./Banished";
import { SummonedContext, useSummon } from "./summon";
import { GlanceContext, glances, type Glances } from "./glance";
import { motionOn, useSlide } from "./useSlide";
import { FIT_OPTIONS, keepInPlace, MIN_ZOOM } from "./view";

/** A view to come back to from full-size, and the card shown full-size with its place on the canvas. */
export interface CanvasView {
  viewport: Viewport;
  /** How big an open terminal was. Missing if that doesn't matter. */
  liveSize?: Size;
  card: { id: string; at: Pos } | null;
}

export interface CanvasHandle {
  /** ⌘T: the new-session dialog for a root, at a free spot in the middle of the view. */
  newSession(): void;
  /** ⌘0: the whole tree in view. */
  fitView(): void;
  /** Its brief opens: card `id` is moved clear of the panel, unless a terminal is in use. */
  uncover(id: string): void;
  /** Card `id`, which may only be on its way, is moved into view. */
  show(id: string): void;
  /** Where the card of a session made at this point of the window goes; null in an arranged workspace, which places it itself. */
  dropPosition(at: Pos): Pos | null;
  /** Its terminal opens, or comes back into view, and takes the keyboard. */
  openTerminal(id: string): void;
  /** The view now, with card `id` in it (kept while that session is shown full-size). */
  view(id: string): CanvasView;
}

interface Props {
  ref?: Ref<CanvasHandle>;
  workspace: WorkspaceInfo;
  /** Every session; the canvas shows the workspace's. */
  sessions: SessionInfo[];
  /** Every message rlyehd knows of, oldest first. */
  messages: MessageInfo[];
  briefs: Briefs;
  /** The session whose brief is open. */
  briefFor: string | null;
  onBrief: (id: string | null) => void;
  live: ReadonlySet<string>;
  /** How many children stand side by side while the workspace is arranged. */
  perRow: number;
  /** How big an open terminal is on the canvas. */
  liveSize: Size;
  selected: string | null;
  /** The terminal engine, once loaded; live nodes show terminals only then. */
  term: NodeActions["term"];
  /** False while something outside the canvas (a dialog) has the keyboard. */
  active: boolean;
  /** The view to open at; without one, the tree is fitted into view. */
  back?: CanvasView;
  onSelect: (id: string | null) => void;
  onLive: (id: string, live: boolean) => void;
  /** Exactly these are live from now on. */
  onLiveAll: (ids: string[]) => void;
  /** Positions just sent to rlyehd, to show until it confirms them. */
  onMoved: (moves: Moves) => void;
  /** Those of them that could not be saved: rlyehd's own show again. */
  onMoveFailed: (failed: Moves) => void;
  /** The workspace's arranged state, to show before rlyehd's echo arrives. */
  onTidy: (tidy: boolean) => void;
  onCreated: (s: SessionInfo) => void;
  /** A session couldn't be started, and its dialog is hidden already. */
  onLateError: (name: string, why: string) => void;
  onOrchestrator: (s: SessionInfo) => void;
  onRestart: (s: SessionInfo) => void;
  /** Shows every terminal side by side instead. */
  onGrid: () => void;
  /** Goes to a session, in whichever workspace it is. */
  onGoTo: (id: string) => void;
  onAppAction: (a: AppAction) => void;
}

const nodeTypes = { session: SessionNode };
const edgeTypes = { message: MessageEdge, clash: ClashEdge };
/** Faint lines, and the line that is dragged out to a new session. A connector is drawn by MessageEdge. */
const EDGE_STYLE = { stroke: "#39ff9f", strokeOpacity: 0.5, strokeWidth: 1.5 };
/** How far from 1 the zoom may be for a terminal to take the pointer. */
const ZOOM_TOLERANCE = 0.01;
const NO_ATTRIBUTION = { hideAttribution: true };

type NewRequest = { parent: SessionInfo | null; position: Pos };

const round = (p: Pos): Pos => ({ x: Math.round(p.x), y: Math.round(p.y) });

/**
 * The viewport to open at, coming back from full-size: the session you were in
 * is where it was on screen, though others that ended or started meanwhile
 * may have moved its card. After you switched to another one, the old view.
 */
function returnTo({ viewport, card }: CanvasView, nodes: FlowNode[]): Viewport {
  const now = card && nodes.find((n) => n.id === card.id && n.data.selected);
  return now ? keepInPlace(viewport, card.at, now.position) : viewport;
}

/** One workspace's sessions as a tree of cards and live terminals. */
export function Canvas(props: Props) {
  const { briefs, sessions, briefFor, onBrief } = props;
  const cards = useMemo(
    () => ({ view: (id: string) => briefView(id, briefs, sessions), openId: briefFor, open: onBrief }),
    [briefs, sessions, briefFor, onBrief],
  );
  return (
    <ReactFlowProvider>
      <BriefsContext.Provider value={cards}>
        <SessionsContext.Provider value={sessions}>
          <Flow {...props} />
        </SessionsContext.Provider>
      </BriefsContext.Provider>
    </ReactFlowProvider>
  );
}

function Flow({ ref, workspace, sessions, messages, briefs, briefFor, onBrief, live, perRow, liveSize, selected, term, active, back, onSelect, onLive, onLiveAll, onMoved, onMoveFailed, onTidy, onCreated, onLateError, onOrchestrator, onRestart, onGrid, onGoTo, onAppAction }: Props) {
  const rf = useReactFlow<SessionFlowNode>();
  const wrapRef = useRef<HTMLDivElement>(null);
  const flow = useMemo(() => toFlow(sessions, workspace, live, selected, perRow, liveSize), [sessions, workspace, live, selected, perRow, liveSize]);
  const flowRef = useRef(flow);
  flowRef.current = flow;
  const [viewport] = useState(() => back && returnTo(back, flow.nodes));
  const [request, setRequest] = useState<NewRequest | null>(null);
  /** A connection rlyehd refused to make or to end, and why. */
  const [refused, setRefused] = useState<{ what: string; why: string } | null>(null);
  const activeId = active && !request && !refused && selected && live.has(selected) ? selected : null;
  const [history, setHistory] = useState<HistoryTarget | null>(null);
  /** The two sessions whose conflict is shown. */
  const [clash, setClash] = useState<{ a: string; b: string } | null>(null);
  const briefed = flow.nodes.find((n) => n.id === briefFor)?.data.session;
  // One panel at a time: a brief opened here or from the sidebar closes the messages.
  useEffect(() => {
    if (briefFor === null) return;
    setHistory(null);
    setClash(null);
  }, [briefFor]);
  const { nodes, onNodesChange, aimAt, dropped, fit, viewport: viewportNow } = useSlide(
    rf,
    flow.nodes,
    workspace.tidy,
    activeId !== null,
    briefed || history || clash ? PANEL_WIDTH : 0,
  );
  // The window was resized, maybe while a session was full-size: the terminal in use stays in view.
  const [ready, setReady] = useState(false);
  const sized = useRef(back?.liveSize ?? liveSize);
  const inUse = selected && live.has(selected) ? selected : null;
  useLayoutEffect(() => {
    // Before that, React Flow doesn't know the size of the canvas.
    if (!ready || sized.current === liveSize) return;
    sized.current = liveSize;
    if (inUse) aimAt({ show: inUse });
  }, [ready, liveSize, inUse, aimAt]);
  const { summoned, banished } = useSummon(flow, nodes);
  const uncover = useCallback((id: string) => aimAt({ uncover: id }), [aimAt]);
  const openHistory = useCallback(
    (t: HistoryTarget) => {
      onBrief(null);
      setClash(null);
      setHistory(t);
      if (t.kind === "node") uncover(t.id);
    },
    [onBrief, uncover],
  );
  const openClash = useCallback(
    (a: string, b: string) => {
      onBrief(null);
      setHistory(null);
      setClash({ a, b });
    },
    [onBrief],
  );
  // Pulses and faint lines end by themselves: `now` moves on at each expiry.
  const [now, setNow] = useState(() => Date.now());
  // The clock is set when the messages change and at each expiry, never from
  // an effect that depends on it.
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const arm = () => {
      const t = Date.now();
      setNow(t);
      // Also at local midnight, when a time label turns into a date.
      const expiry = nextExpiry(messages, t);
      const end = messages.length === 0 ? expiry : Math.min(expiry ?? Infinity, nextMidnight(t));
      if (end !== null) timer = setTimeout(arm, Math.max(0, end - t));
    };
    arm();
    return () => clearTimeout(timer);
  }, [messages]);
  // Kept while no direction changes: a new one redraws every eye.
  const lookKey = JSON.stringify(motionOn() ? glances(messages, flow.nodes, now) : {});
  const looks = useMemo<Glances>(() => JSON.parse(lookKey), [lookKey]);
  const edges = useMemo<(MessageFlowEdge | ClashFlowEdge)[]>(() => {
    const tree = flow.edges.map(({ id, source, target, rail, root, state }) => ({
      id,
      source,
      target,
      type: "message" as const,
      data: { a: source, b: target, ghost: false, rail, root, state, ...edgeDecor(messages, source, target, now) },
    }));
    const ghosts = ghostPairs(
      messages,
      new Set(flow.nodes.map((n) => n.id)),
      new Set(flow.edges.map((e) => pairKey(e.source, e.target))),
      now,
    ).map(({ a, b }) => ({
      id: `ghost:${pairKey(a, b)}`,
      source: a,
      target: b,
      type: "message" as const,
      style: EDGE_STYLE,
      data: { a, b, ghost: true, rail: null, root: 0, state: "unknown" as const, ...edgeDecor(messages, a, b, now) },
    }));
    const clashes = clashPairs(flow.nodes.map((n) => n.data.session)).map(({ a, b, count }) => ({
      id: `clash:${pairKey(a, b)}`,
      source: a,
      target: b,
      type: "clash" as const,
      data: { count },
    }));
    return [...tree, ...ghosts, ...clashes];
  }, [flow, messages, now]);
  // The live sessions' names, for a session no message names yet. Keyed on
  // the ids and names only: a state change must not re-render every card.
  const namesKey = sessions.map((s) => `${s.id}\n${s.name}`).join("\n");
  const liveName = useMemo(() => {
    const names = new Map(sessions.map((s) => [s.id, s.name]));
    return (id: string) => names.get(id);
  }, [namesKey]);
  const msgs = useMemo<Messages>(
    () => ({
      open: openHistory,
      reportOf: (id) => latestReport(messages, id),
      countOf: (id) => messageCount(messages, id),
      nameOf: (id) => nameOf(messages, id, liveName),
    }),
    [messages, liveName, openHistory],
  );

  /** Saves positions, rounded, and shows them at once. Resolves to those that could not be saved, for `onMoveFailed`. */
  const move = useCallback(
    async (moves: Iterable<readonly [string, Pos]>): Promise<Moves> => {
      const m = new Map<string, Pos>();
      for (const [id, p] of moves) m.set(id, round(p));
      const failed = new Map<string, Pos>();
      if (m.size === 0) return failed;
      const saves = [...m].map(([id, p]) =>
        setPosition(id, p.x, p.y).catch((e) => {
          console.warn("cthux: set_position:", e);
          failed.set(id, p);
        }),
      );
      onMoved(m);
      await Promise.all(saves);
      return failed;
    },
    [onMoved],
  );

  /** Sends the arranged state; if rlyehd doesn't take it, shows the old one again. */
  const saveTidy = useCallback(
    (tidy: boolean) =>
      setTidy(workspace.id, tidy).catch((e) => {
        console.warn("cthux: set_tidy:", e);
        onTidy(!tidy);
      }),
    [workspace.id, onTidy],
  );

  // The positions being saved by a drag that ended the arranged state.
  // Arrange clears it: the flag is then to stay set.
  const leaving = useRef<Map<string, Pos> | null>(null);

  const arrange = useCallback(() => {
    if (workspace.tidy) return fit();
    leaving.current = null;
    aimAt({ all: true });
    onTidy(true);
    void saveTidy(true);
  }, [workspace.tidy, fit, aimAt, onTidy, saveTidy]);

  /**
   * A drag ends the arranged state: every card keeps the place it has on
   * screen, the dropped ones their drop points. The flag is cleared only
   * once all of them are saved, so a crash in between leaves an arranged
   * workspace, never a scrambled one.
   */
  const leaveTidy = useCallback(
    async (dragged: SessionFlowNode[]) => {
      const places = new Map(flowRef.current.nodes.map((n) => [n.id, n.position]));
      for (const n of dragged) places.set(n.id, n.position);
      leaving.current = places;
      const saving = move(places);
      onTidy(false);
      const failed = await saving;
      // Together with the flag below: in a free workspace, a card left
      // without a position would be given (and save) a first place.
      onMoveFailed(failed);
      if (leaving.current !== places) return;
      leaving.current = null;
      // A session that ended meanwhile has no position to save, and no card.
      const unsaved = flowRef.current.nodes.some((n) => failed.has(n.id));
      if (unsaved) onTidy(true); // as rlyehd still has it
      else await saveTidy(false);
    },
    [move, onMoveFailed, onTidy, saveTidy],
  );

  // In a free workspace, a session without a saved position (made outside
  // the canvas, or before it) keeps the home it is first given.
  const placed = useRef(new Set<string>());
  useEffect(() => {
    if (workspace.tidy) return;
    const unplaced = flow.nodes.filter((n) => !n.data.session.position && !placed.current.has(n.id));
    for (const n of unplaced) placed.current.add(n.id);
    void move(unplaced.map((n) => [n.id, n.data.home] as const)).then(onMoveFailed);
  }, [flow, workspace.tidy, move, onMoveFailed]);

  // Where the dragged cards were shown when the drag began. A drop is a move
  // against that, not against the home: a card making room is shown elsewhere.
  const dragFrom = useRef(new Map<string, Pos>());
  const onNodeDragStart = useCallback<OnNodeDrag<SessionFlowNode>>((_e, _node, dragged) => {
    dragFrom.current = new Map(dragged.map((n) => [n.id, round(n.position)]));
  }, []);

  /** Where a card is dropped becomes its home; in an arranged workspace, that ends the arranged state. */
  const onNodeDragStop = useCallback<OnNodeDrag<SessionFlowNode>>(
    (_e, _node, dragged) => {
      dropped();
      if (workspace.tidy) {
        // On screen, as React Flow counts the threshold a drag starts at.
        const zoom = rf.getZoom();
        const moved = dragged.some((n) => {
          const was = dragFrom.current.get(n.id);
          return !was || Math.hypot(n.position.x - was.x, n.position.y - was.y) * zoom > DRAG_THRESHOLD;
        });
        // Else dragged back: a click after all, so the card returns to its place.
        if (moved) void leaveTidy(dragged);
        return;
      }
      const movedOnes = dragged.filter((n) => {
        const was = dragFrom.current.get(n.id);
        const now = round(n.position);
        return !was || was.x !== now.x || was.y !== now.y;
      });
      void move(movedOnes.map((n) => [n.id, n.position] as const)).then(onMoveFailed);
    },
    [workspace.tidy, rf, dropped, move, onMoveFailed, leaveTidy],
  );

  const [focusRequest, setFocusRequest] = useState(0);
  /** Opens a terminal, or brings an open one back into view; either way it takes the keyboard. */
  const openTerminal = useCallback(
    (id: string) => {
      const node = flowRef.current.nodes.find((n) => n.id === id);
      if (!node) return;
      // Where the reflow puts it, and at 1:1 so its text is crisp.
      aimAt({ centre: id });
      if (!node.data.live) onLive(id, true);
      onSelect(id);
      // Already selected, it may have lost the focus to the panel's text.
      setFocusRequest((n) => n + 1);
    },
    [aimAt, onLive, onSelect],
  );

  const toggleLive = useCallback(
    (id: string) => {
      if (flowRef.current.nodes.find((n) => n.id === id)?.data.live) onLive(id, false);
      else openTerminal(id);
    },
    [onLive, openTerminal],
  );

  const anyOpen = flow.nodes.some((n) => n.data.live);
  const toggleAll = useCallback(() => {
    aimAt({ all: true });
    if (anyOpen) return onLiveAll([]);
    // A selected session's terminal would take the keyboard.
    onSelect(null);
    onLiveAll(flowRef.current.nodes.map((n) => n.id));
  }, [anyOpen, aimAt, onLiveAll, onSelect]);

  // A terminal maps the pointer to cells as if unscaled: off 1:1 it would
  // select (or click) at the wrong cells, so a press zooms to 1:1 first.
  const zoomForPress = useCallback(
    (id: string) => {
      if (Math.abs(rf.getZoom() - 1) <= ZOOM_TOLERANCE) return false;
      aimAt({ centre: id });
      return true;
    },
    [rf, aimAt],
  );

  const toggleDone = useCallback((s: SessionInfo) => {
    setDone(s.id, !s.done).catch((e) => console.warn("cthux: set_done:", e));
  }, []);

  const openDialog = useCallback((parent: SessionInfo | null, position: Pos) => setRequest((r) => r ?? { parent, position }), []);

  /** The place of a card with its middle at a point of the window. */
  const centredOn = useCallback(
    (at: Pos): Pos => {
      const p = rf.screenToFlowPosition(at);
      return { x: p.x - CARD.w / 2, y: p.y - CARD.h / 2 };
    },
    [rf],
  );

  useImperativeHandle(
    ref,
    () => ({
      newSession() {
        const r = wrapRef.current?.getBoundingClientRect();
        if (!r) return;
        const centre = rf.screenToFlowPosition({ x: r.left + r.width / 2, y: r.top + r.height / 2 });
        // Clear of the homes too: a card pushed aside comes back to its home.
        const taken = flowRef.current.nodes.flatMap((n) => [rectOf(n), { id: n.id, ...n.data.home, ...CARD }]);
        openDialog(null, rootPosition(centre, taken));
      },
      fitView: fit,
      uncover,
      show: (id) => aimAt({ show: id }),
      dropPosition: (at) => (workspace.tidy ? null : centredOn(at)),
      openTerminal,
      view(id) {
        // The card's place in the layout, not in mid-slide: the viewport is the slide's end, too.
        const node = flowRef.current.nodes.find((n) => n.id === id);
        return { viewport: viewportNow(), liveSize, card: node ? { id, at: node.position } : null };
      },
    }),
    [rf, openDialog, fit, uncover, aimAt, workspace.tidy, centredOn, openTerminal, viewportNow, liveSize],
  );

  /** Puts a session below `parent`, or below nobody. */
  const connect = useCallback(
    (child: SessionInfo, parent: SessionInfo | null) =>
      setParent(child.id, parent?.id ?? null).then(
        // An arranged workspace moves it.
        () => parent && workspace.tidy && aimAt({ show: child.id }),
        (e) =>
          setRefused({
            what: parent ? `Can't connect ${child.name} to ${parent.name}` : `Can't disconnect ${child.name}`,
            why: isCreateError(e) ? e.message : String(e),
          }),
      ),
    [workspace.tidy, aimAt],
  );

  const { start: startConnect, end: endConnect, label: connectLabel } = useConnectDrag(sessions);
  // A connection dropped on a card or a terminal makes that session a child,
  // one dropped on the empty canvas a new one there. What counts is the
  // element under the pointer: React Flow's `toNode` is set whenever a
  // handle is within its connection radius, even over empty canvas.
  const onConnectEnd = useCallback(
    (event: MouseEvent | TouchEvent, state: FinalConnectionState) => {
      endConnect();
      const target = event.target;
      const [from, to] = [state.fromNode?.id, sessionAt(target)];
      if (from !== undefined && to !== null) {
        const [parent, child] = [from, to].map((id) => sessions.find((s) => s.id === id));
        if (parent && child && connection(sessions, from, to)?.ok) void connect(child, parent);
        return;
      }
      if (!(target instanceof Element) || target.closest(".react-flow__node") || !target.closest(".react-flow__pane")) return;
      const parent = flowRef.current.nodes.find((n) => n.id === state.fromNode?.id)?.data.session;
      if (!parent) return;
      const pt = "changedTouches" in event ? event.changedTouches[0] : event;
      const p = rf.screenToFlowPosition({ x: pt.clientX, y: pt.clientY });
      // The child's top centre, where its edge ends, lands on the drop point.
      openDialog(parent, { x: p.x - CARD.w / 2, y: p.y });
    },
    [rf, openDialog, endConnect, sessions, connect],
  );

  const connected = history?.kind === "pair" ? connectedPair(sessions, history.a, history.b) : null;

  const onDoubleClick = useCallback(
    (e: ReactMouseEvent) => {
      if (!(e.target instanceof Element) || !e.target.classList.contains("react-flow__pane")) return;
      openDialog(null, centredOn({ x: e.clientX, y: e.clientY }));
    },
    [centredOn, openDialog],
  );

  const actions = useMemo<NodeActions>(
    () => ({ term, activeId, focusRequest, select: onSelect, uncover, toggleLive, toggleDone, onOrchestrator, onRestart, zoomForPress, goTo: onGoTo, onAppAction }),
    [term, activeId, focusRequest, onSelect, uncover, toggleLive, toggleDone, onOrchestrator, onRestart, zoomForPress, onGoTo, onAppAction],
  );

  useEffect(() => routeWheel(wrapRef.current!), []);

  // Only the active terminal may keep the keyboard. It may have to wait for
  // its turn to open; until then, what you type goes to no other session.
  useEffect(() => {
    const a = document.activeElement;
    if (!(a instanceof HTMLElement) || !a.closest(".term-host")) return;
    if (a.closest(".react-flow__node")?.getAttribute("data-id") !== activeId) a.blur();
  }, [activeId]);

  return (
    <NodeActionsContext.Provider value={actions}>
      <MessagesContext.Provider value={msgs}>
        <ClashContext value={openClash}>
        <SummonedContext value={summoned}>
        <GlanceContext value={looks}>
        <NowContext.Provider value={now}>
          <div className="canvas" ref={wrapRef}>
            <ReactFlow<SessionFlowNode, MessageFlowEdge | ClashFlowEdge>
              nodes={nodes}
              edges={edges}
              nodeTypes={nodeTypes}
              edgeTypes={edgeTypes}
              onEdgeClick={(_e, edge) => {
                if (edge.type === "clash") openClash(edge.source, edge.target);
                else if (edge.data && "a" in edge.data) openHistory({ kind: "pair", a: edge.data.a, b: edge.data.b });
              }}
              onNodesChange={onNodesChange}
              nodeDragThreshold={DRAG_THRESHOLD}
              onNodeDragStart={onNodeDragStart}
              onNodeDragStop={onNodeDragStop}
              onConnectStart={(_e, { nodeId }) => nodeId !== null && startConnect(nodeId)}
              onConnectEnd={onConnectEnd}
              onPaneClick={() => onSelect(null)}
              onDoubleClick={onDoubleClick}
              onInit={() => setReady(true)}
              fitView={!viewport}
              fitViewOptions={FIT_OPTIONS}
              defaultViewport={viewport}
              minZoom={MIN_ZOOM}
              maxZoom={2}
              panOnScroll
              zoomOnPinch
              zoomOnDoubleClick={false}
              elementsSelectable={false}
              // Nothing on the canvas takes the keyboard or a click-to-connect:
              // Tab never walks through the nodes, edges are made by dragging.
              nodesFocusable={false}
              edgesFocusable={false}
              connectOnClick={false}
              deleteKeyCode={null}
              selectionKeyCode={null}
              multiSelectionKeyCode={null}
              panActivationKeyCode={null}
              connectionLineStyle={EDGE_STYLE}
              proOptions={NO_ATTRIBUTION}
            >
              <Background variant={BackgroundVariant.Dots} gap={24} size={1} color="rgba(236, 230, 214, 0.14)" />
              <Banished gone={banished} shown={nodes} />
            </ReactFlow>
            {flow.nodes.length > 0 && <CanvasCorner tidy={workspace.tidy} anyOpen={anyOpen} onArrange={arrange} onToggleAll={toggleAll} onFit={fit} onGrid={onGrid} />}
            {briefed ? (
              <BriefPanel
                session={briefed}
                view={briefView(briefed.id, briefs, sessions)}
                onClose={() => onBrief(null)}
                onShow={(id) => {
                  onBrief(id);
                  uncover(id);
                }}
                onOpenTerminal={openTerminal}
              />
            ) : clash ? (
              <ClashPanel a={msgs.nameOf(clash.a)} b={msgs.nameOf(clash.b)} clash={clashBetween(sessions, clash.a, clash.b)} onClose={() => setClash(null)} />
            ) : (
              history && (
                <MessagePanel
                  target={history}
                  items={historyOf(messages, history)}
                  names={msgs.nameOf}
                  disconnect={connected && { hint: disconnectHint(sessions, connected.child), run: () => void connect(connected.child, null) }}
                  onClose={() => setHistory(null)}
                />
              )
            )}
            {flow.nodes.length === 0 && (
              <p className="canvas-empty">
                Press <kbd>⌘T</kbd> or double-click to start a session.
              </p>
            )}
            {connectLabel}
          </div>
        </NowContext.Provider>
        </GlanceContext>
        </SummonedContext>
        </ClashContext>
      </MessagesContext.Provider>
      {refused && (
        <AlertDialog title={refused.what} close="Close" onClose={() => setRefused(null)}>
          <p className="error">{refused.why}</p>
        </AlertDialog>
      )}
      {request && (
        <NewSessionDialog
          parent={request.parent}
          sessions={sessions}
          workspace={workspace.id}
          // The arranged tree has its own place for it.
          position={workspace.tidy ? null : request.position}
          folder={request.parent ? (request.parent.agent_cwd ?? request.parent.cwd) : workspace.folder}
          onClose={() => setRequest(null)}
          onCreated={(s) => {
            setRequest(null);
            aimAt({ show: s.id });
            onCreated(s);
          }}
          onLateError={onLateError}
        />
      )}
    </NodeActionsContext.Provider>
  );
}
