import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { createSession, isCreateError } from "./bridge";
import { resolveFolder } from "./completion";
import { FolderField } from "./FolderField";
import { AnswersField, AutoModeHint, InstructionsField, ORCHESTRATOR_HINT, ownInstructions, useOrchestratorText } from "./InstructionsField";
import { validateName } from "./names";
import { orchestratorBelow } from "./orchestrator";
import { runningAgent, type Agent, type CreateError, type Pos, type SessionInfo } from "./protocol";
import { useFormDialog } from "./useFormDialog";

interface Props {
  /** The session the new one is dragged out of; null for a root. */
  parent: SessionInfo | null;
  sessions: SessionInfo[];
  workspace: string;
  /** Where the card goes, in canvas pixels; null to create it without a position (arranged workspace). */
  position: Pos | null;
  /** The folder it starts in unless changed; relative input starts here too. */
  folder: string;
  onClose: () => void;
  /** Not called once the dialog is hidden: you may be busy elsewhere, and the session comes as an event. */
  onCreated: (s: SessionInfo) => void;
  /** It failed after the dialog was hidden. */
  onLateError: (name: string, why: string) => void;
}

export function NewSessionDialog({ parent, sessions, workspace, position, folder: base, onClose, onCreated, onLateError }: Props) {
  const nameId = useId();
  const [name, setName] = useState("");
  const [agent, setAgent] = useState<Agent>(parent ? runningAgent(parent) : "claude");
  const [ticked, setTicked] = useState(false);
  const [answers, setAnswers] = useState(false);
  /** As edited; null: the prefilled ones. */
  const [instructions, setInstructions] = useState<string | null>(null);
  const [folder, setFolder] = useState(base);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<CreateError | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const { hidden, closing, overlay } = useFormDialog(busy, onClose);

  useEffect(() => nameRef.current?.focus(), []);

  const lead = parent && orchestratorBelow(sessions, parent);
  const orchestrator = ticked && agent === "claude";
  const { text, problem } = useOrchestratorText({ parent: parent?.id, answers }, orchestrator);
  const own = text && instructions !== null ? ownInstructions(instructions, text.prefilled) : null;

  const nameError = validateName(name);
  const showNameError = (tried || name.length > 0) && nameError !== null;

  async function submit(e: FormEvent) {
    e.preventDefault();
    setTried(true);
    if (nameError || busy) return;
    setBusy(true);
    setErr(null);
    try {
      const s = await createSession(name, agent, resolveFolder(folder, base), {
        workspace,
        parent: parent?.id,
        ...(position && { x: Math.round(position.x), y: Math.round(position.y) }),
        ...(orchestrator && { orchestrator, answers, instructions: own }),
      });
      if (!hidden.current) onCreated(s);
    } catch (x) {
      const e: CreateError = isCreateError(x) ? x : { code: "spawn_failed", message: String(x), suggestion: null };
      if (hidden.current) onLateError(name.trim(), e.message);
      else setErr(e);
    } finally {
      setBusy(false);
    }
  }

  const fieldErr = (code: CreateError["code"]) => (err?.code === code ? err : null);
  const taken = fieldErr("name_taken");
  const otherErr = err && !["name_taken", "name_invalid", "cwd_missing"].includes(err.code) ? err : null;

  return (
    <div className="overlay" {...overlay}>
      {/* It can have the focus: a click on its text must not give the keyboard to what is behind it. */}
      <form className="dialog wide" tabIndex={-1} onSubmit={submit} aria-label="New session">
        <h2>{parent ? `New session from ${parent.name}` : "New session"}</h2>

        <div className="field">
          <label htmlFor={nameId}>Name</label>
          <input
            id={nameId}
            ref={nameRef}
            value={name}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            autoComplete="off"
            placeholder="e.g. issue-42"
            onChange={(e) => {
              setName(e.target.value);
              if (err?.code === "name_taken" || err?.code === "name_invalid") setErr(null);
            }}
          />
          {showNameError && <em className="error">{nameError}</em>}
          {!showNameError && fieldErr("name_invalid") && <em className="error">{err!.message}</em>}
          {taken && (
            <em className="error">
              That name is taken.{" "}
              {taken.suggestion && (
                <button
                  type="button"
                  className="link"
                  onClick={() => {
                    setName(taken.suggestion!);
                    setErr(null);
                    nameRef.current?.focus();
                  }}
                >
                  Use {taken.suggestion}
                </button>
              )}
            </em>
          )}
        </div>

        <div className="field">
          <span>Agent</span>
          <div className="segmented" role="radiogroup" aria-label="Agent">
            {(["claude", "shell"] as const).map((a) => (
              <button
                key={a}
                type="button"
                role="radio"
                aria-checked={agent === a}
                className={agent === a ? "on" : ""}
                onClick={() => setAgent(a)}
              >
                {a === "claude" ? "Claude" : "Shell"}
              </button>
            ))}
          </div>
        </div>

        {agent === "claude" && (
          <div className="orchestrator-choice">
            <label>
              <input type="checkbox" checked={ticked} onChange={(e) => setTicked(e.target.checked)} />
              Orchestrator
            </label>
            <p className="more">{ORCHESTRATOR_HINT}</p>
            {lead && <p>{lead.name} {lead.answers ? "decides for it" : "coordinates it"}</p>}
          </div>
        )}
        {orchestrator && (
          <AnswersField
            checked={answers}
            onChange={(on) => {
              setAnswers(on);
              // Those that are no one's own follow the box.
              if (own === null) setInstructions(null);
            }}
          />
        )}
        {orchestrator && answers && <AutoModeHint />}
        {orchestrator && text && <InstructionsField {...text} value={instructions ?? text.prefilled} onChange={setInstructions} />}
        {orchestrator && problem && <p className="error">Couldn't read the instructions: {problem}. The usual ones apply.</p>}

        <FolderField
          value={folder}
          base={base}
          onChange={(v) => {
            setFolder(v);
            if (err?.code === "cwd_missing") setErr(null);
          }}
          error={fieldErr("cwd_missing") && <em className="error">That folder doesn't exist.</em>}
        />

        {otherErr && <p className="error">Couldn't start the session: {otherErr.message}</p>}

        <div className="actions">
          <button type="button" {...closing} />
          <button type="submit" className="primary" disabled={busy}>
            {busy ? "Starting…" : "Create"}
          </button>
        </div>
      </form>
    </div>
  );
}
