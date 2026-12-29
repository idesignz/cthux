import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { createWorkspace, isCreateError } from "./bridge";
import { resolveFolder } from "./completion";
import { FolderField } from "./FolderField";
import type { CreateError, WorkspaceInfo } from "./protocol";
import { useFormDialog } from "./useFormDialog";

interface Props {
  /** Where a relative folder starts (the home folder); never empty. */
  base: string;
  onClose: () => void;
  /** Not called once the dialog is hidden: you may be busy elsewhere, and the workspace comes as an event. */
  onCreated: (w: WorkspaceInfo) => void;
  /** It failed after the dialog was hidden. */
  onLateError: (name: string, why: string) => void;
}

/** A new workspace: a name and the folder its sessions start in. */
export function WorkspaceDialog({ base, onClose, onCreated, onLateError }: Props) {
  const nameId = useId();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<CreateError | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const { hidden, closing, overlay } = useFormDialog(busy, onClose);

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
      const w = await createWorkspace(name.trim(), resolveFolder(folder, base));
      if (!hidden.current) onCreated(w);
    } catch (x) {
      const e: CreateError = isCreateError(x) ? x : { code: "spawn_failed", message: String(x), suggestion: null };
      if (hidden.current) onLateError(name.trim(), e.message);
      else setErr(e);
    } finally {
      setBusy(false);
    }
  }

  const nameErr =
    err?.code === "name_taken" ? "A workspace with that name exists." : err?.code === "name_invalid" ? err.message : null;
  const otherErr = err && !["name_taken", "name_invalid", "cwd_missing"].includes(err.code) ? err : null;

  return (
    <div className="overlay" {...overlay}>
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
          <button type="button" {...closing} />
          <button type="submit" className="primary" disabled={busy}>
            Create
          </button>
        </div>
      </form>
    </div>
  );
}
