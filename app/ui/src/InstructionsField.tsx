import { useEffect, useId, useRef, useState } from "react";
import { clipboardWrite, isCreateError, orchestratorText } from "./bridge";
import type { OrchestratorText } from "./protocol";

/** What being one means, for the dialogs that make one. */
export const ORCHESTRATOR_HINT = "Merges and coordinates the sessions below it.";

interface AnswersProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
}

/** Whether an orchestrator also decides for the sessions below it. */
export function AnswersField({ checked, onChange }: AnswersProps) {
  return (
    <div className="orchestrator-choice">
      <label>
        <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
        Answers its sessions' questions
      </label>
      <p className="more">Off: they ask you, each in its own terminal. On: it decides for them on design, branch, commits, pushes and pull requests.</p>
    </div>
  );
}

/** It has to be the user's own word: cthux only shows and copies it. */
const AUTO_MODE_SENTENCE = "Decide for your child sessions on design, commits and pushes, and answer them.";

/** What an orchestrator that decides needs from the user in Claude Code's auto mode. */
export function AutoModeHint() {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <div className="auto-mode">
      <p className="more">
        In auto mode, Claude Code can block its answers to its child sessions, because what cthux tells it doesn't count as your permission. Type this once in its terminal:
      </p>
      <div className="auto-mode-sentence">
        <p className="fixed-text">{AUTO_MODE_SENTENCE}</p>
        <button
          type="button"
          className="link"
          onClick={() => {
            clipboardWrite(AUTO_MODE_SENTENCE);
            setCopied(true);
          }}
        >
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
    </div>
  );
}

/** The instructions to save: null for the prefilled ones, also when the field was emptied. */
export function ownInstructions(value: string, prefilled: string): string | null {
  const text = value.trim();
  return text === "" || text === prefilled.trim() ? null : value;
}

/**
 * What an orchestrator is told, read once it is `wanted`, and again when `answers` changes: until then the last text
 * stays. `problem`: why it can't be read.
 */
export function useOrchestratorText({ parent, id, answers }: { parent?: string; id?: string; answers: boolean }, wanted: boolean) {
  const [read, setRead] = useState<{ answers: boolean; text: OrchestratorText } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const missing = wanted && read?.answers !== answers;
  useEffect(() => {
    setProblem(null);
    if (!missing) return;
    let gone = false;
    orchestratorText(id === undefined ? { parent, answers } : { id, answers }).then(
      (text) => gone || setRead({ answers, text }),
      (e: unknown) => gone || setProblem(isCreateError(e) ? e.message : String(e)),
    );
    return () => void (gone = true);
  }, [missing, parent, id, answers]);
  return { text: read?.text ?? null, problem };
}

interface Props {
  /** cthux's own part, which it keeps current. */
  fixed: string;
  prefilled: string;
  value: string;
  onChange: (value: string) => void;
}

/** The two parts of what an orchestrator is told: cthux's own, and the instructions, which can be edited. */
export function InstructionsField({ fixed, prefilled, value, onChange }: Props) {
  const id = useId();
  const textRef = useRef<HTMLTextAreaElement>(null);
  return (
    <>
      <div className="field">
        <span>What cthux tells it</span>
        <p className="fixed-text">{fixed}</p>
      </div>
      <div className="field">
        <div className="field-head">
          <label htmlFor={id}>Instructions</label>
          {value !== prefilled && (
            <button
              type="button"
              className="link"
              onClick={() => {
                onChange(prefilled);
                // The button goes, and the keyboard with it.
                textRef.current?.focus();
              }}
            >
              Reset
            </button>
          )}
        </div>
        <textarea id={id} ref={textRef} rows={8} value={value} onChange={(e) => onChange(e.target.value)} />
      </div>
    </>
  );
}
