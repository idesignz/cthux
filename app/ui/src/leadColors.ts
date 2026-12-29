import { orchestratorOf } from "./orchestrator";
import type { SessionInfo } from "./protocol";

/** Blue to pink, as green, amber and red have a meaning already; mixed, so that neighbours differ. */
export const LEAD_COLORS: readonly string[] = ["#4da3ff", "#ff7ac0", "#8b8bff", "#7fd0ff", "#b57bff", "#e07bff"];

/** For an orchestrator and each session that has one above it: the orchestrator's name and color. Colors are given in the order of `rows`. */
export function leadColors(rows: SessionInfo[], sessions: SessionInfo[]): Map<string, { lead: string; color: string }> {
  const given = new Map<string, { lead: string; color: string }>();
  const out = new Map<string, { lead: string; color: string }>();
  for (const s of rows) {
    const lead = s.orchestrator ? s : orchestratorOf(sessions, s);
    if (!lead) continue;
    const known = given.get(lead.id) ?? { lead: lead.name, color: LEAD_COLORS[given.size % LEAD_COLORS.length] };
    given.set(lead.id, known);
    out.set(s.id, known);
  }
  return out;
}
