import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { createWorkspace, isCreateError } from "./bridge";
import { resolveFolder } from "./completion";
import { FolderField } from "./FolderField";
import type { CreateError, WorkspaceInfo } from "./protocol";

interface Props {
  /** Where a relative folder starts (the home folder); never empty. */
  base: string;
  onClose: () => void;
  onCreated: (w: WorkspaceInfo) => void;
}

/** A new workspace: a name and the folder its sessions start in. */
export function WorkspaceDialog({ base, onClose, onCreated }: Props) {
  const nameId = useId();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<CreateError | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);

  useEffect(() => nameRef.current?.focus(), []);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    if (!name.trim()) {
      setErr({ code: "name_invalid", message: "Give the workspace a name.", suggestion: null });
      return;
    }
    setBusy(true);
    setErr(null);
    try {
      onCreated(await createWorkspace(name.trim(), resolveFolder(folder, base)));
    } catch (x) {
      setErr(isCreateError(x) ? x : { code: "spawn_failed", message: String(x), suggestion: null });
    } finally {
      setBusy(false);
    }
  }

  const nameErr =
    err?.code === "name_taken" ? "A workspace with that name exists." : err?.code === "name_invalid" ? err.message : null;
  const otherErr = err && !["name_taken", "name_invalid", "cwd_missing"].includes(err.code) ? err : null;

  // Once Create is sent the session is coming: the dialog stays until it is there.
  const close = () => {
    if (!busy) onClose();
  };

  return (
    <div
      className="overlay"
      onMouseDown={(e) => e.target === e.currentTarget && close()}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          close();
        }
      }}
    >
      <form className="dialog" onSubmit={submit} aria-label="New workspace">
        <h2>New workspace</h2>

        <div className="field">
          <label htmlFor={nameId}>Name</label>
          <input
            id={nameId}
            ref={nameRef}
            value={name}
            spellCheck={false}
            autoComplete="off"
            placeholder="e.g. shop"
            onChange={(e) => {
              setName(e.target.value);
              if (err?.code === "name_taken" || err?.code === "name_invalid") setErr(null);
            }}
          />
          {nameErr && <em className="error">{nameErr}</em>}
        </div>

        <FolderField
          value={folder}
          base={base}
          placeholder={base}
          onChange={(v) => {
            setFolder(v);
            if (err?.code === "cwd_missing") setErr(null);
          }}
          error={err?.code === "cwd_missing" && <em className="error">That folder doesn't exist.</em>}
        />

        {otherErr && <p className="error">Couldn't create the workspace: {otherErr.message}</p>}

        <div className="actions">
          <button type="button" onClick={close} disabled={busy}>
            Cancel
          </button>
          <button type="submit" className="primary" disabled={busy}>
            Create
          </button>
        </div>
      </form>
    </div>
  );
}
