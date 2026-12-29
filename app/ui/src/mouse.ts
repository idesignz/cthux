// Mouse reports for ghostty-web. Its parser tracks the mouse modes a program
// turns on (Claude does, for clickable choices), but it never reports the
// mouse: a click only starts a selection and the wheel sends arrow keys.
// xterm.js has its own reports and doesn't need this.

export interface MouseSource {
  host: HTMLElement;
  canvas: HTMLCanvasElement;
  size(): { cols: number; rows: number };
  /** Whether the program has set DEC private mode `n`. */
  mode(n: number): boolean;
  /** Before a press is reported: the terminal's own part of it (focus). */
  onPress(): void;
  send(report: string): void;
}

export interface MouseReports {
  /** Reports a wheel event; false leaves it to the engine. */
  wheel(e: WheelEvent): boolean;
  dispose(): void;
}

/** A cell of the terminal's screen, counted from 1. */
export interface Cell {
  col: number;
  row: number;
}

const NO_BUTTON = 3;
const MOTION = 32;
const WHEEL_UP = 64;
const WHEEL_DOWN = 65;
/** The old encoding's last cell: past it, its bytes aren't ASCII and input is UTF-8. */
const LEGACY_MAX = 95;

/** The cell under the pointer; by its share of the canvas, so a scaled canvas gives the right one too. */
export function cellAt(canvas: HTMLCanvasElement, { cols, rows }: { cols: number; rows: number }, e: MouseEvent): Cell {
  const r = canvas.getBoundingClientRect();
  const at = (share: number, n: number) => Math.max(1, Math.min(n, Math.floor(share * n) + 1));
  return { col: at((e.clientX - r.left) / r.width, cols), row: at((e.clientY - r.top) / r.height, rows) };
}

/** One report, or null where the old encoding (no mode 1006) can't say it. */
function encode(sgr: boolean, code: number, { col, row }: Cell, release = false): string | null {
  if (sgr) return `\x1b[<${code};${col};${row}${release ? "m" : "M"}`;
  if (col > LEGACY_MAX || row > LEGACY_MAX) return null;
  // Its releases don't say which button.
  const c = release ? code | NO_BUTTON : code;
  return `\x1b[M${String.fromCharCode(32 + c, 32 + col, 32 + row)}`;
}

/**
 * Reports the mouse over `host` while the program tracks it (modes 1000,
 * 1002, 1003). ⇧ keeps the mouse for the terminal (to select text), as in
 * Ghostty and xterm; so does ⌘, which has no code in a report.
 */
export function reportMouse(src: MouseSource): MouseReports {
  const { host, canvas, mode } = src;
  /** Buttons whose press was reported and whose release wasn't, oldest first. */
  let held: number[] = [];
  let last: Cell | null = null;
  /** Wheel travel not reported yet, in lines. */
  let travel = 0;

  const drags = () => mode(1002) || mode(1003);
  const tracks = () => mode(1000) || drags();
  const isPrograms = (e: MouseEvent) => !e.shiftKey && !e.metaKey && tracks();
  const mods = (e: MouseEvent) => (e.shiftKey ? 4 : 0) | (e.altKey ? 8 : 0) | (e.ctrlKey ? 16 : 0);
  const cellOf = (e: MouseEvent) => cellAt(canvas, src.size(), e);
  const report = (code: number, cell: Cell, release = false) => {
    last = cell;
    const s = encode(mode(1006), code, cell, release);
    if (s !== null) src.send(s);
  };
  const own = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
  };

  const onDown = (e: MouseEvent) => {
    if (!isPrograms(e)) return;
    own(e);
    src.onPress();
    if (e.button > 2) return;
    if (!held.includes(e.button)) held.push(e.button);
    report(e.button | mods(e), cellOf(e));
  };
  const release = (button: number, e: MouseEvent) => {
    held = held.filter((b) => b !== button);
    if (tracks()) report(button | mods(e), cellOf(e), true);
  };
  const onUp = (e: MouseEvent) => {
    if (held.includes(e.button)) release(e.button, e);
  };
  const onMove = (e: MouseEvent) => {
    // A release that went elsewhere (a menu, another window) must not leave
    // the program dragging.
    if (e.buttons === 0) for (const b of held) release(b, e);
    if (held.length === 0 && (e.buttons !== 0 || !(e.target instanceof Node && host.contains(e.target)))) return;
    if (held.length === 0 ? !(mode(1003) && isPrograms(e)) : !drags()) return;
    const cell = cellOf(e);
    const again = last?.col === cell.col && last.row === cell.row;
    if (!again) report((held[0] ?? NO_BUTTON) | MOTION | mods(e), cell);
  };
  // ghostty-web would copy the word under a double-click, and make room for
  // a context menu on a right-click: both are the program's here.
  const onRest = (e: MouseEvent) => {
    if (isPrograms(e)) own(e);
  };

  // Moves and releases on the window: a drag may leave the terminal.
  host.addEventListener("mousedown", onDown, { capture: true });
  host.addEventListener("dblclick", onRest, { capture: true });
  host.addEventListener("contextmenu", onRest, { capture: true });
  window.addEventListener("mousemove", onMove, { capture: true });
  window.addEventListener("mouseup", onUp, { capture: true });

  return {
    wheel(e) {
      if (!isPrograms(e)) return false;
      const { rows } = src.size();
      const line = canvas.getBoundingClientRect().height / rows;
      const lines = e.deltaMode === WheelEvent.DOM_DELTA_LINE ? e.deltaY : e.deltaMode === WheelEvent.DOM_DELTA_PAGE ? e.deltaY * rows : e.deltaY / line;
      // A turn starts afresh: no leftover to work off first.
      if (travel * lines < 0) travel = 0;
      travel += lines;
      const n = Math.trunc(travel);
      travel -= n;
      const cell = cellOf(e);
      for (let i = 0; i < Math.abs(n); i++) report((n < 0 ? WHEEL_UP : WHEEL_DOWN) | mods(e), cell);
      return true;
    },
    dispose() {
      host.removeEventListener("mousedown", onDown, { capture: true });
      host.removeEventListener("dblclick", onRest, { capture: true });
      host.removeEventListener("contextmenu", onRest, { capture: true });
      window.removeEventListener("mousemove", onMove, { capture: true });
      window.removeEventListener("mouseup", onUp, { capture: true });
    },
  };
}
