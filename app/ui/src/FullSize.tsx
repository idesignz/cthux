import { useContext, useMemo, useState } from "react";
import { AskedBar } from "./AskedBar";
import { NeedsYouMark } from "./NeedsYouMark";
import { BriefPanel } from "./BriefPanel";
import { briefView, type Briefs } from "./briefs";
import { toFlow } from "./graph";
import type { AppAction } from "./keymap";
import type { Size } from "./layout";
import { miniEdge, minimapRects } from "./minimap";
import { ledBy, restartLine, untilRestart } from "./orchestrator";
import { LedBy, OrchestratorBadge, OrchestratorSwitch, RestartLine } from "./OrchestratorBadge";
import type { SessionInfo, WorkspaceInfo } from "./protocol";
import { PullButton } from "./PullButton";
import { InfoButton, type NodeActions } from "./SessionNode";
import { sessionLabels, shownState } from "./sessions";
import { StatusEye } from "./StatusEye";
import { TerminalView } from "./TerminalView";
import { keepForMenu, RenameContext, SessionTitle } from "./titles";
import { NextButton } from "./WaitingList";

/** The mini-map's size, and the margin inside it. */
const MAP = { w: 160, h: 100 };
const PAD = 6;
/** Rects smaller than this are drawn at this size, so they can be hit. */
const MIN_SIDE = 3;

interface Props {
  workspace: WorkspaceInfo;
  /** Every session; the mini-map shows the workspace's. */
  sessions: SessionInfo[];
  /** The session shown. */
  session: SessionInfo;
  live: ReadonlySet<string>;
  /** How many children stand side by side in an arranged workspace. */
  perRow: number;
  /** How big an open terminal is on the canvas. */
  liveSize: Size;
  briefs: Briefs;
  /** The session whose brief lies over the terminal's right side. */
  briefFor: string | null;
  onBrief: (id: string | null) => void;
  /** The terminal engine, once loaded. */
  term: NodeActions["term"];
  /** False while a dialog has the keyboard. */
  active: boolean;
  /** Goes up when the terminal is to have the keyboard again. */
  focusAsked: number;
  /** A mini-map click: show that session instead. */
  onPick: (id: string) => void;
  /** How many questions wait for you, if Next has somewhere to go; else null. */
  waiting: number | null;
  onNext: (byKey: boolean) => void;
  onOrchestrator: (s: SessionInfo) => void;
  onRestart: (s: SessionInfo) => void;
  onAppAction: (a: AppAction) => void;
  /** Where ⌘↩ leads. */
  backTo: "canvas" | "grid";
}

/**
 * One session's terminal filling the canvas area (⌘↩), with the workspace's
 * tree as a mini-map in the corner. The canvas is unmounted meanwhile, so
 * this terminal is the session's only client.
 */
