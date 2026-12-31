import { memo, useCallback, useContext, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode, type Ref, type RefObject } from "react";
import { AskedBar } from "./AskedBar";
import { NeedsYouMark } from "./NeedsYouMark";
import { BriefPanel } from "./BriefPanel";
import { briefView, type Briefs } from "./briefs";
import { routeGridWheel } from "./gridWheel";
import type { AppAction } from "./keymap";
import { leadColors } from "./leadColors";
import { orchestratorOf } from "./orchestrator";
import { OrchestratorBadge, SessionsContext } from "./OrchestratorBadge";
import type { SessionInfo, WorkspaceInfo } from "./protocol";
import { InfoButton, type NodeActions } from "./SessionNode";
import { sessionLabels, shownState } from "./sessions";
import { sessionRows } from "./sessionTree";
import { RenameContext, SessionTitle } from "./titles";
import { StatusEye } from "./StatusEye";
import { TerminalView } from "./TerminalView";
import { InTurn } from "./turns";
import { NextButton } from "./WaitingList";

export interface GridHandle {
  /** Scrolls to a session's tile; its terminal takes the keyboard. */
  show(id: string): void;
}

interface Props {
  ref?: Ref<GridHandle>;
  workspace: WorkspaceInfo;
  /** Every session; the grid shows the workspace's. */
  sessions: SessionInfo[];
  /** At most so many terminals stand side by side; fewer share the whole width. */
  perRow: number;
  selected: string | null;
  /** The terminal engine, once loaded. */
  term: NodeActions["term"];
  /** False while a dialog has the keyboard. */
  active: boolean;
  briefs: Briefs;
  briefFor: string | null;
  onBrief: (id: string | null) => void;
  /** How far down the grid is; outlives it while a session is shown full-size. */
  scroll: RefObject<number>;
  /** How many questions wait for you, if Next has somewhere to go; else null. */
  waiting: number | null;
  onNext: (byKey: boolean) => void;
  onSelect: (id: string | null) => void;
  onFull: (id: string) => void;
  /** Goes to a session, in whichever workspace it is. */
  onGoTo: (id: string) => void;
  onBack: () => void;
  onAppAction: (a: AppAction) => void;
}

/** On what the engine drew, which handles the press itself. */
const onTerminal = (e: MouseEvent) => e.target instanceof Element && e.target.closest(".term-engine > *") !== null;

const tileOf = (scroller: HTMLElement, id: string) => scroller.querySelector(`[data-session-drop="${CSS.escape(id)}"]`);

