import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { loadFold, saveFold, SESSIONS_FOLD, workspaceFold } from "./folds";
import { OrchestratorMark } from "./OrchestratorBadge";
import { DEFAULT_WORKSPACE_ID, runningAgent, type SessionInfo, type WorkspaceInfo } from "./protocol";
import { SectionFold } from "./SectionFold";
import { AGENT_WORDS, shownState, STATE_WORDS } from "./sessions";
import { sessionRows, treeLines } from "./sessionTree";
import { StatusEye } from "./StatusEye";
import { counts } from "./workspaces";

/** Deeper children stand no further in, or no room is left for their names. */
const MAX_INDENT = 6;
const INDENT = 18;
/** Where a root's eye starts, and half the eye's width: a line hangs from the middle of the parent's eye. */
const EYE_LEFT = 26;
const EYE_MIDDLE = 9;

interface Props {
  workspaces: WorkspaceInfo[];
  sessions: SessionInfo[];
  /** The workspace shown. */
  selected: string | null;
  /** The session selected in it. */
  session: string | null;
  onSelect: (workspaceId: string) => void;
  /** Asks whether to remove a workspace. */
  onRemove: (workspaceId: string) => void;
  /** Goes to a session, in whichever workspace it is. */
  onGoTo: (sessionId: string) => void;
}

/** A press moves no focus: a terminal in use keeps the keyboard. */
const keepFocus = (e: MouseEvent) => e.preventDefault();

/** Every workspace with its sessions as a tree, and who needs you. */
export function SessionList({ workspaces, sessions, selected, session, onSelect, onRemove, onGoTo }: Props) {
  // The folds are in localStorage; this shows a change of them.
  const [, setChanges] = useState(0);
  const toggle = (key: string) => {
    saveFold(key, !loadFold(key));
    setChanges((n) => n + 1);
  };
  const folded = loadFold(SESSIONS_FOLD);

  return (
    <>
      <SectionFold label="Sessions" folded={folded} onToggle={() => toggle(SESSIONS_FOLD)} />
      <nav className="session-list" aria-label="Workspaces and sessions">
        <ul className="ws-list">
          {workspaces.map((w, i) => {
            const c = counts(sessions, w.id);
            const key = workspaceFold(w.id);
            const open = !loadFold(key);
            return (
              <li key={w.id}>
                <div className={`ws-row ${w.id === selected ? "selected" : ""}`}>
                  {!folded &&
                    (c.sessions > 0 ? (
                      <button
                        type="button"
                        className="ws-fold"
                        aria-expanded={open}
                        aria-label={`Sessions of ${w.name}`}
                        onMouseDown={keepFocus}
                        onClick={() => toggle(key)}
                      >
                        <span className="chevron" />
                      </button>
                    ) : (
                      <span className="ws-fold" />
                    ))}
                  <button
                    className="ws"
                    aria-current={w.id === selected ? "true" : undefined}
                    title={`${w.name}\n${w.folder}${i < 9 ? `\n⌘${i + 1}` : ""}`}
                    onMouseDown={keepFocus}
                    onClick={() => onSelect(w.id)}
                  >
                    <span className="ws-name">{w.name}</span>
                    {c.needsYou > 0 && (
                      <span className="ws-badge" title={`${c.needsYou} need you`}>
                        {c.needsYou}
                      </span>
                    )}
                    <span className="ws-count" title={`${c.sessions} sessions`}>
                      {c.sessions}
                    </span>
                  </button>
                  {w.id === selected && w.id !== DEFAULT_WORKSPACE_ID && (
                    <button className="ws-remove" title={`Remove ${w.name} and end its sessions`} onClick={() => onRemove(w.id)}>
                      Remove…
                    </button>
                  )}
                </div>
                {!folded && open && c.sessions > 0 && <Rows workspace={w.id} sessions={sessions} selected={session} onGoTo={onGoTo} />}
              </li>
            );
          })}
        </ul>
      </nav>
    </>
  );
}

function Rows({ workspace, sessions, selected, onGoTo }: { workspace: string; sessions: SessionInfo[]; selected: string | null; onGoTo: (id: string) => void }) {
  const rows = useMemo(() => {
    const tree = sessionRows(sessions, workspace);
    const lines = treeLines(tree.map((r) => Math.min(r.depth, MAX_INDENT)));
    return tree.map((r, i) => ({ session: r.session, lines: lines[i] }));
  }, [sessions, workspace]);
  return (
    <ul className="sess-list">
      {rows.map((r) => (
        <li key={r.session.id}>
          <Row session={r.session} lines={r.lines} selected={r.session.id === selected} onGoTo={onGoTo} />
        </li>
      ))}
    </ul>
  );
}

/** `lines`: a tree line per level the row is indented, and whether it runs on below. */
function Row({ session: s, lines, selected, onGoTo }: { session: SessionInfo; lines: boolean[]; selected: boolean; onGoTo: (id: string) => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (selected) ref.current?.scrollIntoView?.({ block: "nearest" });
  }, [selected]);
  const state = shownState(s);
  const agent = runningAgent(s);
  const look = ["sess", s.done && "done", state === "needs_you" && "needs-you"].filter(Boolean).join(" ");
  return (
    <button
      ref={ref}
      type="button"
      className={look}
      aria-current={selected ? "true" : undefined}
      aria-label={`${s.orchestrator ? "Orchestrator " : ""}${s.name} ${STATE_WORDS[state]}`}
      title={`${s.name}\n${AGENT_WORDS[agent]}\n${s.agent_cwd ?? s.cwd}`}
      style={{ paddingLeft: EYE_LEFT + INDENT * lines.length }}
      onMouseDown={keepFocus}
      onClick={() => onGoTo(s.id)}
    >
      {lines.map((on, i) => (
        <span
          key={i}
          className={["sess-line", on && "on", i === lines.length - 1 && "branch"].filter(Boolean).join(" ")}
          style={{ left: EYE_LEFT + EYE_MIDDLE + INDENT * i }}
          aria-hidden="true"
        />
      ))}
      <StatusEye state={state} />
      {s.orchestrator && <OrchestratorMark />}
      {agent === "shell" && (
        <span className="sess-shell" aria-hidden="true">
          {">_"}
        </span>
      )}
      <span className="sess-name">{s.name}</span>
      <span className="sess-state">{STATE_WORDS[state]}</span>
    </button>
  );
}
