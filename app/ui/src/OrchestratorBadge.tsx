import { useViewportStore } from "@xyflow/react";
import { createContext, type CSSProperties, type MouseEvent } from "react";
import { cannotRestart, typedByHand } from "./orchestrator";
import type { SessionInfo } from "./protocol";

/** Every session, for what a node shows of the others: who leads it. */
export const SessionsContext = createContext<SessionInfo[]>([]);

/** Below this zoom a card's badge is only its symbol. */
const SYMBOL_ZOOM = 0.5;

/** Marks an orchestrator, by its words and shape too. */
export function OrchestratorBadge({ short = false, className, style }: { short?: boolean; className?: string; style?: CSSProperties }) {
  return (
    <span className={className ? `orchestrator-badge ${className}` : "orchestrator-badge"} style={style} title="Orchestrator">
      {short ? "◆" : "◆ ORCHESTRATOR"}
    </span>
  );
}

/** The badge's symbol, before an orchestrator's name in the sidebar. */
export const OrchestratorMark = () => <span title="Orchestrator">◆ </span>;

/** The badge over a node's upper edge, as large on screen at every zoom. The only part of a node that renders while zooming. */
export function NodeBadge() {
  const zoom = useViewportStore((s) => s.transform[2]);
  const short = zoom < SYMBOL_ZOOM;
  // The symbol sits in the middle of the edge; the words stay clear of the card's title.
  return <OrchestratorBadge short={short} className={short ? "on-edge short" : "on-edge"} style={{ transform: `${short ? "translateY(50%) " : ""}scale(${1 / zoom})` }} />;
}

/** On cards and headers: a press leaves the keyboard where it is. */
const press = (onClick: () => void) => ({
  onMouseDown: (e: MouseEvent) => e.preventDefault(),
  onClick: (e: MouseEvent) => {
    e.stopPropagation();
    onClick();
  },
});

/** Opens the dialog that makes a Claude session an orchestrator, or stops it being one. */
export function OrchestratorSwitch({ session: s, onClick }: { session: SessionInfo; onClick: () => void }) {
  if (s.agent !== "claude") return null;
  return (
    <button
      type="button"
      className={`orchestrator-toggle nodrag ${s.orchestrator ? "on" : ""}`}
      aria-label="Orchestrator"
      aria-pressed={s.orchestrator}
      title={s.orchestrator ? `Orchestrator: ${s.answers ? "decides for" : "coordinates"} the sessions below it` : "Make it the orchestrator of the sessions below it"}
      {...press(onClick)}
    >
      {s.orchestrator ? "◆" : "◇"}
    </button>
  );
}

/** `↑ lead-92`: who leads the session, and whether it `decides` for it. */
export function LedBy({ name, decides }: { name: string; decides: boolean }) {
  return (
    <span className="led-by" title={`${name} ${decides ? "decides for" : "coordinates"} this session`}>
      ↑ {name}
    </span>
  );
}

/** The line, which may be cut off, and what else there is to say. */
const tooltip = (line: string, ...more: (string | null)[]) => {
  const said = more.filter((m) => m !== null);
  return said.length === 0 ? line : `${[line, ...said].join(". ")}.`;
};

/** What a restart would change, as the button for it; `until`: who decides until then (`untilRestart`). */
export function RestartLine({ session: s, line, until, onClick }: { session: SessionInfo; line: string; until: string | null; onClick: () => void }) {
  if (typedByHand(s)) {
    return (
      <span className="restart-line" title={tooltip(line, until)}>
        {line}
      </span>
    );
  }
  const why = cannotRestart(s);
  // Not `disabled`: a press on it would then take the keyboard from a terminal.
  return (
    <button type="button" className="restart-line nodrag" aria-disabled={why !== null} title={tooltip(line, until, why)} {...press(() => why === null && onClick())}>
      {line}
    </button>
  );
}
