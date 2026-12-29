// #stress: a load check for the terminal engines. Six Shell sessions print
// random base64 in a 3×2 grid (under CSS scale 0.75); the view counts
// animation frames for 10 s, then measures the echo latency of a seventh
// session running `cat` (term_input of `x` until its echo arrives, 50 times).
// "Run both engines" does this on ghostty-web, then on xterm.js (the page
// reloads in between), restores the engine and saves the results to
// <CTHUX_HOME>/stress-results.json. `#stress?run` (or CTHUX_VIEW=stress)
// starts the run on load.

import { useEffect, useMemo, useRef, useState } from "react";
import {
  attach,
  createSession,
  detach,
  homeDir,
  isCreateError,
  listSessions,
  saveStressResults,
  termAck,
  termInput,
  termStyle,
} from "../bridge";
import { prepareEngine, saveEngine, savedEngine, termOptions, type Engine, type TermOptions } from "../engine";
import type { SessionInfo } from "../protocol";
import { TerminalView } from "../TerminalView";
import { PLAN_KEY, newPlan, type Plan } from "./stress-plan";
import { decide, fpsMeasurable, summarize, type EngineResult } from "./stress-stats";
import { withFont } from "../termFont";

/** What each load session runs (the plan's loop, verbatim). */
export const LOAD_LOOP = "while :; do head -c 2000 /dev/urandom | base64; sleep 0.05; done";
const LOAD_NAMES = ["stress-1", "stress-2", "stress-3", "stress-4", "stress-5", "stress-6"];
const ECHO_NAME = "stress-echo";
const OUR_NAMES = new Set([...LOAD_NAMES, ECHO_NAME]);
const ECHO_PROBES = 50;
const RESULTS_KEY = "cthux.stress.results";

const ENGINE_WORDS: Record<Engine, string> = { ghostty: "ghostty-web", xterm: "xterm.js" };

function loadJson<T>(key: string): T | null {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
  } catch {
    return null;
  }
}

const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));

/** Animation frames per second over `ms`; a timer ends the count even when rAF has stopped. */
function countFrames(ms: number): Promise<number> {
  return new Promise((resolve) => {
    let frames = 0;
    const start = performance.now();
    const tick = () => {
      frames++;
      raf = requestAnimationFrame(tick);
    };
    let raf = requestAnimationFrame(tick);
    window.setTimeout(() => {
      cancelAnimationFrame(raf);
      resolve(frames / ((performance.now() - start) / 1000));
    }, ms);
  });
}

/** A short-lived attachment that drives a session: types into it, watches (and acks) its output. */
class Tap {
  bytes = 0;
  lastAt = 0;
  ended = false;
  onChunk: ((b: Uint8Array, at: number) => void) | null = null;
  private handle: number | null = null;
  private unacked = 0;

  static async open(id: string): Promise<Tap> {
    const tap = new Tap();
    const h = await attach(
      id,
      80,
      24,
      (b) => tap.got(b),
      () => (tap.ended = true),
    );
    tap.handle = h;
    if (tap.unacked > 0) termAck(h, tap.unacked);
    tap.unacked = 0;
    return tap;
  }

  private got(b: Uint8Array) {
    const at = performance.now();
    this.bytes += b.length;
    this.lastAt = at;
    this.onChunk?.(b, at);
    if (this.handle === null) this.unacked += b.length;
    else termAck(this.handle, b.length);
  }

  type(text: string) {
    if (this.handle !== null) termInput(this.handle, text);
  }

  /** True once there was output and then none for `quietMs`; false after `maxMs`. */
  async settle(quietMs: number, maxMs: number): Promise<boolean> {
    const end = performance.now() + maxMs;
    while (performance.now() < end) {
      if (this.bytes > 0 && performance.now() - this.lastAt >= quietMs) return true;
      await sleep(50);
    }
    return false;
  }

