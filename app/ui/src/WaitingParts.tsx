// What the list of what waits for you and the bar above a terminal share.
import { useLayoutEffect, useRef, type FocusEvent, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent } from "react";
import { dismissQuestion } from "./bridge";

export const DIM_WORDS = { writing: "still writing", replied: "replied" } as const;

/** A press moves no focus: a terminal in use keeps the keyboard. */
export const keepFocus = (e: MouseEvent) => e.preventDefault();

/** Whether a click came from the keyboard. */
export const byKey = (e: MouseEvent) => e.detail === 0;

/**
 * Keeps the keyboard in a list when the row that has it goes: on to the ✓ of
 * the next row, else of the previous one, else `leave` finds it a place.
 * `buttons`: which of a row's buttons that counts for, as selectors.
 */
export function useRowFocus(buttons: string[], leave: () => void) {
  const section = useRef<HTMLElement>(null);
  /** The row whose button has the focus, and which of `buttons` it is. */
  const focused = useRef<{ key: string; button: string } | null>(null);
  /** The rows of the last render, from top to bottom. */
  const shown = useRef<string[]>([]);

  useLayoutEffect(() => {
    const rows = new Map([...(section.current?.querySelectorAll<HTMLElement>("[data-key]") ?? [])].map((el) => [el.dataset.key!, el]));
    const before = shown.current;
    shown.current = [...rows.keys()];
    const was = focused.current;
    if (!was) return;
    const same = rows.get(was.key)?.querySelector<HTMLElement>(was.button);
    const active = document.activeElement;
    // A button that is taken away leaves the focus on the body, and sends no blur.
    if (active !== document.body) {
      // Something else can also have got it without a blur here.
      if (active !== same) focused.current = null;
      return;
    }
    focused.current = null;
    const at = before.indexOf(was.key);
    const order = [...before.slice(at + 1), ...before.slice(0, at).reverse()];
    const close = order.map((key) => rows.get(key)?.querySelector<HTMLElement>(".wait-close")).find((el) => el);
    // A row that only moved to another group has new buttons.
    const to = same ?? close;
    if (to) to.focus();
    else leave();
  });

  const onFocus = (e: FocusEvent) => {
    const key = e.target.closest<HTMLElement>("[data-key]")?.dataset.key;
    const button = buttons.find((b) => e.target.matches(b));
    focused.current = key === undefined || button === undefined ? null : { key, button };
  };
  const onBlur = (e: FocusEvent) => {
    // When the whole window loses the focus, the button is still the active element.
    if (document.activeElement !== e.target) focused.current = null;
  };
  return { ref: section, onFocus, onBlur };
}

/** One key has the same `code` whatever modifiers are down; not every source of events sends one. */
const keyOf = (e: KeyboardEvent) => e.code || e.key;

/**
 * For a keydown that may move the focus: held down, the key does nothing more,
 * wherever the focus goes. Its repeats would press the next button, or be
 * typed into a terminal.
 */
export function dropRepeats(down: KeyboardEvent) {
  const drop = (e: KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };
  if (down.repeat) return drop(down);
  const held = new AbortController();
  const { signal } = held;
  const isIt = (e: KeyboardEvent) => keyOf(e) === keyOf(down);
  window.addEventListener(
    "keydown",
    (e) => {
      if (!isIt(e)) return;
      if (e.repeat) drop(e);
      // macOS often sends no keyup for a letter pressed with ⌘: this is a new press.
      else held.abort();
    },
    { capture: true, signal },
  );
  window.addEventListener("keyup", (e) => isIt(e) && held.abort(), { capture: true, signal });
  // The keyup goes to another window then. Not in the capture phase, which would also see the blur of every element.
  window.addEventListener("blur", () => held.abort(), { signal });
}

/** A button's `onKeyDown`: one press of it with the keyboard is one click. */
export const pressOnce = (e: ReactKeyboardEvent) => {
  if (e.key === "Enter" || e.key === " ") dropRepeats(e.nativeEvent);
};

/** ✓: closes a question of `session`; `number` null: the one it asked in plain text. */
export function AnsweredButton({ session, number, text }: { session: string; number: number | null; text: string }) {
  return (
    <button
      type="button"
      className="wait-close"
      aria-label={`Answered: ${text}`}
      title="Answered"
      onMouseDown={keepFocus}
      onKeyDown={pressOnce}
      onClick={() => {
        dismissQuestion(session, number).catch((e: unknown) => console.warn("cthux: dismiss_question:", e));
      }}
    >
      ✓
    </button>
  );
}
