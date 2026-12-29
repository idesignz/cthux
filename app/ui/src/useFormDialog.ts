import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";

/** How long an answer may take before you can hide the dialog that waits for it. */
const HIDE_MS = 15_000;

/** Esc acts when released, or what is left of the press would go to the terminal behind. */
export function useEsc(close: () => void) {
  const escaping = useRef(false);
  return {
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      if (!e.repeat) escaping.current = true;
    },
    onKeyUp: (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !escaping.current) return;
      escaping.current = false;
      close();
    },
  };
}

/** How a dialog that makes something closes, also while it waits for the answer (`busy`). */
export function useFormDialog(busy: boolean, onClose: () => void) {
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!busy) return;
    const timer = setTimeout(() => setLate(true), HIDE_MS);
    return () => {
      clearTimeout(timer);
      setLate(false);
    };
  }, [busy]);

  /** Closed before the answer came. */
  const hidden = useRef(false);
  const canClose = !busy || late;
  const close = () => {
    if (!canClose) return;
    hidden.current = busy;
    onClose();
  };

  const esc = useEsc(close);
  return {
    hidden,
    /** For the button that closes it. */
    closing: { onClick: close, disabled: !canClose, children: busy && late ? "Hide" : "Cancel" },
    /** For the element behind the dialog. */
    overlay: {
      onMouseDown: (e: MouseEvent) => {
        if (e.target === e.currentTarget) close();
      },
      ...esc,
    },
  };
}
