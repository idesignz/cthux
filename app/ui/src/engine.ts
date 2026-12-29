// The two terminal engines behind one small API: xterm.js (default) and
// ghostty-web. The choice persists in localStorage['cthux.engine'].

import * as ghostty from "ghostty-web";
import ghosttyWasm from "ghostty-web/ghostty-vt.wasm?inline";
import { Terminal as XTerm } from "@xterm/xterm";
import { FitAddon as XFitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { isComposingKey } from "./keymap";
import { urlAt, type Row } from "./links";
import { cellAt, reportMouse, type Cell, type MouseReports } from "./mouse";
import type { TermStyle } from "./protocol";
import type { DataSource } from "./stream";

export type Engine = "ghostty" | "xterm";

const ENGINE_KEY = "cthux.engine";

export function savedEngine(): Engine {
  return localStorage.getItem(ENGINE_KEY) === "ghostty" ? "ghostty" : "xterm";
}

export function saveEngine(e: Engine) {
  localStorage.setItem(ENGINE_KEY, e);
}

let ghosttyReady: Promise<void> | null = null;
let ghosttyModule: WebAssembly.Module | null = null;

/** Loads what `engine` needs (ghostty-web's wasm) once. */
export function prepareEngine(engine: Engine): Promise<void> {
  if (engine === "ghostty") {
    return (ghosttyReady ??= fetch(ghosttyWasm)
      .then((r) => r.arrayBuffer())
      .then((b) => WebAssembly.compile(b))
      .then((m) => void (ghosttyModule = m)));
  }
  return Promise.resolve();
}

/** The 16 ANSI colors, as Ghostty has them by default (and so cmux). */
const ANSI = {
  black: "#1d1f21",
  red: "#cc6666",
  green: "#b5bd68",
  yellow: "#f0c674",
  blue: "#81a2be",
  magenta: "#b294bb",
  cyan: "#8abeb7",
  white: "#c5c8c6",
  brightBlack: "#666666",
  brightRed: "#d54e53",
  brightGreen: "#b9ca4a",
  brightYellow: "#e7c547",
  brightBlue: "#7aa6da",
  brightMagenta: "#c397d8",
  brightCyan: "#70c0b1",
  brightWhite: "#eaeaea",
};

export interface TermOptions {
  fontSize: number;
  fontFamily: string;
  theme: { background: string; foreground: string; cursor: string; selectionBackground: string } & Partial<typeof ANSI>;
  scrollback: number;
  cursorBlink: boolean;
}

/** JetBrains Mono comes with the app (termFont.ts). */
const FONTS = '"JetBrains Mono", Menlo, monospace';

/** Terminal options from the user's Ghostty config (`term_style`), else as in cmux. */
export function termOptions(st: TermStyle | null): TermOptions {
  return {
    fontFamily: st?.font_family ? `"${st.font_family}", ${FONTS}` : FONTS,
    fontSize: st?.font_size ?? 13,
    theme: {
      background: st?.background ?? "#1e1e1e",
      foreground: st?.foreground ?? "#ffffff",
      cursor: "#39ff9f",
      selectionBackground: "rgba(57, 255, 159, 0.3)",
      ...ANSI,
    },
    scrollback: 10000,
    cursorBlink: true,
  };
}

/**
 * What a key handler decides for a key event:
 * - "terminal": the engine encodes it.
 * - "handled": cthux did something with it; the engine ignores it and the
 *   browser's default is prevented.
 * - "native": the engine ignores it and the browser / app menu gets it
 *   (⌘Q, ⌘W, and ⌘V, whose menu Paste fires the DOM paste event).
 */
export type KeyVerdict = "terminal" | "handled" | "native";

export interface Disposable {
  dispose(): void;
}

export interface Term {
  readonly engine: Engine;
  readonly cols: number;
  readonly rows: number;
  /** The program uses the alternate screen (vim, or Claude in fullscreen). */
  readonly alternate: boolean;
  open(el: HTMLElement): void;
  fit(): void;
  /** `parsed` runs once the engine has parsed `data` (flow control acks). */
  write(data: Uint8Array, parsed?: () => void): void;
  paste(text: string): void;
  focus(): void;
  hasSelection(): boolean;
  getSelection(): string;
  /** Data for the session: what the user typed, or the engine's answers to queries. */
  onData(cb: (data: string, source: DataSource) => void): Disposable;
  onResize(cb: (size: { cols: number; rows: number }) => void): Disposable;
  /** Called for every key event the terminal sees (keydown, and for xterm.js also keypress/keyup). */
  setKeyHandler(fn: (e: KeyboardEvent) => KeyVerdict): void;
  /** Called with the address when a link in the terminal is clicked. */
  setLinkHandler(fn: (url: string) => void): void;
  dispose(): void;
}

/** A terminal on `engine`; `prepareEngine(engine)` must have resolved. */
export function createTerminal(engine: Engine, opts: TermOptions): Term {
  return engine === "ghostty" ? ghosttyTerm(opts) : xtermTerm(opts);
}

/**
 * A ghostty-web of its own, with its own memory, for one terminal; not the
 * shared one of `ghostty.init()`. Version 0.4.0 gives a new terminal the
 * memory of a closed one uncleared: after emoji or combined characters it
 * then fails, or never returns and the window hangs.
 */
function ownGhostty(): ghostty.Ghostty {
  if (!ghosttyModule) throw new Error("ghostty-web isn't loaded yet");
  return new ghostty.Ghostty(new WebAssembly.Instance(ghosttyModule, { env: { log: () => {} } }));
}

function ghosttyTerm(opts: TermOptions): Term {
  const t = new ghostty.Terminal({
    ghostty: ownGhostty(),
    fontSize: opts.fontSize,
    fontFamily: opts.fontFamily,
    theme: opts.theme,
    scrollback: opts.scrollback,
    cursorBlink: opts.cursorBlink,
  });
  const fit = new ghostty.FitAddon();
  t.loadAddon(fit);
  let handler: (e: KeyboardEvent) => KeyVerdict = () => "terminal";
  // One verdict per event: the capture guard and the engine's handler both ask.
  const verdicts = new WeakMap<KeyboardEvent, KeyVerdict>();
  const verdict = (e: KeyboardEvent) => {
    let v = verdicts.get(e);
    if (v === undefined) {
      v = handler(e);
      verdicts.set(e, v);
    }
    return v;
  };
  // ghostty-web's custom handler can only say "handled" (it then prevents
  // the default) or "process it". A native key must not reach it at all, or
  // it would encode ⌘Q for the terminal and swallow it: stop it on the way
  // down, before ghostty-web's listener, without preventing the default.
  // IME and dead-key composition (German ^ and ´) belong to ghostty-web's
  // composition handling, which never asks the handler: the guard asks it
  // (it only notes that the user typed and answers "terminal"), and doesn't
  // stop the key.
  let host: HTMLElement | null = null;
  const guard = (e: KeyboardEvent) => {
    if (isComposingKey(e)) {
      verdict(e);
      return;
    }
    const v = verdict(e);
    if (v === "native") e.stopPropagation();
    // Not left to ghostty-web: what cthux did may have taken this terminal
    // off the page (⌘↩), and then its listener never runs. The key would
    // reach the window as one nobody has handled.
    if (v === "handled") e.preventDefault();
  };
  // ghostty-web: true = "handled, ignore it" (the reverse of xterm.js).
  t.attachCustomKeyEventHandler((e) => verdict(e) !== "terminal");
  // ghostty-web answers queries inside write(), synchronously; everything
  // else it sends comes from DOM events (keys, IME, paste, wheel).
  let writing = false;
  let mouse: MouseReports | null = null;
  // Links: a plain or ⌘-click on an address opens it. ghostty-web's own
  // link clicks go through window.open, which does nothing in the app. A
  // program that tracks the mouse gets the click as well; ⌥ and ⌃ are its
  // own (Claude opens links on those).
  let openLink: (url: string) => void = () => {};
  const size = () => ({ cols: t.cols, rows: t.rows });
  const rowAt = (y: number): Row | null => {
    const line = t.buffer.active.getLine(y);
    if (!line) return null;
    const text = Array.from({ length: t.cols }, (_, x) => {
      const c = line.getCell(x)?.getCodepoint() ?? 0;
      return c <= 32 ? " " : c > 0xffff ? "\ufffd" : String.fromCharCode(c);
    }).join("");
    return { text, linked: (x) => (line.getCell(x)?.getHyperlinkId() ?? 0) > 0, wrapped: line.isWrapped };
  };
  let pressed: Cell | null = null;
  const onPress = (e: MouseEvent) => {
    const plain = e.button === 0 && e.detail <= 1 && !e.altKey && !e.ctrlKey && !e.shiftKey;
    pressed = plain && e.target === t.renderer!.getCanvas() ? cellAt(t.renderer!.getCanvas(), size(), e) : null;
  };
  const onClick = (e: MouseEvent) => {
    const p = pressed;
    pressed = null;
    if (!p) return;
    const { col, row } = cellAt(t.renderer!.getCanvas(), size(), e);
    if (col !== p.col || row !== p.row) return; // a drag
    const top = t.buffer.active.type === "normal" ? t.getScrollbackLength() - Math.floor(t.getViewportY()) : 0;
    const url = urlAt(rowAt, col - 1, top + row - 1);
    if (url === null) return;
    e.preventDefault();
    e.stopPropagation();
    openLink(url);
  };
  return {
    engine: "ghostty",
    get cols() {
      return t.cols;
    },
    get rows() {
      return t.rows;
    },
    get alternate() {
      return t.buffer.active.type === "alternate";
    },
    open(el) {
      host = el;
      host.addEventListener("keydown", guard, { capture: true });
      const inner = document.createElement("div");
      inner.className = "term-engine";
      el.appendChild(inner);
      // ghostty-web focuses every terminal it opens (now and again from a
      // timer); the focused pane decides instead.
      const focus = t.focus;
      t.focus = () => {};
      try {
        t.open(inner);
      } finally {
        t.focus = focus;
      }
      host.addEventListener("mousedown", onPress, { capture: true });
      host.addEventListener("click", onClick, { capture: true });
      mouse = reportMouse({
        host,
        canvas: t.renderer!.getCanvas(),
        size,
        mode: (n) => t.getMode(n),
        onPress() {
          t.clearSelection();
          t.focus();
        },
        send: (report) => t.input(report, true),
      });
      t.attachCustomWheelEventHandler((e) => mouse!.wheel(e));
    },
    fit: () => fit.fit(),
    // ghostty-web parses synchronously inside write(); its own callback
    // waits for an animation frame, which never comes while the window is
    // hidden, so report "parsed" as soon as write returns.
    write(d, parsed) {
      writing = true;
      try {
        t.write(d);
      } finally {
        writing = false;
      }
      parsed?.();
    },
    paste: (s) => t.paste(s),
    focus: () => t.focus(),
    hasSelection: () => t.hasSelection(),
    getSelection: () => t.getSelection(),
    onData: (cb) => t.onData((d) => cb(d, writing ? "terminal" : "user")),
    onResize: (cb) => t.onResize(cb),
    setKeyHandler(fn) {
      handler = fn;
    },
    setLinkHandler(fn) {
      openLink = fn;
    },
    dispose() {
      host?.removeEventListener("keydown", guard, { capture: true });
      host?.removeEventListener("mousedown", onPress, { capture: true });
      host?.removeEventListener("click", onClick, { capture: true });
      mouse?.dispose();
      t.dispose();
    },
  };
}

/** The part of xterm.js's internals `xtermTerm` uses (pinned 6.0.0). */
interface XtermInternals {
  _core?: { coreService?: { onUserInput?: (cb: () => void) => Disposable } };
}

function xtermTerm(opts: TermOptions): Term {
  let openLink: (url: string) => void = () => {};
  const t = new XTerm({
    fontSize: opts.fontSize,
    fontFamily: opts.fontFamily,
    theme: opts.theme,
    scrollback: opts.scrollback,
    cursorBlink: opts.cursorBlink,
    macOptionIsMeta: false,
    // Links a program declares (OSC 8); its default asks in a dialog first.
    linkHandler: { activate: (_e, url) => openLink(url) },
  });
  const fit = new XFitAddon();
  t.loadAddon(fit);
  let handler: (e: KeyboardEvent) => KeyVerdict = () => "terminal";
  // xterm.js: false = "ignore it" (its default is then left alone).
  t.attachCustomKeyEventHandler((e) => {
    const v = handler(e);
    if (v === "handled") e.preventDefault();
    return v === "terminal";
  });
  // xterm.js parses writes later, from timers, so the moment can't tell
  // answers from typing (IME input also arrives from a timer). Its core
  // fires onUserInput right before onData for keys, IME, paste and mouse,
  // and not for its answers to queries. Not public API: without it, all
  // data counts as typed (no answers are dropped).
  const coreService = (t as unknown as XtermInternals)._core?.coreService;
  const tellsUserInput = typeof coreService?.onUserInput === "function";
  let userInput = false;
  if (tellsUserInput) {
    coreService!.onUserInput!(() => {
      userInput = true;
      // onData follows synchronously; never let the flag outlive it.
      queueMicrotask(() => (userInput = false));
    });
  } else {
    console.warn("cthux: xterm.js doesn't report user input; its answers to replayed queries go through");
  }
  // Registered first, so it runs before every onData listener below.
  let lastSource: DataSource = "user";
  t.onData(() => {
    lastSource = !tellsUserInput || userInput ? "user" : "terminal";
    userInput = false;
  });
  return {
    engine: "xterm",
    get cols() {
      return t.cols;
    },
    get rows() {
      return t.rows;
    },
    get alternate() {
      return t.buffer.active.type === "alternate";
    },
    open(el) {
      const inner = document.createElement("div");
      inner.className = "term-engine";
      el.appendChild(inner);
      t.open(inner);
    },
    fit: () => fit.fit(),
    write: (d, parsed) => t.write(d, parsed),
    paste: (s) => t.paste(s),
    focus: () => t.focus(),
    hasSelection: () => t.hasSelection(),
    getSelection: () => t.getSelection(),
    onData: (cb) => t.onData((d) => cb(d, lastSource)),
    onResize: (cb) => t.onResize(cb),
    setKeyHandler(fn) {
      handler = fn;
    },
    setLinkHandler(fn) {
      openLink = fn;
    },
    dispose: () => t.dispose(),
  };
}
