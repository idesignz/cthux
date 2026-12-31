import { Handle, Position, type Node, type NodeProps } from "@xyflow/react";
import { createContext, memo, useContext, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { AskedBar } from "./AskedBar";
import { NeedsYouMark } from "./NeedsYouMark";
import { BriefsContext } from "./BriefPanel";
import { activityOf, issueParts } from "./briefs";
import { clashLabel, clashesElsewhere } from "./clashes";
import type { Engine, TermOptions } from "./engine";
import type { FlowNode } from "./graph";
import type { AppAction } from "./keymap";
import type { Brief, SessionInfo } from "./protocol";
import { MessagesContext } from "./MessageEdge";
import { ledBy, restartLine, untilRestart } from "./orchestrator";
import { LedBy, NodeBadge, OrchestratorSwitch, RestartLine, SessionsContext } from "./OrchestratorBadge";
import { PullButton } from "./PullButton";
import { sessionLabels, shownState } from "./sessions";
import { CanvasEye } from "./StatusEye";
import { SummonedContext } from "./summon";
import { TerminalView } from "./TerminalView";
import { EditableName, keepForMenu, RenameContext, TitleField, TitlesContext } from "./titles";
import { InTurn } from "./turns";

export type SessionFlowNode = Node<FlowNode["data"], "session">;

/** What a node needs from the canvas; one value for all nodes. */
export interface NodeActions {
  /** The terminal engine, once loaded; live nodes show terminals only then. */
  term: { engine: Engine; options: TermOptions } | null;
  /** The live node that takes the keyboard, if any. */
  activeId: string | null;
  /** Counts the times the live node that has the keyboard should take the focus again. */
  focusRequest: number;
  select: (id: string) => void;
  /** Its panel opens: the card is moved clear of it, unless a terminal is in use. */
  uncover: (id: string) => void;
  /** ⌘-click: card ⇄ live terminal. */
  toggleLive: (id: string) => void;
  toggleDone: (s: SessionInfo) => void;
  /** Its ◆ was pressed: asks what to change. */
  onOrchestrator: (s: SessionInfo) => void;
  /** Asks whether to restart it. */
  onRestart: (s: SessionInfo) => void;
  /**
   * A press in live terminal `id`: off 1:1 the view centres it at 1:1 and
   * this returns true (the press is not the terminal's); at 1:1, false.
   */
  zoomForPress: (id: string) => boolean;
  /** To a session's terminal, in whichever workspace it is. */
  goTo: (id: string) => void;
  onAppAction: (a: AppAction) => void;
}

export const NodeActionsContext = createContext<NodeActions | null>(null);

/** A press that moves further than this (screen pixels) is a drag, not a click. */
export const DRAG_THRESHOLD = 4;

/**
 * A session on the canvas. It renders only for what it shows, not for where
 * it is: a terminal can slide. Every brief's news passes through here, but
 * only the card it is about gets new props (the others' briefs stay the same
 * objects), and its parent's card if its ⓘ comes or goes. News of a session
 * passes too, and reaches the cards it leads.
 */
export const SessionNode = memo(
  function SessionNode({ data: { session, live, selected } }: NodeProps<SessionFlowNode>) {
    const briefs = useContext(BriefsContext);
    const sessions = useContext(SessionsContext);
    const view = briefs.view(session.id);
    const lead = ledBy(sessions, session);
    const elsewhere = clashesElsewhere(sessions, session);
    return (
      <NodeView
        session={session}
        live={live}
        selected={selected}
        info={view !== null}
        brief={live ? null : (view?.brief ?? null)}
        briefOpen={briefs.openId === session.id}
        onBrief={briefs.open}
        lead={lead?.name ?? null}
        decides={lead?.decides ?? false}
        restart={restartLine(sessions, session)}
        until={untilRestart(sessions, session)}
        elsewhere={elsewhere[0]?.id ?? null}
        elsewhereName={elsewhere[0]?.name ?? null}
        elsewhereAll={elsewhere.map((c) => `${c.name}: ${clashLabel(c.count)}`).join("\n")}
      />
    );
  },
  ({ data: a }, { data: b }) => a.session === b.session && a.live === b.live && a.selected === b.selected,
);

interface ViewProps {
  session: SessionInfo;
  live: boolean;
  selected: boolean;
  /** There is a brief to open: its own, or its children's. */
  info: boolean;
  /** Its own, on a card; null on a live node, which shows only the ⓘ. */
  brief: Brief | null;
  briefOpen: boolean;
  onBrief: (id: string | null) => void;
  /** The name of the orchestrator that leads it, and whether that one decides for it. */
  lead: string | null;
  decides: boolean;
  /** The line that asks for a restart. */
  restart: string | null;
  /** Who decides until then. */
  until: string | null;
  /** A session in another workspace whose work conflicts with this one's: its id and name, and all such with their files. */
  elsewhere: string | null;
  elsewhereName: string | null;
  elsewhereAll: string;
}

/**
 * A card, or (⌘-click) a live terminal whose header is the drag handle.
 * Only live nodes mount a terminal.
 */
const NodeView = memo(function NodeView({ session: s, live, selected, info, brief, briefOpen, onBrief, lead, decides, restart, until, elsewhere, elsewhereName, elsewhereAll }: ViewProps) {
  const ctx = useContext(NodeActionsContext)!;
  const msgs = useContext(MessagesContext);
  const { menu } = useContext(RenameContext);
  const l = sessionLabels(s);
  const summoned = useContext(SummonedContext).has(s.id);
  const cls = ["session-node", live ? "session-live" : "session-card", shownState(s), s.orchestrator && "orchestrator", selected && "selected", s.done && "done", summoned && "summoned"]
    .filter(Boolean)
    .join(" ");
  // Seen in the capture phase: React Flow's drag handler stops the press's
  // propagation on draggable parts (a card, a live header).
  const pressedAt = useRef<{ x: number; y: number } | null>(null);
  const onPress = (e: MouseEvent) => {
    pressedAt.current = { x: e.clientX, y: e.clientY };
    // ⓘ's click decides: with a terminal in use it selects nothing, and an
    // open brief that followed this press would then be closed by the click.
    if (!(e.target instanceof Element && e.target.closest(".done-toggle, .msgs-toggle, .clash, .info-toggle, .pull, .orchestrator-toggle, button.restart-line, .asked-bar, .title-edit, .title-field"))) ctx.select(s.id);
  };
  // ⌘-click toggles; the release that ends a ⌘-drag does not.
  const onMetaClick = (e: MouseEvent) => {
    const p = pressedAt.current;
    pressedAt.current = null;
    if (!e.metaKey) return;
    e.stopPropagation();
    if (p && Math.hypot(e.clientX - p.x, e.clientY - p.y) > DRAG_THRESHOLD) return;
    ctx.toggleLive(s.id);
  };
  // Before the terminal sees it (it listens below): a press off 1:1 would
  // start a selection at the wrong cells. The whole gesture is swallowed:
  // its release, click, double-click (ghostty-web copies the word under it)
  // and context menu (xterm selects there), up to the next single press.
  // The terminal still takes the keyboard, as if it had seen the press.
  const swallowing = useRef(false);
  const [focusRequest, setFocusRequest] = useState(0);
  const swallow = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };
  const onBodyPress = (e: MouseEvent) => {
    if (ctx.zoomForPress(s.id)) {
      swallowing.current = true;
      setFocusRequest((n) => n + 1);
      return swallow(e);
    }
    if (swallowing.current && e.detail > 1) return swallow(e);
    swallowing.current = false;
  };
  const onBodyRest = (e: MouseEvent) => {
    if (swallowing.current) swallow(e);
  };

  const eye = <CanvasEye id={s.id} state={shownState(s)} />;
  const done = (
    <button
      type="button"
      className={`done-toggle nodrag ${s.done ? "on" : ""}`}
      aria-pressed={s.done}
      title={s.done ? "Done (click to unmark)" : "Mark as done"}
      onClick={(e) => {
        e.stopPropagation();
        ctx.toggleDone(s);
      }}
    >
      ✓
    </button>
  );
  const count = msgs?.countOf(s.id) ?? 0;
  const report = msgs?.reportOf(s.id);
  const history = count > 0 && (
    <button
      type="button"
      className="msgs-toggle nodrag"
      title="Show messages"
      onClick={(e) => {
        e.stopPropagation();
        msgs!.open({ kind: "node", id: s.id });
      }}
    >
      ✉ {count}
    </button>
  );
  const clash = elsewhere !== null && (
    <button
      type="button"
      className="msgs-toggle clash nodrag"
      title={`Would conflict, in another workspace:\n${elsewhereAll}`}
      onClick={(e) => {
        e.stopPropagation();
        ctx.goTo(elsewhere);
      }}
    >
      ⚡ {elsewhereName}
    </button>
  );
  const pull = <PullButton pulls={s.pulls} className="nodrag" />;
  const infoButton = info && (
    <InfoButton
      className="nodrag"
      open={briefOpen}
      onClick={() => {
        // Looking at a brief never takes the keyboard from the terminal in use.
        if (ctx.activeId === null) ctx.select(s.id);
        onBrief(briefOpen ? null : s.id);
        if (!briefOpen) ctx.uncover(s.id);
      }}
    />
  );
  // The visible way to open and close a terminal; ⌘-click and double-click
  // do the same.
  const openClose = (
    <button
      type="button"
      className="term-toggle nodrag"
      aria-label={live ? "Close terminal" : "Open terminal"}
      title={live ? "Back to a card (⌘-click the header)" : "Open as terminal (or double-click the card)"}
      onClick={(e) => {
        e.stopPropagation();
        ctx.toggleLive(s.id);
      }}
    >
      {live ? "close" : "open"}
    </button>
  );
  // Double-click a card: open it (the buttons have their own clicks).
  const onCardDoubleClick = (e: MouseEvent) => {
    if (e.target instanceof Element && e.target.closest("button")) return;
    e.stopPropagation();
    ctx.toggleLive(s.id);
  };
  const meta = (
    <span className="node-meta">
      {l.agent} · {l.needsYou ? <NeedsYouMark session={s.id}>{l.state}</NeedsYouMark> : <span>{l.state}</span>}
      {lead !== null && <LedBy name={lead} decides={decides} />}
    </span>
  );
  const orchestratorSwitch = <OrchestratorSwitch session={s} onClick={() => ctx.onOrchestrator(s)} />;
  const restartNeeded = restart !== null && <RestartLine session={s} line={restart} until={until} onClick={() => ctx.onRestart(s)} />;
  const edges = (
    <>
      {s.orchestrator && <NodeBadge />}
      <Handle type="target" position={Position.Top} isConnectable={false} className="handle-in" />
      <Handle type="source" position={Position.Bottom} className="handle-out" title="Drag to a card to connect it, or to the canvas for a new session" />
    </>
  );

  if (!live) {
    return (
      <div
        className={cls}
        data-session-drop={s.id}
        title={`${s.agent_cwd ?? s.cwd}\nDouble-click to open`}
        onMouseDownCapture={onPress}
        onClick={onMetaClick}
        onDoubleClick={onCardDoubleClick}
        onContextMenu={(e) => menu(e, s.id, "canvas")}
      >
        <div className="node-title">
          {eye}
          <span className="node-name">{s.name}</span>
          {infoButton}
          {openClose}
          {orchestratorSwitch}
          {done}
        </div>
        <div className="node-second">
          {meta}
          {clash}
          {history}
        </div>
        <CardTitle session={s} brief={brief} pull={pull} />
        {l.needsYou ? (
          <NeedsYouMark session={s.id} className="node-activity" skip>
            {activityOf(s, brief)}
          </NeedsYouMark>
        ) : (
          <div className="node-activity">{activityOf(s, brief)}</div>
        )}
        {/* The card has room for one of them. */}
        {restartNeeded || (report && <div className="node-report">→ {report.to}: {report.line}</div>)}
        {edges}
      </div>
    );
  }
  return (
    <div className={cls} data-session-drop={s.id} onMouseDownCapture={onPress}>
      <header className="live-header" title="Drag to move · ⌘-click to close" onClick={onMetaClick} onMouseDownCapture={keepForMenu} onContextMenu={(e) => menu(e, s.id, "canvas")}>
        {eye}
        <EditableName session={s} />
        {meta}
        {pull}
        {clash}
        {history}
        {restartNeeded}
        {infoButton}
        {openClose}
        {orchestratorSwitch}
        {done}
      </header>
      <NodeAskedBar
        session={s}
        focusTerminal={() => {
          ctx.select(s.id);
          setFocusRequest((n) => n + 1);
        }}
      />
      <div
        // Only the focused terminal scrolls (see canvasWheel.ts).
        className={`live-body nodrag nopan nokey${ctx.activeId === s.id ? " nowheel" : ""}`}
        onMouseDownCapture={onBodyPress}
        onMouseUpCapture={onBodyRest}
        onClickCapture={onBodyRest}
        onDoubleClickCapture={onBodyRest}
        onContextMenuCapture={onBodyRest}
      >
        {ctx.term && (
          <InTurn first={selected}>
            <TerminalView
              session={s}
              engine={ctx.term.engine}
              options={ctx.term.options}
              active={ctx.activeId === s.id}
              focusRequest={focusRequest + ctx.focusRequest}
              onAppAction={ctx.onAppAction}
            />
          </InTurn>
        )}
      </div>
      {edges}
    </div>
  );
});

