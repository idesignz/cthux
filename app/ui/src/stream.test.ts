import { describe, expect, it } from "vitest";
import { AckBatcher, RESET_SEQ, ReplayGate, TrailingDebounce, isReplayEnd, isStreamEnd, reattachDelay, writesFor } from "./stream";

/** Fake timers: run() fires everything scheduled so far. */
function fakeTimers() {
  let next = 1;
  const pending = new Map<number, () => void>();
  return {
    delays: [] as number[],
    set(f: () => void, ms: number) {
      const id = next++;
      pending.set(id, f);
      this.delays.push(ms);
      return id;
    },
    clear: (id: number) => void pending.delete(id),
    run() {
      const fs = [...pending.values()];
      pending.clear();
      fs.forEach((f) => f());
    },
    get count() {
      return pending.size;
    },
  };
}

describe("AckBatcher", () => {
  it("batches small writes into one ack after the delay", () => {
    const t = fakeTimers();
    const sent: number[] = [];
    const b = new AckBatcher({ threshold: 1000, timers: t });
    b.setSink((n) => sent.push(n));
    b.add(10);
    b.add(20);
    b.add(30);
    expect(sent).toEqual([]);
    expect(t.count).toBe(1);
    t.run();
    expect(sent).toEqual([60]);
  });

  it("acks at once when the threshold is reached", () => {
    const t = fakeTimers();
    const sent: number[] = [];
    const b = new AckBatcher({ threshold: 100, timers: t });
    b.setSink((n) => sent.push(n));
    b.add(60);
    b.add(60);
    expect(sent).toEqual([120]);
    expect(t.count).toBe(0);
  });

  it("holds acks until it has a sink, then sends them", () => {
    const t = fakeTimers();
    const sent: number[] = [];
    const b = new AckBatcher({ threshold: 100, timers: t });
    b.add(500);
    t.run();
    expect(sent).toEqual([]);
    b.setSink((n) => sent.push(n));
    expect(sent).toEqual([500]);
  });

  it("sends nothing after dispose", () => {
    const t = fakeTimers();
    const sent: number[] = [];
    const b = new AckBatcher({ threshold: 1000, timers: t });
    b.setSink((n) => sent.push(n));
    b.add(5);
    b.dispose();
    t.run();
    b.add(5000);
    expect(sent).toEqual([]);
  });
});

describe("isStreamEnd", () => {
  it("tells end messages from terminal bytes", () => {
    expect(isStreamEnd({ end: "exited", code: 0 })).toBe(true);
    expect(isStreamEnd({ end: "disconnected" })).toBe(true);
    expect(isStreamEnd({ end: "error", message: "bad frame" })).toBe(true);
    expect(isStreamEnd(new ArrayBuffer(4))).toBe(false);
    expect(isStreamEnd({ end: "other" })).toBe(false);
    expect(isStreamEnd(null)).toBe(false);
  });
});

describe("isReplayEnd", () => {
  it("tells the replay marker from bytes and ends", () => {
    expect(isReplayEnd({ replay: "end" })).toBe(true);
    expect(isReplayEnd({ end: "disconnected" })).toBe(false);
    expect(isReplayEnd(new ArrayBuffer(3))).toBe(false);
    expect(isReplayEnd(null)).toBe(false);
  });
});