  async waitEnded(maxMs: number): Promise<boolean> {
    const end = performance.now() + maxMs;
    while (!this.ended && performance.now() < end) await sleep(50);
    return this.ended;
  }

  /** Types `x` and resolves to the ms until an `x` comes back, or null after `timeoutMs`. */
  echo(timeoutMs: number): Promise<number | null> {
    return new Promise((resolve) => {
      const timer = window.setTimeout(() => {
        this.onChunk = null;
        resolve(null);
      }, timeoutMs);
      const t0 = performance.now();
      this.onChunk = (b, at) => {
        if (!b.includes(0x78)) return;
        window.clearTimeout(timer);
        this.onChunk = null;
        resolve(at - t0);
      };
      this.type("x");
    });
  }

  close() {
    if (this.handle !== null) detach(this.handle);
    this.handle = null;
  }
}

async function create(name: string, cwd: string): Promise<SessionInfo> {
  try {
    return await createSession(name, "shell", cwd);
  } catch (e) {
    if (isCreateError(e) && e.code === "name_taken" && e.suggestion) return createSession(e.suggestion, "shell", cwd);
    throw isCreateError(e) ? new Error(e.message) : e;
  }
}

/** Starts the load loop in session `s`; resolves to the bytes per second it then produced. */
async function startLoad(s: SessionInfo): Promise<number> {
  const tap = await Tap.open(s.id);
  try {
    await tap.settle(400, 8000); // the login shell's prompt
    tap.type(`exec /bin/sh -c '${LOAD_LOOP}'\r`);
    await sleep(700);
    const b0 = tap.bytes;
    const t0 = performance.now();
    await sleep(1000);
    return (tap.bytes - b0) / ((performance.now() - t0) / 1000);
  } finally {
    tap.close();
  }
}

/** Turns session `s` into an echo: `cat` on a tty without line editing or tty echo. */
async function startEcho(s: SessionInfo): Promise<Tap> {
  const tap = await Tap.open(s.id);
  await tap.settle(400, 8000);
  tap.type("stty -icanon -echo; exec cat\r");
  await tap.settle(300, 3000);
  // Warm up until cat itself answers.
  for (let i = 0; i < 10 && (await tap.echo(1000)) === null; i++);
  await tap.settle(200, 2000);
  return tap;
}

/** Ends sessions (Ctrl-C; `exit` if a shell is still there) and waits until rlyehd has dropped them. */
async function stopSessions(ids: string[]) {
  await Promise.all(
    ids.map(async (id) => {
      let tap: Tap;
      try {
        tap = await Tap.open(id);
      } catch {
        return;
      }
      tap.type("\x03");
      if (!(await tap.waitEnded(1500))) {
        tap.type("exit\r");
        await tap.waitEnded(3000);
      }
      tap.close();
    }),
  );
  const end = performance.now() + 5000;
  while (performance.now() < end) {
    const left = (await listSessions()).filter((s) => ids.includes(s.id));
    if (left.length === 0) return;
    await sleep(200);
  }
}

interface Ui {
  phase(p: string): void;
  show(sessions: SessionInfo[]): void;
}

