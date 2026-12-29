import { useId, useRef, useState, type ReactNode } from "react";
import { completePath, homeDir, pickFolder, type PathCompletion } from "./bridge";
import { onTab, resolveFolder } from "./completion";

interface Props {
  value: string;
  onChange: (v: string) => void;
  /** Where a relative value starts; never empty. */
  base: string;
  placeholder?: string;
  error?: ReactNode;
}

/** The last path segment of a candidate, as the list shows it ("/a/b/" → "b/"). */
const leaf = (p: string) => p.slice(p.slice(0, -1).lastIndexOf("/") + 1);

/**
 * A folder input: Tab completes like a shell (candidates below while there
 * are several), "Choose…" opens the native folder picker.
 */
export function FolderField({ value, onChange, base, placeholder, error }: Props) {
  const id = useId();
  const [candidates, setCandidates] = useState<string[]>([]);
  const inputRef = useRef<HTMLInputElement>(null);
  const chooseRef = useRef<HTMLButtonElement>(null);
  const valueRef = useRef(value);
  valueRef.current = value;
  /** Bumped by every edit, so a completion for older text is dropped. */
  const seq = useRef(0);

  const set = (v: string) => {
    seq.current++;
    setCandidates([]);
    onChange(v);
  };

  async function complete() {
    const my = ++seq.current;
    const input = value;
    const showing = candidates.length > 0;
    let r: PathCompletion;
    try {
      r = await completePath(input, base);
    } catch (e) {
      console.warn("cthux: complete_path:", e);
      r = { completions: [], common_prefix: input };
    }
    if (my !== seq.current || valueRef.current !== input) return;
    const next = onTab(input, r);
    if (next.value !== input) onChange(next.value);
    setCandidates(next.candidates);
    // Nothing to complete: Tab moves on, as it would without completion,
    // unless the focus has moved on already.
    if (r.completions.length === 0 && !showing && document.activeElement === inputRef.current) chooseRef.current?.focus();
  }

  async function choose() {
    const home = await homeDir().catch(() => undefined);
    // The picker only takes an absolute folder (a `~` it can't expand: none).
    const start = resolveFolder(value, base, home);
    const dir = await pickFolder(start.startsWith("/") ? start : undefined).catch((e) => {
      console.warn("cthux: folder picker:", e);
      return null;
    });
    if (dir) set(dir);
  }

  return (
    <div
      className="field"
      onKeyDown={(e) => {
        // Escape closes the candidates first, the dialog only after that.
        if (e.key !== "Escape" || candidates.length === 0) return;
        e.preventDefault();
        e.stopPropagation();
        seq.current++;
        setCandidates([]);
      }}
    >
      <label htmlFor={id}>Folder</label>
      <div className="folder-row">
        <input
          id={id}
          ref={inputRef}
          value={value}
          placeholder={placeholder}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          autoComplete="off"
          onChange={(e) => set(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Tab" || e.shiftKey || e.metaKey || e.altKey || e.ctrlKey) return;
            e.preventDefault();
            void complete();
          }}
        />
        <button type="button" ref={chooseRef} className="choose" onClick={() => void choose()}>
          Choose…
        </button>
      </div>
      {candidates.length > 0 && (
        <ul className="folder-candidates" role="listbox" aria-label="Folders">
          {candidates.map((c) => (
            <li
              key={c}
              role="option"
              aria-selected={false}
              title={c}
              // Keep the focus in the input.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                set(c);
                inputRef.current?.focus();
              }}
            >
              {leaf(c)}
            </li>
          ))}
        </ul>
      )}
      {error}
    </div>
  );
}