/** Every terminal of a workspace side by side, in the left menu's order. The canvas is unmounted meanwhile: one client per session. */
export function Grid({ ref, workspace, sessions, perRow, selected, term, active, briefs, briefFor, onBrief, scroll, waiting, onNext, onSelect, onFull, onGoTo, onBack, onAppAction }: Props): ReactNode {
  const scrollRef = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => sessionRows(sessions, workspace.id).map((r) => r.session), [sessions, workspace.id]);
  const leads = useMemo(() => leadColors(rows, sessions), [rows, sessions]);
  const inUse = rows.some((s) => s.id === selected) ? selected : null;
  const activeId = active ? inUse : null;
  const briefed = rows.find((s) => s.id === briefFor);
  const [focusRequest, setFocusRequest] = useState(0);
  const focusTerminal = useCallback(
    (id: string) => {
      onSelect(id);
      setFocusRequest((n) => n + 1);
    },
    [onSelect],
  );
  /** Closed, it gives the keyboard back to the terminal in use, which may have lost it to the panel's text. */
  const showBrief = useCallback(
    (id: string | null) => {
      onBrief(id);
      if (id === null) setFocusRequest((n) => n + 1);
    },
    [onBrief],
  );

  useImperativeHandle(
    ref,
    () => ({
      show(id) {
        // It could cover the terminal that takes the keyboard.
        onBrief(null);
        tileOf(scrollRef.current!, id)?.scrollIntoView({ block: "nearest" });
        focusTerminal(id);
      },
    }),
    [focusTerminal, onBrief],
  );

  const inUseAtFirst = useRef(inUse);
  useLayoutEffect(() => {
    const el = scrollRef.current!;
    el.scrollTop = scroll.current;
    if (inUseAtFirst.current) tileOf(el, inUseAtFirst.current)?.scrollIntoView({ block: "nearest" });
  }, [scroll]);
  useEffect(() => routeGridWheel(scrollRef.current!), []);

  /** The tiles that have been near the visible part. */
  const [near, setNear] = useState<ReadonlySet<string>>(new Set());
  const observer = useRef<IntersectionObserver | null>(null);
  useEffect(() => {
    observer.current = new IntersectionObserver(
      (entries) => {
        const ids = entries.filter((e) => e.isIntersecting).map((e) => e.target.getAttribute("data-session-drop")!);
        if (ids.length > 0) setNear((old) => new Set([...old, ...ids]));
      },
      { root: scrollRef.current, rootMargin: "50% 0px" },
    );
    return () => observer.current?.disconnect();
  }, []);
  const ids = rows.map((s) => s.id).join("\n");
  useEffect(() => {
    for (const tile of scrollRef.current!.querySelectorAll(".grid-tile")) observer.current?.observe(tile);
  }, [ids]);

  // Only the terminal in use may keep the keyboard, or what you type would go to another session.
  useEffect(() => {
    const a = document.activeElement;
    if (!(a instanceof HTMLElement) || !a.closest(".term-host")) return;
    if (a.closest(".grid-tile")?.getAttribute("data-session-drop") !== activeId) a.blur();
  }, [activeId]);

  return (
    <SessionsContext.Provider value={sessions}>
      <section className="grid-view" aria-label={`${workspace.name}, all terminals`}>
        <header className="full-header">
          <span className="full-path">{workspace.name}</span>
          <span className="node-meta">{rows.length === 1 ? "1 session" : `${rows.length} sessions`}</span>
          {waiting !== null && <NextButton count={waiting} onNext={onNext} />}
          <button type="button" className="corner-button" onClick={onBack}>
            Back to canvas
          </button>
        </header>
        <div className="grid-body">
          <div
            className="grid-scroll"
            ref={scrollRef}
            onScroll={(e) => {
              scroll.current = e.currentTarget.scrollTop;
            }}
            onMouseDown={(e) => {
              const onScrollbar = e.target === e.currentTarget && e.nativeEvent.offsetX >= e.currentTarget.clientWidth;
              if (!onScrollbar && e.target instanceof Element && !e.target.closest(".grid-tile")) onSelect(null);
            }}
          >
            <div className="grid-tiles" style={{ "--per-row": String(Math.max(1, Math.min(perRow, rows.length))) } as CSSProperties}>
              {rows.map((s) => {
                const lead = leads.get(s.id);
                return (
                  <Tile
                    key={s.id}
                    session={s}
                    color={lead?.color}
                    ledBy={orchestratorOf(sessions, s)?.name ?? null}
                    selected={s.id === inUse}
                    active={s.id === activeId}
                    near={near.has(s.id)}
                    info={briefView(s.id, briefs, sessions) !== null}
                    briefOpen={s.id === briefFor}
                    focusRequest={s.id === activeId ? focusRequest : 0}
                    term={term}
                    onBrief={showBrief}
                    onSelect={onSelect}
                    onFocus={focusTerminal}
                    onFull={onFull}
                    onAppAction={onAppAction}
                  />
                );
              })}
            </div>
            {rows.length === 0 && <p className="canvas-empty">No sessions in this workspace.</p>}
          </div>
          {briefed && (
            <BriefPanel
              session={briefed}
              view={briefView(briefed.id, briefs, sessions)}
              onClose={() => showBrief(null)}
              onShow={onBrief}
              onOpenTerminal={onGoTo}
            />
          )}
        </div>
      </section>
    </SessionsContext.Provider>
  );
}

