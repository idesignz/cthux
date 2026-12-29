import { useLayoutEffect, useRef, type MouseEvent } from "react";
import { AlertDialog } from "./AlertDialog";
import { cancelUpdate, installUpdate } from "./bridge";
import { Markdown } from "./Markdown";
import type { UpdateState } from "./protocol";

interface Props {
  update: UpdateState;
  /** Something written in cthux itself isn't sent. */
  unsent: boolean;
  onClose: () => void;
}

/** Asks whether to update, and stays while it does. */
export function UpdateDialog({ update: { current, available, install }, unsent, onClose }: Props) {
  const { state } = install;
  const loading = state === "loading";
  const failed = state === "failed";
  const loadingSince = useRef(0);
  useLayoutEffect(() => {
    if (loading) loadingSince.current = performance.now();
  }, [loading]);
  // Cancel appears where Update was: the rest of a double click isn't meant for it.
  // A click by key has no detail.
  const meant = ({ detail }: MouseEvent) => !loading || detail === 0 || (detail === 1 && performance.now() - loadingSince.current >= 500);
  const close = () => {
    if (loading) cancelUpdate();
    onClose();
  };
  return (
    <AlertDialog
      // Anew with each step: the button with the focus may be gone, and Esc with it.
      key={state}
      title={available ? `Update cthux to ${available.version}? You have ${current}.` : failed && install.why}
      close={state === "idle" ? "Later" : failed ? "Close" : "Cancel"}
      other={
        state === "idle"
          ? { label: "Update", onClick: installUpdate }
          : failed && available
            ? { label: "Try again", onClick: installUpdate }
            : undefined
      }
      busy={state === "installing"}
      heed={meant}
      onClose={close}
    >
      {available && (
        <>
          <p>cthux closes and opens again. Your sessions keep running.</p>
          {unsent && <p>What you wrote in the panel and didn't send is lost.</p>}
          <p className="more">What's new</p>
          <div className="update-notes">
            <Markdown text={available.notes} />
          </div>
        </>
      )}
      {(loading || state === "installing") && (
        <p role="status">{install.state !== "loading" ? "Installing…" : install.percent === null ? "Loading…" : `Loading… ${install.percent}%`}</p>
      )}
      {failed && available && <p className="error">{install.why}</p>}
    </AlertDialog>
  );
}