export function FullSize({ workspace, sessions, session: s, live, perRow, liveSize, briefs, briefFor, onBrief, term, active, focusAsked, onPick, waiting, onNext, onOrchestrator, onRestart, onAppAction, backTo }: Props) {
  const flow = useMemo(() => toFlow(sessions, workspace, live, null, perRow, liveSize), [sessions, workspace, live, perRow, liveSize]);
  const rects = useMemo(() => minimapRects(flow.nodes, { w: MAP.w - 2 * PAD, h: MAP.h - 2 * PAD }), [flow.nodes]);
  const names = new Map(flow.nodes.map((n) => [n.id, n.data.session.name]));
  const parent = s.parent ? sessions.find((p) => p.id === s.parent) : undefined;
  const l = sessionLabels(s);
  const lead = ledBy(sessions, s);
  const restart = restartLine(sessions, s);
  const briefed = flow.nodes.find((n) => n.id === briefFor)?.data.session;
  const { menu } = useContext(RenameContext);
  const [hovered, setHovered] = useState<string | null>(null);
  // From the cards there are: one that goes away sends no mouseleave.
  const hoveredName = hovered === null ? undefined : names.get(hovered);
  const [focusRequest, setFocusRequest] = useState(0);
  const focusTerminal = () => setFocusRequest((n) => n + 1);
  /** Back to the terminal, which may have lost the focus to the panel's text. */
  const closeBrief = () => {
    onBrief(null);
    focusTerminal();
  };

  return (
    <section className="fullsize" aria-label={`${s.name}, full size`} data-session-drop={s.id}>
      <header className="full-header" onMouseDown={keepForMenu} onContextMenu={(e) => menu(e, s.id, "full")}>
        <StatusEye state={shownState(s)} />
        <span className="full-path" title={s.agent_cwd ?? s.cwd}>
          {[workspace.name, parent?.name, s.name].filter(Boolean).join(" › ")}
        </span>
        <SessionTitle session={s} place="full" />
        {s.orchestrator && <OrchestratorBadge />}
        <span className="node-meta">
          {l.agent} · {l.needsYou ? <NeedsYouMark session={s.id}>{l.state}</NeedsYouMark> : <span>{l.state}</span>}
          {lead && <LedBy {...lead} />}
        </span>
        <PullButton pulls={s.pulls} />
        {restart !== null && <RestartLine session={s} line={restart} until={untilRestart(sessions, s)} onClick={() => onRestart(s)} />}
        {waiting !== null && <NextButton count={waiting} onNext={onNext} />}
        {briefView(s.id, briefs, sessions) && (
          <InfoButton open={briefFor === s.id} onClick={() => (briefFor === s.id ? closeBrief() : onBrief(s.id))} />
        )}
        <OrchestratorSwitch session={s} onClick={() => onOrchestrator(s)} />
        <span className="full-hint">
          <kbd>⌘↩</kbd> back to {backTo}
        </span>
      </header>
      <AskedBar key={s.id} session={s} sessions={sessions} focusTerminal={focusTerminal} />
      <div className="full-body">
        {term && (
          <TerminalView
            key={s.id}
            session={s}
            engine={term.engine}
            options={term.options}
            active={active}
            focusRequest={focusRequest + focusAsked}
            onAppAction={onAppAction}
          />
        )}
        {briefed && (
          <BriefPanel
            session={briefed}
            view={briefView(briefed.id, briefs, sessions)}
            onClose={closeBrief}
            onShow={onBrief}
            // This terminal is open already: out of its way.
            onOpenTerminal={(id) => (id === s.id ? closeBrief() : onPick(id))}
          />
        )}
      </div>
      {/* Clicks here must not take the focus from the terminal. */}
      <div className={briefed ? "minimap beside-panel" : "minimap"} role="group" aria-label="Mini-map" data-no-drop onMouseDown={(e) => e.preventDefault()}>
        <svg width={MAP.w} height={MAP.h} viewBox={`${-PAD} ${-PAD} ${MAP.w} ${MAP.h}`}>
          {flow.edges.map((e) => (
            <polyline key={e.id} className="mini-edge" fill="none" points={miniEdge(e, flow.nodes, rects)} />
          ))}
          {rects.map((r) => {
            const current = r.id === s.id;
            const w = Math.max(r.w, MIN_SIDE);
            const h = Math.max(r.h, MIN_SIDE);
            return (
              <rect
                key={r.id}
                role="button"
                aria-label={names.get(r.id)}
                aria-current={current ? "true" : undefined}
                className={`mini-node ${r.state}${current ? " current" : ""}`}
                x={r.x + (r.w - w) / 2}
                y={r.y + (r.h - h) / 2}
                width={w}
                height={h}
                rx={Math.min(2, w / 4)}
                onClick={() => onPick(r.id)}
                onMouseEnter={() => setHovered(r.id)}
                onMouseLeave={() => setHovered(null)}
              />
            );
          })}
        </svg>
      </div>
      {hoveredName !== undefined && (
        <div className={briefed ? "minimap-name beside-panel" : "minimap-name"} aria-hidden="true">
          {hoveredName}
        </div>
      )}
    </section>
  );
}
