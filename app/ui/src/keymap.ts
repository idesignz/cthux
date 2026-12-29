// Which keys cthux takes for itself and which go to the terminal.
//
// Everything without ⌘ goes to the terminal: Esc, Ctrl-C, ⌥ combinations.
// ⌘ keys cthux binds are app actions; other ⌘ keys are left to the app menu
// ("native"), so ⌘Q, ⌘W, ⌘H and ⌘M keep working.

export type KeyLike = {
  key: string;
  code: string;
  metaKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
};

export type AppAction =
  | "new-session"
  | "toggle-fullsize"
  | "fit-view"
  | "toggle-sidebar"
  | "settings"
  | "next-waiting"
  | "copy"
  | "paste"
  | `workspace-${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9}`;

export type KeyClass = { kind: "app"; action: AppAction } | { kind: "terminal" } | { kind: "native" };

const PLAIN_CMD: Record<string, AppAction> = {
  t: "new-session",
  Enter: "toggle-fullsize",
  "0": "fit-view",
  b: "toggle-sidebar",
  ",": "settings",
  j: "next-waiting",
  c: "copy",
  v: "paste",
};
for (const n of [1, 2, 3, 4, 5, 6, 7, 8, 9] as const) PLAIN_CMD[String(n)] = `workspace-${n}`;

export function classifyKey(e: KeyLike): KeyClass {
  if (e.metaKey && !e.ctrlKey) {
    if (!e.altKey && !e.shiftKey) {
      const action = PLAIN_CMD[e.key.length === 1 ? e.key.toLowerCase() : e.key];
      if (action) return { kind: "app", action };
    }
  }
  if (terminalText(e) !== null) return { kind: "terminal" };
  if (e.metaKey) return { kind: "native" };
  return { kind: "terminal" };
}

/** Ghostty's macOS defaults for line and word movement. */
const MAC_TEXT: Record<string, string> = {
  "meta:ArrowLeft": "\x01",
  "meta:ArrowRight": "\x05",
  "meta:Backspace": "\x15",
  "alt:ArrowLeft": "\x1bb",
  "alt:ArrowRight": "\x1bf",
};

/**
 * The text to send for a terminal key that terminal engines in a browser get
 * wrong on macOS, or null to let the engine encode the key:
 * - ⌥ plus a key that types a character (German ⌥L = @): that character, not
 *   ESC + letter. Dead keys ("Dead") stay with the engine's composition.
 * - Ctrl-V: ^V (ghostty-web leaves it to the browser).
 * - Shift-Tab: CSI Z, the back-tab Claude Code cycles modes with
 *   (ghostty-web sends a plain tab).
 * - Shift+Enter: ESC CR, which Claude Code takes as a newline (like ⌥↩), as
 *   Shift+Enter is in Ghostty; both engines send a plain CR, which submits.
 * - ⌘← ⌘→ ⌘⌫ ⌥← ⌥→: what Ghostty sends for them on macOS.
 */
export function terminalText(e: KeyLike): string | null {
  const mod = e.metaKey && !e.altKey && !e.ctrlKey ? "meta" : e.altKey && !e.metaKey && !e.ctrlKey ? "alt" : null;
  if (mod && !e.shiftKey) {
    const t = MAC_TEXT[`${mod}:${e.key}`];
    if (t) return t;
  }
  if (mod === "alt" && [...e.key].length === 1) return e.key;
  if (e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && e.code === "KeyV") return "\x16";
  const shiftOnly = e.shiftKey && !e.metaKey && !e.altKey && !e.ctrlKey;
  if (e.key === "Tab" && shiftOnly) return "\x1b[Z";
  if (e.key === "Enter" && shiftOnly) return "\x1b\r";
  return null;
}

/**
 * A key event that belongs to an IME or dead-key composition (German ^ and
 * ´, then the vowel): the engine's composition handling owns it, so cthux
 * must not act on it or stop it.
 */
export function isComposingKey(e: { isComposing?: boolean; keyCode?: number }): boolean {
  return e.isComposing === true || e.keyCode === 229;
}

/**
 * A key that can answer a prompt that needs you (Enter, Esc, a digit). Typing,
 * arrows and modifier combinations do not count as seeing it.
 */
export function isAnswerKey(e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey">): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey) return false;
  return e.key === "Enter" || e.key === "Escape" || /^[0-9]$/.test(e.key);
}