/** A card's line about its work: the issue's key, the user's words or else the brief's, and its pull request. */
function CardTitle({ session: s, brief, pull }: { session: SessionInfo; brief: Brief | null; pull: ReactNode }) {
  const { editing } = useContext(TitlesContext);
  const issue = brief && issueParts(brief);
  const key = brief?.issue?.key;
  if (editing?.id === s.id && editing.place === "canvas") {
    return (
      <div className="node-issue">
        {key && `${key} `}
        <TitleField session={s} />
      </div>
    );
  }
  const own = s.title !== null && [key, s.title].filter(Boolean).join(" ");
  if (!own && !issue && !brief?.name && s.pulls.length === 0) return null;
  return (
    <div className="node-issue" title={s.title ?? brief?.issue?.title ?? brief?.name ?? undefined}>
      <span className="node-issue-line">{own || (issue?.line ?? brief?.name)}</span>
      {issue?.to && <span className="needs-you">{issue.to}</span>}
      {pull}
    </div>
  );
}

/** Takes the sessions itself: news of another one renders only the bar, not the node. */
function NodeAskedBar({ session, focusTerminal }: { session: SessionInfo; focusTerminal: () => void }) {
  const { activeId } = useContext(NodeActionsContext)!;
  const sessions = useContext(SessionsContext);
  return (
    <AskedBar
      session={session}
      sessions={sessions}
      focusTerminal={focusTerminal}
      // As its terminal, it scrolls only while that one is focused.
      className={activeId === session.id ? "nodrag nopan nowheel" : "nodrag nopan"}
    />
  );
}

/** ⓘ, on cards and headers: opens and closes a session's brief, and leaves the keyboard where it is. */
export function InfoButton({ open, onClick, className }: { open: boolean; onClick: () => void; className?: string }) {
  return (
    <button
      type="button"
      className={["info-toggle", open && "on", className].filter(Boolean).join(" ")}
      aria-label="Brief"
      aria-pressed={open}
      title={open ? "Close the brief" : "What this session works on"}
      onMouseDown={(e) => e.preventDefault()}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
    >
      ⓘ
    </button>
  );
}
