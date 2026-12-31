import type { Ref } from "react";
import type { Briefs } from "./briefs";
import { IssueList } from "./IssueList";
import type { IssueInfo, SessionInfo, WorkspaceInfo } from "./protocol";
import { SanityMeter } from "./SanityMeter";
import { SessionList } from "./SessionList";
import type { Status } from "./sessions";
import { SidebarIcon } from "./SidebarIcon";
import { UpdateBadge, VersionBadge } from "./UpdateBadge";
import type { WaitingRow } from "./waiting";
import { WaitingList } from "./WaitingList";

interface Props {
  workspaces: WorkspaceInfo[];
  sessions: SessionInfo[];
  selected: string | null;
  /** The selected session. */
  session: string | null;
  status: Status | null;
  briefs: Briefs;
  /** What waits for you, in all workspaces. */
  waiting: WaitingRow[];
  /** False: `waiting` may be incomplete. */
  waitingKnown: boolean;
  /** When you went from one session's terminal to another's. */
  switches: number[];
  /** There is somewhere for Next to go. */
  hasNext: boolean;
  onNext: (byKey: boolean) => void;
  onSelect: (id: string) => void;
  onAdd: () => void;
  /** Asks whether to remove a workspace. */
  onRemove: (id: string) => void;
  /** A click on a session, or on what waits for you. */
  onGoTo: (sessionId: string) => void;
  /** Select a session and open its brief. */
  onShowSession: (sessionId: string) => void;
  onIssuePress: (e: PointerEvent, issue: IssueInfo) => void;
  onSettings: () => void;
  onIssueSource: (workspace: string) => void;
  /** Changes when the Linear key has. */
  linearAt: number;
  /** The version that runs; null: not known yet. */
  version: string | null;
  /** A version there is to update to; null: none is known. */
  newVersion: string | null;
  onUpdate: () => void;
  /** It stays mounted while hidden, so its search and issues are still there. */
  hidden?: boolean;
  onHide: () => void;
  hideRef?: Ref<HTMLButtonElement>;
}

/** The left menu: what waits for you, every session, and the shown workspace's issues. */
export function WorkspaceSidebar({ workspaces, sessions, selected, session, status, briefs, waiting, waitingKnown, switches, hasNext, onNext, onSelect, onAdd, onRemove, onGoTo, onShowSession, onIssuePress, onSettings, onIssueSource, linearAt, version, newVersion, onUpdate, hidden, onHide, hideRef }: Props) {
  const shown = workspaces.find((w) => w.id === selected);
  return (
    // Not displayed, nothing in it can take the focus.
    <aside className="sidebar" style={hidden ? { display: "none" } : undefined}>
      <header className="sidebar-header">
        <span className="brand">cthux</span>
        <button
          ref={hideRef}
          type="button"
          className="sidebar-toggle"
          aria-label="Hide sidebar"
          title="Hide the sidebar (⌘B)"
          // The press moves no focus: a terminal in use keeps the keyboard.
          onMouseDown={(e) => e.preventDefault()}
          onClick={onHide}
        >
          <SidebarIcon />
        </button>
      </header>
      {waitingKnown && <SanityMeter rows={waiting} switches={switches} />}
      <WaitingList sessions={sessions} rows={waiting} known={waitingKnown} hasNext={hasNext} onNext={onNext} />
      <SessionList
        workspaces={workspaces}
        sessions={sessions}
        selected={selected}
        session={session}
        onSelect={onSelect}
        onRemove={onRemove}
        onGoTo={onGoTo}
      />
      <button className="new-workspace" onClick={onAdd}>
        + workspace
      </button>
      {status && <p className="hint status">{status.message}</p>}
      {status?.details && <p className="hint details">{status.details}</p>}
      {shown && <IssueList workspace={shown} sessions={sessions} briefs={briefs} onShow={onShowSession} onPress={onIssuePress} onSource={onIssueSource} onSettings={onSettings} linearAt={linearAt} />}
      <footer className="sidebar-footer">
        <button type="button" className="settings-button" title="Settings (⌘,)" onMouseDown={(e) => e.preventDefault()} onClick={onSettings}>
          <span aria-hidden="true">⚙</span> Settings
        </button>
        {newVersion !== null ? (
          <UpdateBadge version={newVersion} onClick={onUpdate} />
        ) : (
          version !== null && <VersionBadge version={version} onClick={onSettings} />
        )}
      </footer>
    </aside>
  );
}
