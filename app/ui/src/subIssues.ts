import type { Briefs } from "./briefs";
import { DEFAULT_WORKSPACE_ID, runningAgent, type IssueInfo, type SessionInfo } from "./protocol";

/** As far as the list knows. */
export const hasOpenSubs = (i: IssueInfo) => !!i.subs && i.subs.done < i.subs.total;

/** The sessions of the workspace that have the issue linked and open, and an AI to work on it: as rlyehd's `works_on`. */
const workersOn = (key: string, workspace: string, sessions: SessionInfo[], briefs: Briefs) =>
  sessions.filter((s) => {
    const issue = briefs.get(s.id)?.issue;
    return (s.workspace ?? DEFAULT_WORKSPACE_ID) === workspace && runningAgent(s) === "claude" && issue?.key === key && issue.open;
  });

export const workerOn = (key: string, workspace: string, sessions: SessionInfo[], briefs: Briefs): SessionInfo | null =>
  workersOn(key, workspace, sessions, briefs)[0] ?? null;

/** The orchestrator that has the issue; null: there is none, or it isn't clear which. */
export function leadOf(key: string, workspace: string, sessions: SessionInfo[], briefs: Briefs): SessionInfo | null {
  const leads = workersOn(key, workspace, sessions, briefs).filter((s) => s.orchestrator);
  return leads.length === 1 ? leads[0]! : null;
}
