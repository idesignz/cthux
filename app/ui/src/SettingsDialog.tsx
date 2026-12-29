import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { Engine } from "./engine";
import { LinearSetting } from "./LinearSetting";
import { MAX_GRID_PER_ROW, MAX_PER_ROW } from "./perRow";
import type { BriefSettings, BriefWriter, UpdateState } from "./protocol";

/** What each brief writer does with the texts, and what it costs. */
const WRITER_HINTS: Record<BriefWriter, string> = {
  apple: "Written on this Mac by Apple Intelligence, free.",
  claude: "Claude Haiku also sums up what's done and next. Issue texts, prompts and reports go to Anthropic, about $0.0015 per brief.",
};
/** A check that was asked for shows at least this long: most are over before anybody sees them. */
const CHECK_SHOWN_MS = 700;
const CONTROLS = "select, input, button:not(:disabled), a";

interface Props {
  /** Infinity: all. */
  perRow: number;
  onPerRow: (n: number) => void;
  /** Terminals side by side in the grid. */
  gridPerRow: number;
  onGridPerRow: (n: number) => void;
  engine: Engine;
  onEngine: (e: Engine) => void;
  /** Null until rlyehd has answered. */
  settings: BriefSettings | null;
  onWriter: (w: BriefWriter) => void;
  /** The Linear key has changed. */
  onLinear: () => void;
  /** Null until the app has said. */
  update: UpdateState | null;
  onCheck: () => void;
  onUpdate: () => void;
  onClose: () => void;
}

function checkText({ check, available }: UpdateState): string {
  // What is known stays known, also after a check that failed.
  if (available) return `${available.version} is available.`;
  if (check.state === "failed") return `Couldn't check: ${check.why}`;
  return check.state === "done" ? "cthux is up to date." : "";
}

function Version({ update, onCheck, onUpdate }: { update: UpdateState; onCheck: () => void; onUpdate: () => void }) {
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    if (!asked) return;
    const timer = setTimeout(() => setAsked(false), CHECK_SHOWN_MS);
    return () => clearTimeout(timer);
  }, [asked]);
  const checking = asked || update.check.state === "checking";
  const offered = update.available !== null && !checking;
  const check = () => {
    if (checking) return;
    setAsked(true);
    onCheck();
  };
  return (
    <div className="setting">
      <span>Version {update.current}</span>
      {update.supported ? (
        <>
          <button type="button" className="setting-button" aria-disabled={checking} onClick={offered ? onUpdate : check}>
            {checking && <span className="spinner" aria-hidden="true" />}
            {offered ? "Update…" : "Check for updates"}
          </button>
          <p className="hint" role="status">
            {checking ? "Checking…" : checkText(update)}
          </p>
        </>
      ) : (
        <p className="hint">This build doesn't update itself.</p>
      )}
    </div>
  );
}

/** What can be set, each change at once. */
export function SettingsDialog({ perRow, onPerRow, gridPerRow, onGridPerRow, engine, onEngine, settings, onWriter, onLinear, update, onCheck, onUpdate, onClose }: Props) {
  const titleId = useId();
  const perRowId = useId();
  const gridPerRowId = useId();
  const firstRef = useRef<HTMLSelectElement>(null);
  useEffect(() => firstRef.current?.focus(), []);

  // Esc acts when released, or what is left of the press would go to the terminal behind.
  const escaping = useRef(false);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      if (!e.repeat) escaping.current = true;
    }
    if (e.key === "Tab") {
      // WebKit's own passes over buttons and leaves the dialog.
      e.preventDefault();
      const all = [...e.currentTarget.querySelectorAll<HTMLElement>(CONTROLS)];
      const at = all.findIndex((c) => c === e.target);
      all[e.shiftKey ? (at <= 0 ? all.length : at) - 1 : (at + 1) % all.length]?.focus();
    }
  };

  const appleProblem = settings?.apple_problem || null;
  // Until rlyehd has answered, whether Apple's model can be used isn't known.
  const appleHint = settings && (appleProblem ?? WRITER_HINTS.apple);
  return (
    <div
      className="overlay"
      onMouseDown={(e) => {
        // The focus stays on a control, so the keys go on working. The list opens by its press.
        if (!(e.target instanceof HTMLSelectElement || e.target instanceof HTMLInputElement)) e.preventDefault();
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={onKeyDown}
      onKeyUp={(e) => {
        if (e.key === "Escape" && escaping.current) onClose();
      }}
    >
      <div className="dialog settings" role="dialog" aria-modal="true" aria-labelledby={titleId}>
        <h2 id={titleId}>Settings</h2>

        <div className="setting">
          <label htmlFor={perRowId}>Children per row</label>
          <select
            id={perRowId}
            ref={firstRef}
            value={perRow === Infinity ? "all" : String(perRow)}
            onChange={(e) => onPerRow(e.target.value === "all" ? Infinity : Number(e.target.value))}
          >
            {Array.from({ length: MAX_PER_ROW }, (_, i) => (
              <option key={i} value={i + 1}>
                {i + 1}
              </option>
            ))}
            <option value="all">All</option>
          </select>
          <p className="hint">In arranged workspaces, further children start a new line.</p>
        </div>

        <div className="setting">
          <label htmlFor={gridPerRowId}>Terminals per row</label>
          <select id={gridPerRowId} value={gridPerRow} onChange={(e) => onGridPerRow(Number(e.target.value))}>
            {Array.from({ length: MAX_GRID_PER_ROW }, (_, i) => (
              <option key={i} value={i + 1}>
                {i + 1}
              </option>
            ))}
          </select>
          <p className="hint">In the grid, which shows every terminal of a workspace.</p>
        </div>

        <div className="setting">
          <span>Terminal</span>
          <div className="segmented small" role="radiogroup" aria-label="Terminal engine">
            {(["ghostty", "xterm"] as const).map((e) => (
              <button key={e} type="button" role="radio" aria-checked={engine === e} className={engine === e ? "on" : ""} onClick={() => onEngine(e)}>
                {e === "ghostty" ? "ghostty" : "xterm.js"}
              </button>
            ))}
          </div>
          <p className="hint">Changing it reloads the window. Your sessions keep running.</p>
        </div>

        <div className="setting">
          <span>Briefs</span>
          <div className="segmented small" role="radiogroup" aria-label="Brief writer">
            {(["apple", "claude"] as const).map((w) => (
              <button
                key={w}
                type="button"
                role="radio"
                aria-checked={settings?.writer === w}
                className={settings?.writer === w ? "on" : ""}
                disabled={w === "apple" && appleProblem !== null}
                onClick={() => settings?.writer !== w && onWriter(w)}
              >
                {w === "apple" ? "Apple" : "Claude"}
              </button>
            ))}
          </div>
          {appleHint && (
            <p className="hint">
              <b>Apple:</b> {appleHint}
            </p>
          )}
          <p className="hint">
            <b>Claude:</b> {WRITER_HINTS.claude}
          </p>
        </div>

        <LinearSetting onChanged={onLinear} />

        {update && <Version update={update} onCheck={onCheck} onUpdate={onUpdate} />}

        <div className="actions">
          <a className="stress-link" href="#stress" title="Load check for the two terminal engines">
            Stress test
          </a>
          <button type="button" className="primary" onClick={onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