/** One measurement on the engine this page runs. */
async function runOnce(engine: Engine, ui: Ui): Promise<EngineResult> {
  let hidden = document.visibilityState !== "visible";
  const onVisibility = () => {
    if (document.visibilityState !== "visible") hidden = true;
  };
  document.addEventListener("visibilitychange", onVisibility);
  const created: SessionInfo[] = [];
  let echo: Tap | null = null;
  try {
    ui.phase("Starting the session service…");
    const before = await listSessions();
    await stopSessions(before.filter((s) => s.agent === "shell" && OUR_NAMES.has(s.name)).map((s) => s.id));
    ui.phase("Idle frame rate (1 s)…");
    const idleFps = await countFrames(1000);
    const cwd = await homeDir();
    ui.phase("Starting 6 load sessions and the echo session…");
    for (const n of LOAD_NAMES) created.push(await create(n, cwd));
    const echoSession = await create(ECHO_NAME, cwd);
    created.push(echoSession);
    const [rates, tap] = await Promise.all([Promise.all(created.slice(0, 6).map(startLoad)), startEcho(echoSession)]);
    echo = tap;
    ui.show(created.slice(0, 6));
    ui.phase("Warming up (2 s)…");
    await sleep(2000);
    ui.phase("Counting frames (10 s)…");
    const fps = await countFrames(10_000);
    const samples: (number | null)[] = [];
    for (let i = 0; i < ECHO_PROBES; i++) {
      ui.phase(`Echo latency (${i + 1}/${ECHO_PROBES})…`);
      samples.push(await tap.echo(2000));
      await sleep(20);
    }
    const measurable = fpsMeasurable({ visible: !hidden, idleFps });
    return {
      engine,
      fps: measurable ? fps : null,
      fpsNote: measurable
        ? null
        : `not measurable: window hidden, screen locked or frame rate throttled (page ${hidden ? "hidden" : "visible"}, idle ${idleFps.toFixed(1)} fps, ${fps.toFixed(1)} fps under load)`,
      idleFps,
      echo: summarize(samples),
      loadKBps: rates.reduce((a, b) => a + b, 0) / 1024,
      at: new Date().toISOString(),
    };
  } finally {
    document.removeEventListener("visibilitychange", onVisibility);
    ui.show([]);
    echo?.close();
    ui.phase("Stopping the stress sessions…");
    await stopSessions(created.map((s) => s.id));
  }
}

const ms = (x: number | undefined) => (x === undefined ? "–" : `${x.toFixed(1)} ms`);