describe("ReplayGate", () => {
  it("drops the engine's answers to queries in the replay, never keystrokes", () => {
    const g = new ReplayGate();
    const parsed = g.write(); // the replay's bytes, being parsed
    expect(g.pass("terminal")).toBe(false); // e.g. a cursor position report for an old query
    expect(g.pass("user")).toBe(true); // typed meanwhile
    g.replayEnd(); // the marker comes in before the engine is done (xterm.js parses later)
    expect(g.pass("terminal")).toBe(false);
    parsed();
    expect(g.pass("terminal")).toBe(true);
  });

  it("waits for every replay write (a re-attach writes a reset first)", () => {
    const g = new ReplayGate();
    const reset = g.write();
    const replay = g.write();
    g.replayEnd();
    reset();
    expect(g.pass("terminal")).toBe(false);
    replay();
    replay(); // twice changes nothing
    expect(g.pass("terminal")).toBe(true);
  });

  it("answers queries in live output (after the marker) as usual", () => {
    const g = new ReplayGate();
    g.replayEnd(); // an empty replay
    const live = g.write();
    expect(g.pass("terminal")).toBe(true);
    live();
    expect(g.pass("terminal")).toBe(true);
  });

  it("tells once when the whole replay is parsed", () => {
    let told = 0;
    const g = new ReplayGate(() => told++);
    const parsed = g.write();
    g.replayEnd(); // xterm.js still parses
    expect(told).toBe(0);
    parsed();
    expect(told).toBe(1);
    g.write()();
    expect(told).toBe(1);
  });

  it("tells at the marker when nothing is left to parse", () => {
    let told = 0;
    const g = new ReplayGate(() => told++);
    g.write()(); // ghostty-web parses inside write()
    expect(told).toBe(0);
    g.replayEnd();
    expect(told).toBe(1);
  });

  it("passes everything while no replay write is pending", () => {
    const g = new ReplayGate();
    expect(g.pass("terminal")).toBe(true);
    expect(g.pass("user")).toBe(true);
  });
});

describe("reattachDelay", () => {
  it("backs off from 100 ms, doubling, up to 5 s", () => {
    expect([0, 1, 2, 3, 4, 5, 6, 20].map(reattachDelay)).toEqual([100, 200, 400, 800, 1600, 3200, 5000, 5000]);
  });
});

describe("writesFor", () => {
  const bytes = new Uint8Array([104, 105]);
  const text = (d: Uint8Array) => new TextDecoder().decode(d);

  it("passes a fresh attachment's bytes through, acking them", () => {
    expect(writesFor(bytes, { reattach: false, first: true })).toEqual([{ data: bytes, ack: 2 }]);
  });

  it("starts a re-attach with an in-band reset (RIS + clear scrollback) that isn't acked", () => {
    const w = writesFor(bytes, { reattach: true, first: true });
    expect(w.map((x) => [text(x.data), x.ack])).toEqual([
      ["\x1bc\x1b[3J", 0],
      ["hi", 2],
    ]);
    expect(text(RESET_SEQ)).toBe("\x1bc\x1b[3J");
  });

  it("resets only before the first bytes of the generation", () => {
    expect(writesFor(bytes, { reattach: true, first: false })).toEqual([{ data: bytes, ack: 2 }]);
  });

  it("acks exactly the stream's bytes", () => {
    const chunks = [new Uint8Array(5), new Uint8Array(7), new Uint8Array(1)];
    const acked = chunks
      .flatMap((c, i) => writesFor(c, { reattach: true, first: i === 0 }))
      .reduce((n, w) => n + w.ack, 0);
    expect(acked).toBe(13);
  });
});

describe("TrailingDebounce", () => {
  it("runs once, after the last call has been quiet for the delay", () => {
    const t = fakeTimers();
    const ran: string[] = [];
    const d = new TrailingDebounce(75, t);
    d.call(() => ran.push("a"));
    d.call(() => ran.push("b"));
    d.call(() => ran.push("c"));
    expect(ran).toEqual([]);
    expect(t.count).toBe(1);
    expect(t.delays[t.delays.length - 1]).toBe(75);
    t.run();
    expect(ran).toEqual(["c"]);
    expect(t.count).toBe(0);
  });

  it("restarts the wait on every call (trailing, not throttled)", () => {
    const t = fakeTimers();
    const d = new TrailingDebounce(75, t);
    d.call(() => {});
    d.call(() => {});
    expect(t.delays).toEqual([75, 75]);
    expect(t.count).toBe(1);
  });

  it("runs nothing after cancel", () => {
    const t = fakeTimers();
    const ran: number[] = [];
    const d = new TrailingDebounce(75, t);
    d.call(() => ran.push(1));
    d.cancel();
    t.run();
    expect(ran).toEqual([]);
    d.call(() => ran.push(2));
    t.run();
    expect(ran).toEqual([2]);
  });
});
