import { describe, expect, it } from "vitest";
import { LEAD_COLORS, leadColors } from "./leadColors";
import type { SessionInfo } from "./protocol";

const sess = (id: string, parent: string | null = null, orchestrator = false): SessionInfo => ({
  id, name: `${id}!`, agent: "claude", cwd: "/h", state: "idle", socket: `/s/${id}`, agent_session_id: null, workspace: "default",
  parent, position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [],
});
const colors = (rows: SessionInfo[], all = rows) => Object.fromEntries(leadColors(rows, all));

describe("leadColors", () => {
  it("an_orchestrator_and_those_it_leads_share_a_color", () => {
    const lead = { lead: "lead!", color: LEAD_COLORS[0] };
    expect(colors([sess("lead", null, true), sess("a", "lead"), sess("b", "a")])).toEqual({ lead, a: lead, b: lead });
  });

  it("a_nested_orchestrator_has_its_own", () => {
    const sub = { lead: "sub!", color: LEAD_COLORS[1] };
    expect(colors([sess("lead", null, true), sess("sub", "lead", true), sess("c", "sub")])).toEqual({
      lead: { lead: "lead!", color: LEAD_COLORS[0] },
      sub,
      c: sub,
    });
  });

  it("no_orchestrator_no_color", () => {
    expect(colors([sess("alone"), sess("plain"), sess("kid", "plain")])).toEqual({});
  });

  it("the_seventh_starts_again", () => {
    const many = Array.from({ length: 7 }, (_, i) => sess(`o${i}`, null, true));
    expect(new Set(LEAD_COLORS).size).toBe(6);
    expect(Object.values(colors(many)).map((c) => c.color)).toEqual([...LEAD_COLORS, LEAD_COLORS[0]]);
  });

  it("an_orchestrator_in_another_workspace_counts", () => {
    const kid = sess("kid", "far");
    expect(colors([kid], [sess("far", null, true), kid])).toEqual({ kid: { lead: "far!", color: LEAD_COLORS[0] } });
  });
});
