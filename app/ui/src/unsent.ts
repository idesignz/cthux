// Whether a session's prompt may hold text the user typed and didn't send,
// as far as the app saw the keys. State is per session and outlives a
// terminal being closed and opened again; `forgetSession` ends it.

const ESC = "\x1b";
const BRACKETED_PASTE = `${ESC}[200~`;
const PASTE_END = `${ESC}[201~`;
/** ⇧↩ and ⌥↩: a line break. */
const LINE_BREAK = `${ESC}\r`;
/** How much of what was typed last is kept, in characters. */
const TAIL = 200;

/** Return sends nothing while it picks a file from Claude's `@` menu, or after a `\`, which makes it a line break. */
function returnSends(tail: string): boolean {
  const word = /\S*$/.exec(tail)![0];
  return !word.startsWith("@") && !word.endsWith("\\");
}

/** Whether the prompt holds unsent text after `data` was typed or pasted into it, behind `tail`. */
export function afterInput(unsent: boolean, data: string, tail = ""): boolean {
  if (data === "") return unsent;
  if (data === "\r") return unsent && !returnSends(tail);
  // ^C and ^U clear.
  if (data === "\x03" || data === "\x15") return false;
  if (data.startsWith(BRACKETED_PASTE)) return true;
  // Escape sequences (arrows, mouse reports, which do arrive here) and
  // Backspace may move or delete but add nothing. An arrow that recalls text
  // is a key, not data: `markRecalled`.
  if (data.startsWith(ESC) || data === "\x7f") return unsent;
  return true;
}

/** The end of what was typed, `data` being the latest. A cursor moved elsewhere isn't followed. */
function tailAfter(tail: string, data: string): string {
  // A picked file and a line break end the word as well.
  if (data === "\r" || data === "\x03" || data === "\x15") return "";
  if (data === "\x7f") return tail.replace(/.$/su, "");
  if (data === LINE_BREAK) return `${tail}\n`;
  if (data.startsWith(BRACKETED_PASTE)) data = data.slice(BRACKETED_PASTE.length).replace(PASTE_END, "");
  else if (data.startsWith(ESC)) return tail;
  return (tail + data).slice(-TAIL);
}

const unsent = new Map<string, boolean>();

const UNSENT_KEY = "cthux.unsent";
let storage: Pick<Storage, "getItem" | "setItem"> | null = null;

/**
 * Keeps in `to` which sessions have unsent text, each with its `run`, and
 * takes up what is there: the text outlives the app.
 */
export function rememberIn(to: typeof storage): void {
  storage = to;
  let saved: unknown;
  try {
    saved = JSON.parse(to?.getItem(UNSENT_KEY) ?? "{}");
  } catch {
    return;
  }
  if (typeof saved !== "object" || saved === null || Array.isArray(saved)) return;
  for (const [id, run] of Object.entries(saved)) {
    if (typeof run !== "number") continue;
    unsent.set(id, true);
    runs.set(id, run);
  }
}

function save(): void {
  storage?.setItem(UNSENT_KEY, JSON.stringify(Object.fromEntries([...unsent.keys()].map((id) => [id, runs.get(id) ?? 0]))));
}

/** These are all sessions there are: the others ended while the app was closed. */
export function keepSessions(ids: string[]): void {
  for (const id of [...unsent.keys()]) if (!ids.includes(id)) forgetSession(id);
}

type Tell = (id: string, unsent: boolean) => Promise<void>;
let tell: Tell | null = null;
let told = Promise.resolve();

/** How rlyehd is told of unsent text, which it can't see itself. */
export const onUnsent = (to: Tell | null): void => void (tell = to);

/**
 * Tells rlyehd whether session `id` has unsent text: what is true when the
 * calls before are through, as two at once could arrive in the wrong order.
 */
export function tellUnsent(id: string): void {
  told = told.then(() => tell?.(id, hasUnsent(id))).catch((e) => console.warn("cthux: set_unsent:", e));
}

function setUnsent(id: string, now: boolean): void {
  if (now === hasUnsent(id)) return;
  if (now) unsent.set(id, true);
  else unsent.delete(id);
  save();
  tellUnsent(id);
}

/** What was typed last into each session's prompt, for `returnSends`. */
const tails = new Map<string, string>();

/** What the user typed or pasted into session `id`; never the terminal's own answers or mouse reports. */
export function markInput(id: string, data: string): void {
  const tail = tails.get(id) ?? "";
  setUnsent(id, afterInput(hasUnsent(id), data, tail));
  tails.set(id, tailAfter(tail, data));
}

export const hasUnsent = (id: string): boolean => unsent.get(id) ?? false;

/** A key that brings text into Claude's empty prompt (↑ and ↓ the history, → a suggestion). */
export const markRecalled = (id: string): void => setUnsent(id, true);

/** The prompt is known to be empty: an issue was typed in by the app. */
export function clearUnsent(id: string): void {
  setUnsent(id, false);
  tails.delete(id);
}

/** How often each session was restarted, as far as it is known. */
const runs = new Map<string, number>();

/** News of session `id`, which has been restarted `run` times: a restart, whoever asked for it, empties the prompt. */
export function noteRun(id: string, run: number): void {
  if (run > (runs.get(id) ?? run)) clearUnsent(id);
  runs.set(id, run);
  if (hasUnsent(id)) save();
}

const pending = new Map<string, number>();

/** Sessions an issue is being dropped on, until rlyehd answers. Every `begin` needs its `end`. */
export const dropPending = {
  begin: (id: string): void => void pending.set(id, (pending.get(id) ?? 0) + 1),
  end(id: string): void {
    const n = (pending.get(id) ?? 0) - 1;
    if (n > 0) pending.set(id, n);
    else pending.delete(id);
  },
  has: (id: string): boolean => pending.has(id),
};

/** The session ended: forget what is kept about it. */
export function forgetSession(id: string): void {
  if (unsent.delete(id)) save();
  tails.delete(id);
  runs.delete(id);
  pending.delete(id);
}
