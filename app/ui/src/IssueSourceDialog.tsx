import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from "react";
import { isCreateError, listLinearTeams, setIssueSource } from "./bridge";
import { sourceOf } from "./issues";
import type { IssueProblem, IssueSource, LinearTeams, WorkspaceInfo } from "./protocol";
import { useFormDialog } from "./useFormDialog";

interface Props {
  workspace: WorkspaceInfo;
  /** How many of its sessions have an issue. */
  linked: number;
  onSettings: () => void;
  onClose: () => void;
}

function whyNoTeams(p: IssueProblem): string {
  switch (p) {
    case "signed_out":
      return "Connect Linear in the settings first.";
    case "key_refused":
      return "Linear doesn't accept the key any more. Enter a new one in Settings.";
    case "key_denied":
      return "macOS didn't give cthux the Linear key.";
    default:
      return "Linear didn't answer. Try again in a moment.";
  }
}

/** Where a workspace's issues come from. */
export function IssueSourceDialog({ workspace, linked, onSettings, onClose }: Props) {
  const now = sourceOf(workspace);
  const teamId = useId();
  const [tracker, setTracker] = useState(now.tracker);
  const [team, setTeam] = useState(now.tracker === "linear" ? now.team.id : "");
  /** Null: not read yet. */
  const [list, setList] = useState<LinearTeams | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const { closing, overlay } = useFormDialog(busy, onClose);
  const firstRef = useRef<HTMLInputElement>(null);
  useEffect(() => firstRef.current?.focus(), []);

  const asked = useRef(false);
  const load = useCallback(() => {
    if (asked.current) return;
    asked.current = true;
    listLinearTeams()
      .catch((): LinearTeams => ({ teams: [], problem: "failed" }))
      .then((l) => {
        setList(l);
        if (l.teams.length === 1) setTeam((t) => t || l.teams[0]!.id);
      });
  }, []);
  useEffect(() => {
    if (tracker === "linear") load();
  }, [tracker, load]);

  const chosen = list?.teams.find((t) => t.id === team);
  const source: IssueSource | null = tracker === "github" ? { tracker } : chosen ? { tracker, team: chosen } : null;
  // As the service has it: the issues of a team with a new key have new names.
  const teamOf = (s: IssueSource) => (s.tracker === "linear" ? `${s.team.id} ${s.team.key}` : "");
  const changes = source !== null && teamOf(source) !== teamOf(now);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy || !source) return;
    setBusy(true);
    setErr(null);
    try {
      await setIssueSource(workspace.id, source);
      onClose();
    } catch (x) {
      setErr(isCreateError(x) ? x.message : String(x));
    } finally {
      setBusy(false);
    }
  }

  const problem = tracker === "linear" ? list?.problem : null;
  return (
    <div className="overlay" {...overlay}>
      <form className="dialog issue-source" onSubmit={submit} aria-label={`Issues of ${workspace.name}`}>
        <h2>Issues of {workspace.name}</h2>
        <label className="choice">
          <input ref={now.tracker === "github" ? firstRef : undefined} type="radio" name="tracker" checked={tracker === "github"} onChange={() => setTracker("github")} />
          GitHub, by the folder's repository
        </label>
        <label className="choice">
          <input ref={now.tracker === "linear" ? firstRef : undefined} type="radio" name="tracker" checked={tracker === "linear"} onChange={() => setTracker("linear")} />
          Linear
        </label>
        {tracker === "linear" && !problem && (
          <div className="setting">
            <label htmlFor={teamId}>Team</label>
            <select id={teamId} value={chosen ? team : ""} disabled={list === null} onChange={(e) => setTeam(e.target.value)}>
              <option value="" disabled>
                {list === null ? "Loading…" : "Choose a team"}
              </option>
              {list?.teams.map((t) => (
                <option key={t.id} value={t.id}>
                  {`${t.key} · ${t.name}`}
                </option>
              ))}
            </select>
          </div>
        )}
        {problem && (
          <p className="hint" role="status">
            {whyNoTeams(problem)}
          </p>
        )}
        {(problem === "signed_out" || problem === "key_refused") && (
          <button type="button" className="issues-way" onClick={onSettings}>
            Open settings
          </button>
        )}
        {changes && linked > 0 && (
          <p className="hint">
            {linked === 1 ? "1 session loses the link to its issue. It keeps running." : `${linked} sessions lose the link to their issue. They keep running.`}
          </p>
        )}
        {err && <p className="error">Couldn't save it: {err}</p>}
        <div className="actions">
          <button type="button" {...closing} />
          <button type="submit" className="primary" disabled={busy || !source}>
            Save
          </button>
        </div>
      </form>
    </div>
  );
}