function Results({ results, savedTo }: { results: EngineResult[]; savedTo: string | null }) {
  const g = results.find((r) => r.engine === "ghostty");
  const x = results.find((r) => r.engine === "xterm");
  const d = decide(g, x);
  return (
    <section className="stress-results">
      <table>
        <thead>
          <tr>
            <th>Engine</th>
            <th>FPS (10 s, under load)</th>
            <th>Echo median</th>
            <th>Echo p95</th>
            <th>Echo mean</th>
            <th>Probes</th>
            <th>Load</th>
          </tr>
        </thead>
        <tbody>
          {results.map((r) => (
            <tr key={r.engine}>
              <td>{ENGINE_WORDS[r.engine]}</td>
              <td>{r.fps === null ? r.fpsNote : r.fps.toFixed(1)}</td>
              <td>{ms(r.echo?.median)}</td>
              <td>{ms(r.echo?.p95)}</td>
              <td>{r.echo ? `${r.echo.mean.toFixed(2)} ms` : "–"}</td>
              <td>{r.echo ? `${r.echo.samples} ok, ${r.echo.timeouts} timed out` : "no echo"}</td>
              <td>{r.loadKBps === null ? "–" : `${r.loadKBps.toFixed(0)} KB/s`}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p>
        Default: <strong>{ENGINE_WORDS[d.default]}</strong>
        {d.pending ? " (rule pending)" : ""}. {d.reason}
      </p>
      {savedTo && <p className="stress-dim">Saved to {savedTo}</p>}
    </section>
  );
}

function LiveFps() {
  const [fps, setFps] = useState(0);
  useEffect(() => {
    let frames = 0;
    let raf = 0;
    const tick = () => {
      frames++;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    const timer = window.setInterval(() => {
      setFps(frames);
      frames = 0;
    }, 1000);
    return () => {
      cancelAnimationFrame(raf);
      window.clearInterval(timer);
    };
  }, []);
  return <span className="stress-fps">{fps} fps</span>;
}

export default function Stress() {
  const engine = useMemo(savedEngine, []);
  const [ready, setReady] = useState(false);
  const [options, setOptions] = useState<TermOptions | null>(null);
  const [load, setLoad] = useState<SessionInfo[]>([]);
  const [phase, setPhase] = useState("Press Run to measure both engines (under a minute in all).");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [results, setResults] = useState<EngineResult[]>(() => loadJson<EngineResult[]>(RESULTS_KEY) ?? []);
  const [savedTo, setSavedTo] = useState<string | null>(null);
  const started = useRef(false);

  useEffect(() => {
    prepareEngine(engine)
      .then(() => setReady(true))
      .catch((e) => setError(`Couldn't load the ${engine} terminal: ${e}`));
    let gone = false;
    termStyle()
      .catch(() => null)
      .then((st) => withFont(termOptions(st)))
      .then((o) => gone || setOptions(o));
    return () => void (gone = true);
  }, [engine]);

  const run = async (plan: Plan) => {
    if (plan.queue[0] !== engine) {
      localStorage.setItem(PLAN_KEY, JSON.stringify(plan));
      saveEngine(plan.queue[0]);
      history.replaceState(null, "", "#stress?run");
      location.reload();
      return;
    }
    setRunning(true);
    setError(null);
    try {
      plan.results.push(await runOnce(engine, { phase: setPhase, show: setLoad }));
    } catch (e) {
      localStorage.removeItem(PLAN_KEY);
      saveEngine(plan.restore);
      history.replaceState(null, "", "#stress");
      setError(`The run failed: ${e instanceof Error ? e.message : String(e)}`);
      setRunning(false);
      return;
    }
    plan.queue.shift();
    if (plan.queue.length > 0) {
      localStorage.setItem(PLAN_KEY, JSON.stringify(plan));
      saveEngine(plan.queue[0]);
      location.reload();
      return;
    }
    localStorage.removeItem(PLAN_KEY);
    saveEngine(plan.restore);
    localStorage.setItem(RESULTS_KEY, JSON.stringify(plan.results));
    history.replaceState(null, "", "#stress");
    setResults(plan.results);
    setPhase("Done.");
    const d = decide(
      plan.results.find((r) => r.engine === "ghostty"),
      plan.results.find((r) => r.engine === "xterm"),
    );
    try {
      setSavedTo(await saveStressResults(JSON.stringify({ results: plan.results, decision: d, userAgent: navigator.userAgent }, null, 2)));
    } catch (e) {
      setError(`Couldn't save the results: ${e}`);
    }
    setRunning(false);
  };

  // Continue a run after the reload that switched the engine, or start one for `#stress?run`.
  useEffect(() => {
    if (!ready || !options || started.current) return;
    const plan = loadJson<Plan>(PLAN_KEY);
    if (!plan && !location.hash.includes("run")) return;
    started.current = true;
    void run(plan ?? newPlan(engine));
  }, [ready, options]);

  return (
    <div className="stress">
      <header className="stress-bar">
        <strong>Stress test</strong>
        <span className="stress-dim">{ENGINE_WORDS[engine]}</span>
        <span className={`stress-phase ${error ? "error" : ""}`}>{error ?? phase}</span>
        <LiveFps />
        <button disabled={running || !ready || !options} onClick={() => void run(newPlan(engine))}>
          Run both engines
        </button>
        <button disabled={running} onClick={() => (location.hash = "")}>
          Back to sessions
        </button>
      </header>
      <p className="stress-dim stress-note">
        Keep this window visible while it runs. It starts sessions named stress-1 … stress-6 and stress-echo in your home
        folder and stops them when it is done.
      </p>
      {results.length > 0 && <Results results={results} savedTo={savedTo} />}
      <div className="stress-stage">
        <div className="stress-grid">
          {ready &&
            options &&
            load.map((s) => (
              <div className="stress-cell" key={s.id}>
                <TerminalView session={s} engine={engine} options={options} active={false} onAppAction={() => {}} />
              </div>
            ))}
        </div>
      </div>
    </div>
  );
}
