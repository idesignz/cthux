// Finds the web address under a click in the terminal's text. ghostty-web
// marks the cells a program declared as a link (OSC 8) but can't say where
// it points, so the address has to be on screen.

export interface Row {
  /** One UTF-16 unit per cell, blanks as spaces, as wide as the terminal. */
  text: string;
  /** Whether the program marked cell `x` as (part of) a link. */
  linked(x: number): boolean;
  /** Whether the terminal is known to have wrapped the row above into this one. */
  wrapped: boolean;
}

const ADDRESS = /https?:\/\/[^\s"'`<>{}|\\^─-╿]+/gi;
const SCHEME = /^https?:\/\//i;
/** Most rows followed up and down; an address is hardly longer. */
const MAX_ROWS = 50;

/** Where `below` goes on with the text at the end of `above` (a cell index), or null. */
function joint(above: Row, below: Row): number | null {
  if (below.wrapped) return 0;
  // Claude wraps its text itself, and ghostty-web forgets how scrolled-back
  // rows were wrapped: text that ran into the right edge goes on below, after
  // the indent. An address that just happens to end there is far rarer.
  const start = below.text.search(/\S/);
  if (start < 0 || SCHEME.test(below.text.slice(start))) return null;
  const last = above.text.length - 1;
  if (above.linked(last) || below.linked(start)) return above.linked(last) && below.linked(start) ? start : null;
  // Claude's echo of a prompt keeps the last column free.
  return /\S\s?$/.test(above.text) ? start : null;
}

/** `s` without the punctuation of the sentence around it. */
function trimmed(s: string): string {
  for (;;) {
    const last = s[s.length - 1];
    const open = last === ")" ? "(" : last === "]" ? "[" : null;
    const drop = open ? s.split(last).length > s.split(open).length : /[.,;:!?]/.test(last);
    if (!drop) return s;
    s = s.slice(0, -1);
  }
}

/** The http(s) address at cell (`x`, `y`), or null. */
export function urlAt(rowAt: (y: number) => Row | null, x: number, y: number): string | null {
  const row = rowAt(y);
  if (!row) return null;
  let text = row.text;
  let at = x;
  let edge = row;
  for (let i = 1; i <= MAX_ROWS; i++) {
    const above = rowAt(y - i);
    const cut = above && joint(above, edge);
    if (!above || cut === null) break;
    if (at < cut) return null; // the indent
    const head = edge.wrapped ? above.text : above.text.trimEnd();
    text = head + text.slice(cut);
    at += head.length - cut;
    edge = above;
  }
  edge = row;
  for (let i = 1; i <= MAX_ROWS; i++) {
    const below = rowAt(y + i);
    const cut = below && joint(edge, below);
    if (!below || cut === null) break;
    text = (below.wrapped ? text : text.trimEnd()) + below.text.slice(cut);
    edge = below;
  }
  for (const m of text.matchAll(ADDRESS)) {
    const url = trimmed(m[0]);
    if (at < m.index || at >= m.index + url.length) continue;
    // Cut short by the program ("https://exampl…"): not the address.
    return url.includes("…") || !URL.canParse(url) ? null : url;
  }
  return null;
}
