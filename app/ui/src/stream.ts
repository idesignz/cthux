// The terminal stream's flow control and end handling, kept pure for tests.
// The Rust bridge pauses a stream above 1 MiB of unacknowledged bytes; the
// page acks what it has parsed, in batches so typing doesn't pay an IPC per
// echo.

/** The last message of an `attach` channel (JSON; terminal bytes are ArrayBuffers). */
export type StreamEnd = { end: "exited"; code: number } | { end: "error"; message: string } | { end: "disconnected" };

export function isStreamEnd(m: unknown): m is StreamEnd {
  if (typeof m !== "object" || m === null || !("end" in m)) return false;
  const end = (m as { end: unknown }).end;
  return end === "exited" || end === "error" || end === "disconnected";
}

/** The JSON message right after a replay's bytes (term_bridge's `Chunk::ReplayEnd`). */
export function isReplayEnd(m: unknown): boolean {
  return typeof m === "object" && m !== null && (m as { replay?: unknown }).replay === "end";
}

/**
 * Where data from the engine comes from: the user (keys, IME, paste,
 * mouse), or the engine itself, answering a query in what it parsed
 * (cursor position, device attributes, mode reports).
 */
export type DataSource = "user" | "terminal";

/**
 * Keeps the engine's answers to queries in a replay from reaching the
 * session. The replay holds queries the program sent long ago (and got
 * answers to then); answered again on every attach, the stale replies
 * would arrive at whatever reads the terminal now, e.g. zsh, as typed
 * text. Keystrokes always pass.
 *
 * One gate per attachment: every stream write until the bridge's replay-end
 * marker is a replay write, and engine data is dropped while one of them is
 * not parsed yet (ghostty-web parses inside write(), xterm.js later).
 */
export class ReplayGate {
  private replaying = true;
  private unparsed = 0;

  /** `onReplayed` runs once, when the whole replay is parsed. */
  constructor(private readonly onReplayed: () => void = () => {}) {}

  /** A stream write; call the result once the engine has parsed it. */
  write(): () => void {
    if (!this.replaying) return () => {};
    this.unparsed++;
    let done = false;
    return () => {
      if (done) return;
      done = true;
      this.unparsed--;
      if (!this.replaying && this.unparsed === 0) this.onReplayed();
    };
  }

  /** The bridge's marker: later writes are live output. */
  replayEnd() {
    if (!this.replaying) return;
    this.replaying = false;
    if (this.unparsed === 0) this.onReplayed();
  }

  /** Whether data the engine produced may go to the session. */
  pass(source: DataSource): boolean {
    return source === "user" || this.unparsed === 0;
  }
}

/** Wait before re-attach attempt `attempt` (0-based): 100 ms doubling, at most 5 s. */
export function reattachDelay(attempt: number): number {
  return Math.min(5000, 100 * 2 ** Math.min(attempt, 16));
}

export interface Timers {
  set(f: () => void, ms: number): number;
  clear(id: number): void;
}

const browserTimers: Timers = {
  set: (f, ms) => window.setTimeout(f, ms),
  clear: (id) => window.clearTimeout(id),
};

/**
 * Collects parsed byte counts and acks them: at once when `threshold` bytes
 * are pending, else `delayMs` after the first unacked write. Without a sink
 * (the handle isn't known yet) it keeps them until it gets one.
 */
export class AckBatcher {
  private pending = 0;
  private timer: number | null = null;
  private sink: ((n: number) => void) | null = null;
  private disposed = false;
  private readonly threshold: number;
  private readonly delayMs: number;
  private readonly timers: Timers;

  constructor(opts: { threshold?: number; delayMs?: number; timers?: Timers } = {}) {
    this.threshold = opts.threshold ?? 64 * 1024;
    this.delayMs = opts.delayMs ?? 50;
    this.timers = opts.timers ?? browserTimers;
  }

  setSink(sink: ((n: number) => void) | null) {
    this.sink = sink;
    this.flush();
  }

  add(n: number) {
    if (this.disposed) return;
    this.pending += n;
    if (this.pending >= this.threshold) this.flush();
    else if (this.timer === null) this.timer = this.timers.set(() => this.flush(), this.delayMs);
  }

  flush() {
    if (this.timer !== null) {
      this.timers.clear(this.timer);
      this.timer = null;
    }
    if (this.disposed || !this.sink || this.pending === 0) return;
    const n = this.pending;
    this.pending = 0;
    this.sink(n);
  }

  dispose() {
    this.disposed = true;
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
  }
}

/**
 * Runs the last function given to `call` once no call has come for
 * `delayMs` (a trailing debounce): a window drag sends one PTY resize, not
 * one per frame, so the program redraws once.
 */
export class TrailingDebounce {
  private timer: number | null = null;

  constructor(
    private readonly delayMs: number,
    private readonly timers: Timers = browserTimers,
  ) {}

  call(f: () => void) {
    this.cancel();
    this.timer = this.timers.set(() => {
      this.timer = null;
      f();
    }, this.delayMs);
  }

  cancel() {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
  }
}

/**
 * Full reset (RIS) plus clear-scrollback, written in-band before a
 * re-attach's replay. In-band, it is parsed in order after whatever of the
 * old stream is still queued in the engine, and the engine object stays the
 * same (ghostty-web's reset() swaps its wasm terminal under the selection
 * manager; xterm.js's reset() skips its pending write buffer).
 */
export const RESET_SEQ = new TextEncoder().encode("\x1bc\x1b[3J");

/**
 * What to write to the engine for a chunk of a stream, and how many bytes
 * each write acks: a re-attach's first chunk is preceded by RESET_SEQ, which
 * is ours, not the holder's, so it acks nothing.
 */
export function writesFor(bytes: Uint8Array, gen: { reattach: boolean; first: boolean }): { data: Uint8Array; ack: number }[] {
  const chunk = { data: bytes, ack: bytes.length };
  return gen.reattach && gen.first ? [{ data: RESET_SEQ, ack: 0 }, chunk] : [chunk];
}
