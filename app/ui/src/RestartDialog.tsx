import { useEffect, useState } from "react";
import { AlertDialog } from "./AlertDialog";
import { notNowText } from "./blocked";
import { isCreateError, restartSession } from "./bridge";
import type { Blocked, SessionInfo } from "./protocol";
import { clearUnsent, hasUnsent } from "./unsent";

interface Props {
  session: SessionInfo;
  /** The session has ended. The dialog stays only if a restart did that, to say why. */
  gone: boolean;
  onClose: () => void;
}

/** It was idle, but may have gone on since. */
function blockedText({ name, state }: SessionInfo, { reason }: Blocked): string {
  if (reason === "no_agent") return `Claude isn't running in ${name}.`;
  return notNowText(reason === "needs_you" || reason === "starting" ? reason : "working", name, state, "Restart it when it's idle.");
}

/** Asks before a session is restarted in place, and stays until it runs again. */
export function RestartDialog({ session: s, gone, onClose }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const restart = async () => {
    setBusy(true);
    setError(null);
    let why: string | null;
    try {
      const blocked = await restartSession(s.id);
      why = blocked && blockedText(s, blocked);
    } catch (e) {
      why = isCreateError(e) ? e.message : String(e);
    }
    if (why !== null) {
      setBusy(false);
      setError(why);
      return;
    }
    clearUnsent(s.id);
    onClose();
  };

  const over = gone && !busy;
  const pointless = over && error === null;
  useEffect(() => {
    if (pointless) onClose();
  }, [pointless, onClose]);

  return (
    <AlertDialog
      title={
        <>
          Restart <strong>{s.name}</strong>? Its conversation goes on. Commands it runs in the background end.
        </>
      }
      close={over ? "Close" : "Cancel"}
      other={over ? undefined : { label: busy ? "Restarting…" : "Restart", onClick: () => void restart() }}
      busy={busy}
      onClose={onClose}
    >
      {hasUnsent(s.id) && <p>The text you typed there and didn't send is lost.</p>}
      {error && <p className="error">{error}</p>}
    </AlertDialog>
  );
}
