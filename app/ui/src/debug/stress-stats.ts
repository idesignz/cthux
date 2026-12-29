// The stress view's numbers and the plan's decision rule, kept pure for tests.

import type { Engine } from "../engine";

export interface EchoStats {
  /** Milliseconds from term_input of `x` to its echo arriving in JS. */
  median: number;
  p95: number;
  /**
   * WebKit's clock ticks in whole milliseconds, so single samples are
   * coarse; the mean of many is still unbiased (the tick phase is random).
   */
  mean: number;
  samples: number;
  /** Probes with no echo within the timeout (left out of the stats). */
  timeouts: number;
}

export interface EngineResult {
  engine: Engine;
  /** Frames per second under load (rAF over 10 s); null when not measurable. */
  fps: number | null;
  /** Why `fps` is null. */
  fpsNote: string | null;
  /** rAF rate before the load started: far below 60 means throttled. */
  idleFps: number;
  echo: EchoStats | null;
  /** Output the six load sessions produced, all together. */
  loadKBps: number | null;
  at: string;
}

/** Nearest-rank percentile; the median of an even count is the mean of the middle two. */
export function percentile(xs: number[], p: number): number {
  const s = [...xs].sort((a, b) => a - b);
  if (p === 50) {
    const m = s.length >> 1;
    return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
  }
  return s[Math.max(0, Math.ceil((p / 100) * s.length) - 1)];
}

/** Echo stats from raw samples (null = timed out). */
export function summarize(samples: (number | null)[]): EchoStats | null {
  const ok = samples.filter((x): x is number => x !== null);
  if (ok.length === 0) return null;
  const mean = ok.reduce((a, b) => a + b, 0) / ok.length;
  return { median: percentile(ok, 50), p95: percentile(ok, 95), mean, samples: ok.length, timeouts: samples.length - ok.length };
}

/**
 * FPS means something only on a visible page whose idle frame rate isn't
 * throttled: a locked screen or a sleeping display stops or slows
 * requestAnimationFrame in WKWebView.
 */
export function fpsMeasurable(m: { visible: boolean; idleFps: number }): boolean {
  return m.visible && m.idleFps >= 30;
}

export interface Decision {
  default: Engine;
  /** Part of the rule couldn't be applied (numbers missing). */
  pending: boolean;
  reason: string;
}

/**
 * Smallest gap in median echo that counts. WebKit's clock ticks in whole
 * milliseconds, so 1 ms against 0 ms is "more than 2×" on noise alone.
 */
export const MIN_ECHO_GAP_MS = 2;

/**
 * The plan's rule: make xterm.js the default if ghostty-web's median echo
 * latency is more than 2× xterm.js's (and at least `MIN_ECHO_GAP_MS`
 * slower), or its FPS is below 30 while xterm.js is at 50 or more. Only
 * measured numbers count.
 */
export function decide(g: EngineResult | undefined, x: EngineResult | undefined): Decision {
  if (!g || !x) return { default: "ghostty", pending: true, reason: "Run both engines to apply the rule." };
  if (g.echo && x.echo && g.echo.median > 2 * x.echo.median && g.echo.median - x.echo.median >= MIN_ECHO_GAP_MS) {
    return {
      default: "xterm",
      pending: false,
      reason: `ghostty-web's median echo (${g.echo.median.toFixed(1)} ms) is more than 2× xterm.js's (${x.echo.median.toFixed(1)} ms) and at least ${MIN_ECHO_GAP_MS} ms slower.`,
    };
  }
  if (g.fps !== null && x.fps !== null && g.fps < 30 && x.fps >= 50) {
    return { default: "xterm", pending: false, reason: `ghostty-web drew ${g.fps.toFixed(0)} fps, xterm.js ${x.fps.toFixed(0)} fps.` };
  }
  const latency = g.echo && x.echo ? `echo latency is within 2× or ${MIN_ECHO_GAP_MS} ms` : "echo latency not measured";
  if (g.fps === null || x.fps === null) {
    return { default: "ghostty", pending: true, reason: `Keep ghostty-web: ${latency}; FPS not measured yet.` };
  }
  return { default: "ghostty", pending: !(g.echo && x.echo), reason: `Keep ghostty-web: ${latency}, and its FPS is fine.` };
}
