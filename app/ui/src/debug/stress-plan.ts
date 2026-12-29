// A stress run across page reloads (each engine needs its own page), kept
// pure for tests.

import type { Engine } from "../engine";
import type { EngineResult } from "./stress-stats";

export const PLAN_KEY = "cthux.stress.plan";

/** Which engines are left, and the engine to put back when done. */
export interface Plan {
  restore: Engine;
  queue: Engine[];
  results: EngineResult[];
}

export const newPlan = (current: Engine): Plan => ({ restore: current, queue: ["ghostty", "xterm"], results: [] });

/**
 * The app (not the stress view) starts while a stress run is pending: the
 * run was cut short, e.g. by quitting mid-run. Puts back the engine from
 * before the run (else the app would go on with the engine under test) and
 * drops the plan (else the next visit to the stress view would resume it).
 * Returns the engine put back, if any.
 */
export function abandonStressRun(
  storage: Pick<Storage, "getItem" | "removeItem">,
  saveEngine: (e: Engine) => void,
): Engine | null {
  const raw = storage.getItem(PLAN_KEY);
  if (raw === null) return null;
  storage.removeItem(PLAN_KEY);
  let restore: unknown;
  try {
    restore = (JSON.parse(raw) as Partial<Plan> | null)?.restore;
  } catch {
    return null;
  }
  if (restore !== "ghostty" && restore !== "xterm") return null;
  saveEngine(restore);
  return restore;
}
