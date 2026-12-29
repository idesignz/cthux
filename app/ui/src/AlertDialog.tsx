import { useEffect, useId, useRef, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";

/** What acts on the dialog: Return and Space on the button with the focus. */
const KEYS = new Set(["Enter", " ", "Escape"]);

/** One of several ways on. `disabled`: why it's off, shown beside it. */
export interface Choice {
  label: string;
  onClick: () => void;
  disabled?: string;
}

interface Props {
  title: ReactNode;
  children?: ReactNode;
  /** The button that does nothing: it has the focus, unless `first` says otherwise. */
  close: string;
  other?: { label: string; onClick: () => void; danger?: boolean };
  /** Several ways on, one per line, before `close`. */
  others?: Choice[];
  /** Which of `others` has the focus and the primary look, instead of `close`. */
  first?: number;
  /** While what `other` or one of `others` does is under way, no button works. */
  busy?: boolean;
  /** Keys pressed this soon after it opens are ignored. */
  unreadMs?: number;
  /** Whether a click on `close`, or beside the dialog, counts. */
  heed?: (e: MouseEvent) => boolean;
  onClose: () => void;
}

/** A question or a notice over everything else, safe to meet while typing. */
export function AlertDialog({ title, children, close, other, others, first, busy = false, unreadMs = 0, heed = () => true, onClose: closeIt }: Props) {
  const onClose = () => {
    if (!busy) closeIt();
  };
  const textId = useId();
  const firstRef = useRef<HTMLButtonElement>(null);

  // On the button that does nothing, unless the caller chose another one: a
  // Return that wasn't meant for the dialog does nothing either way. Another
  // dialog open behind this one gets the focus back; a terminal takes it itself.
  useEffect(() => {
    const before = document.activeElement;
    firstRef.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.closest(".overlay")) before.focus();
    };
  }, []);

  // A key acts when it is released, and only if it was pressed here: closing
  // the dialog gives the focus back to a terminal, and what is left of a
  // press would go there. A held Return could answer a question.
  const openedAt = useRef(performance.now());
  const pressed = useRef<string | null>(null);
  const onKeyDown = (e: KeyboardEvent) => {
    const ours = KEYS.has(e.key) && !e.metaKey;
    if (ours) e.preventDefault();
    if (e.key === "Tab") {
      // WebKit's own passes over buttons and leaves the dialog.
      e.preventDefault();
      const buttons = [...e.currentTarget.querySelectorAll("button")];
      const at = buttons.findIndex((b) => b === e.target);
      // From none of them, forward to the first and back to the last.
      const next = e.shiftKey ? (at <= 0 ? buttons.length : at) - 1 : (at + 1) % buttons.length;
      buttons[next]?.focus();
    }
    if (e.repeat) return;
    pressed.current = ours && performance.now() - openedAt.current >= unreadMs ? e.key : null;
  };
  const onKeyUp = (e: KeyboardEvent) => {
    if (e.key !== pressed.current) return;
    if (e.key === "Escape") onClose();
    else if (e.target instanceof HTMLButtonElement) e.target.click();
  };

  return (
    <div
      className="overlay"
      onMouseDown={(e) => {
        // The focus stays on the button, so the keys go on working.
        e.preventDefault();
        if (e.target === e.currentTarget && heed(e)) onClose();
      }}
      onKeyDown={onKeyDown}
      onKeyUp={onKeyUp}
    >
      <div className="dialog start-dialog" role="dialog" aria-modal="true" aria-labelledby={textId}>
        <p id={textId}>{title}</p>
        {children}
        <div className={others ? "actions choices" : "actions"}>
          {others?.map(({ label, onClick, disabled }, i) => (
            <div className="choice" key={label}>
              <button
                type="button"
                ref={i === first ? firstRef : undefined}
                className={i === first ? "primary" : undefined}
                aria-disabled={busy || disabled !== undefined}
                aria-describedby={disabled !== undefined ? `${textId}-${i}` : undefined}
                onClick={() => !busy && disabled === undefined && onClick()}
              >
                {label}
              </button>
              {disabled !== undefined && <span id={`${textId}-${i}`}>{disabled}</span>}
            </div>
          ))}
          <button
            type="button"
            ref={first === undefined ? firstRef : undefined}
            className={first === undefined ? "primary" : undefined}
            aria-disabled={busy}
            onClick={(e) => heed(e) && onClose()}
          >
            {close}
          </button>
          {other && (
            <button type="button" className={other.danger ? "danger" : undefined} aria-disabled={busy} onClick={() => !busy && other.onClick()}>
              {other.label}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