interface TileProps {
  session: SessionInfo;
  /** Its orchestrator's. */
  color: string | undefined;
  /** The orchestrator above it. */
  ledBy: string | null;
  selected: boolean;
  /** Its terminal has the keyboard. */
  active: boolean;
  near: boolean;
  /** There is a brief to open. */
  info: boolean;
  briefOpen: boolean;
  focusRequest: number;
  term: NodeActions["term"];
  onBrief: (id: string | null) => void;
  onSelect: (id: string) => void;
  onFocus: (id: string) => void;
  onFull: (id: string) => void;
  onAppAction: (a: AppAction) => void;
}

const Tile = memo(function Tile({ session: s, color, ledBy, selected, active, near, info, briefOpen, focusRequest, term, onBrief, onSelect, onFocus, onFull, onAppAction }: TileProps) {
  // Once connected it stays so, or scrolling would make its program redraw each time.
  const [connected, setConnected] = useState(false);
  const { menu } = useContext(RenameContext);
  if ((near || selected) && !connected) setConnected(true);
  const l = sessionLabels(s);
  const cls = ["session-node session-live grid-tile", shownState(s), s.orchestrator && "orchestrator", selected && "selected", s.done && "done"].filter(Boolean).join(" ");
  const onPress = (e: MouseEvent) => {
    if (e.target instanceof Element && e.target.closest(".info-toggle, .term-toggle, .asked-bar, .title-field")) return;
    if (onTerminal(e)) onSelect(s.id);
    else onFocus(s.id);
  };
  return (
    <div className={cls} role="group" aria-label={s.name} data-session-drop={s.id} style={color ? ({ "--lead": color } as CSSProperties) : undefined} onMouseDownCapture={onPress}>
      <header
        className="live-header"
        onContextMenu={(e) => menu(e, s.id, "grid")}
        title={[s.agent_cwd ?? s.cwd, ledBy !== null && `Led by ${ledBy}`, "Double-click for full-size"].filter(Boolean).join("\n")}
        // The keyboard stays in the terminal.
        onMouseDown={(e) => e.preventDefault()}
        onDoubleClick={(e) => {
          if (!(e.target instanceof Element && e.target.closest("button"))) onFull(s.id);
        }}
      >
        <StatusEye state={shownState(s)} />
        <span className="node-name">{s.name}</span>
        <SessionTitle session={s} place="grid" />
        {s.orchestrator && <OrchestratorBadge short />}
        <span className="node-meta">
          {l.agent} · {l.needsYou ? <NeedsYouMark session={s.id}>{l.state}</NeedsYouMark> : <span>{l.state}</span>}
        </span>
        {info && <InfoButton open={briefOpen} onClick={() => onBrief(briefOpen ? null : s.id)} />}
        <button type="button" className="term-toggle" title="Show only this terminal (⌘↩)" onClick={() => onFull(s.id)}>
          Full-size
        </button>
      </header>
      <TileAskedBar session={s} onFocus={onFocus} active={active} />
      <div
        className={active ? "live-body nowheel" : "live-body"}
        // Beside the terminal, or before it is there: it has just been given the focus, which the browser would take away after the press.
        onMouseDown={(e) => {
          if (!onTerminal(e)) e.preventDefault();
        }}
        // Tab reaches terminals, too: what gets the keys must be marked as in use.
        onFocusCapture={() => {
          if (!selected) onSelect(s.id);
        }}
      >
        {term && connected && (
          <InTurn first={selected}>
            <TerminalView session={s} engine={term.engine} options={term.options} active={active} focusRequest={focusRequest} onAppAction={onAppAction} />
          </InTurn>
        )}
      </div>
    </div>
  );
});

/** Takes the sessions itself: news of another one renders only the bar, not the tile. */
function TileAskedBar({ session, active, onFocus }: { session: SessionInfo; active: boolean; onFocus: (id: string) => void }) {
  return <AskedBar session={session} sessions={useContext(SessionsContext)} focusTerminal={() => onFocus(session.id)} className={active ? "nowheel" : undefined} />;
}
