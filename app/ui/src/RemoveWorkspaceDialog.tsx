import { useState } from "react";
import { AlertDialog } from "./AlertDialog";
import { isCreateError, removeWorkspace } from "./bridge";
import type { SessionInfo, SessionState, WorkspaceInfo } from "./protocol";
import { shownState } from "./sessions";
import { sessionsIn } from "./workspaces";

interface Props {
  workspace: WorkspaceInfo;
  sessions: SessionInfo[];
  onClose: () => void;
  onRemoved: () => void;
}

/** Asks before a workspace is removed: every session in it ends. */
export function RemoveWorkspaceDialog({ workspace, sessions, onClose, onRemoved }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mine = sessionsIn(sessions, workspace.id);
  const names = (state: SessionState) => mine.filter((s) => shownState(s) === state).map((s) => s.name);
  const needYou = names("needs_you");
  const working = names("working");

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await removeWorkspace(workspace.id);
    } catch (e) {
      setBusy(false);
      setError(isCreateError(e) ? e.message : String(e));
      return;
    }
    onRemoved();
  };

  return (
    <AlertDialog
      title={
        <>
          Remove <strong>{workspace.name}</strong>?{" "}
          {mine.length === 0 ? "It has no running sessions." : `This ends ${mine.length === 1 ? "1 session" : `${mine.length} sessions`}.`}
        </>
      }
      close="Cancel"
      other={{ label: "Remove", onClick: () => void remove(), danger: true }}
      busy={busy}
      onClose={onClose}
    >
      {needYou.length > 0 && <p className="needs-you">Need you: {needYou.join(", ")}</p>}
      {working.length > 0 && <p>Working: {working.join(", ")}</p>}
      <p className="more">Folders, git branches and files stay as they are, and so do Claude's saved conversations.</p>
      {error && <p className="error">Couldn't remove {workspace.name}: {error}</p>}
    </AlertDialog>
  );
}
