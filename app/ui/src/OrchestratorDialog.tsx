import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { isCreateError, setOrchestrator } from "./bridge";
import { AnswersField, AutoModeHint, InstructionsField, ORCHESTRATOR_HINT, ownInstructions, useOrchestratorText } from "./InstructionsField";
import { toldBy } from "./orchestrator";
import type { SessionInfo } from "./protocol";

interface Props {
  session: SessionInfo;
  sessions: SessionInfo[];
  onClose: () => void;
}

/** Makes a session an orchestrator; on one that is, edits its instructions or stops it. */
export function OrchestratorDialog({ session: s, sessions, onClose }: Props) {
  const noteId = useId();
  const [answers, setAnswers] = useState(s.orchestrator && s.answers);
  const { text, problem } = useOrchestratorText({ id: s.id, answers }, true);
  /** Null: the prefilled ones. */
  const [instructions, setInstructions] = useState(s.instructions);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // It has the keyboard, but no field yet: what was meant for a terminal edits nothing.
  const formRef = useRef<HTMLFormElement>(null);
  useEffect(() => formRef.current?.focus(), []);

  const own = instructions === null || !text ? instructions : ownInstructions(instructions, text.prefilled);
  const changed = answers !== s.answers || (own?.trim() ?? null) !== s.instructions;
  const told = toldBy(sessions, s.id).map((k) => k.name);

  const run = async (change: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await change();
    } catch (e) {
      setBusy(false);
      setError(isCreateError(e) ? e.message : String(e));
      return;
    }
    onClose();
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!s.orchestrator || changed) void run(() => setOrchestrator(s.id, true, answers, own));
  };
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
      <form className="dialog orchestrator-dialog" ref={formRef} tabIndex={-1} onSubmit={submit} aria-label="Orchestrator">
        <h2>{s.orchestrator ? `${s.name} is an orchestrator` : `Make ${s.name} an orchestrator`}</h2>
        <p className="more">{ORCHESTRATOR_HINT}</p>
        <AnswersField
          checked={answers}
          onChange={(on) => {
            setAnswers(on);
            // Those that are no one's own follow the box.
            if (own === null) setInstructions(null);
          }}
        />
        {answers && <AutoModeHint />}
        {text && <InstructionsField {...text} value={instructions ?? text.prefilled} onChange={setInstructions} />}
        {problem && <p className="error">Couldn't read the instructions: {problem}</p>}
        {s.orchestrator && (
          <div className="orchestrator-stop">
            <button type="button" className="danger" disabled={busy} aria-describedby={told.length > 0 ? noteId : undefined} onClick={() => void run(() => setOrchestrator(s.id, false, false))}>
              Stop being orchestrator
            </button>
            {told.length > 0 && (
              <p className="more" id={noteId}>
                Until they restart, {s.name} can still decide for: {told.join(", ")}.
              </p>
            )}
          </div>
        )}
        {error && <p className="error">{error}</p>}
        <div className="actions">
          <button type="button" onClick={close} disabled={busy}>
            Cancel
          </button>
          <button type="submit" className="primary" disabled={busy || (s.orchestrator && !changed)}>
            {s.orchestrator ? "Save" : "Make orchestrator"}
          </button>
        </div>
      </form>
    </div>
  );
}
