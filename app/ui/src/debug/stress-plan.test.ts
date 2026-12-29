import { describe, expect, it } from "vitest";
import type { Engine } from "../engine";
import { PLAN_KEY, abandonStressRun, newPlan } from "./stress-plan";

function store(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return {
    getItem: (k: string) => m.get(k) ?? null,
    removeItem: (k: string) => void m.delete(k),
    has: (k: string) => m.has(k),
  };
}

describe("abandonStressRun (the app starts while a stress run is pending)", () => {
  it("puts the engine from before the run back and drops the plan", () => {
    // Quit mid-run: the plan says xterm.js was the engine before; ghostty-web is under test.
    const plan = { ...newPlan("xterm"), results: [] };
    const s = store({ [PLAN_KEY]: JSON.stringify(plan), "cthux.engine": "ghostty" });
    const saved: Engine[] = [];
    expect(abandonStressRun(s, (e) => saved.push(e))).toBe("xterm");
    expect(saved).toEqual(["xterm"]);
    expect(s.has(PLAN_KEY)).toBe(false);
  });

  it("does nothing without a pending run", () => {
    const saved: Engine[] = [];
    expect(abandonStressRun(store(), (e) => saved.push(e))).toBeNull();
    expect(saved).toEqual([]);
  });

  it("drops a plan it can't read without touching the engine", () => {
    for (const raw of ["{not json", "null", '{"restore":"vim"}', "[]"]) {
      const s = store({ [PLAN_KEY]: raw });
      const saved: Engine[] = [];
      expect(abandonStressRun(s, (e) => saved.push(e))).toBeNull();
      expect(saved).toEqual([]);
      expect(s.has(PLAN_KEY)).toBe(false);
    }
  });
});
