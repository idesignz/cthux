import { runningAgent, type SessionInfo } from "./protocol";

/** The nearest orchestrator above `s`: it leads it. The same rule as rlyehd's `authority::of`. */
export function orchestratorOf(sessions: SessionInfo[], s: SessionInfo): SessionInfo | null {
  let at: SessionInfo | undefined = s;
  // Each step goes one up: more steps than sessions is a loop.
  for (let i = 0; i < sessions.length; i++) {
    const { parent }: SessionInfo = at;
    at = sessions.find((p) => p.id === parent);
    if (!at || at.id === s.id) return null;
    if (at.orchestrator) return at;
  }
  return null;
}

/** The orchestrator of a session made below `parent`. */
export const orchestratorBelow = (sessions: SessionInfo[], parent: SessionInfo): SessionInfo | null =>
  parent.orchestrator ? parent : orchestratorOf(sessions, parent);

/**
 * Whether `told` is about the Claude that runs in `s`. It stays when Claude ends and the session's shell goes on, and
 * one that is still starting hasn't said yet what it was told.
 */
const toldApplies = (s: SessionInfo) => runningAgent(s) === "claude" && s.state !== "unknown" && s.agent_session_id !== null;

/** The orchestrator that leads `s` now: the one above it, once its Claude was told of that one. `decides`: it also decides for it, as told. */
export function ledBy(sessions: SessionInfo[], s: SessionInfo): { name: string; decides: boolean } | null {
  const above = orchestratorOf(sessions, s);
  return above && toldApplies(s) && s.told?.by === above.id ? { name: above.name, decides: s.told.by_decides } : null;
}

/** Sessions whose Claude takes the decisions of session `id` until it restarts, whatever was switched since. */
export const toldBy = (sessions: SessionInfo[], id: string): SessionInfo[] => sessions.filter((s) => toldApplies(s) && s.told?.by === id && s.told.by_decides);

/** What a restart of `s` would change: its Claude was told something else at its start than what applies now. */
export function restartReasons(sessions: SessionInfo[], s: SessionInfo): string[] {
  if (!toldApplies(s)) return [];
  const above = orchestratorOf(sessions, s);
  const was = s.told?.orchestrator ?? false;
  const by = s.told?.by ?? null;
  const reasons: string[] = [];
  const decides = s.told?.by_decides ?? false;
  if (above && above.id !== by) reasons.push(`let ${above.name} ${above.answers ? "decide" : "coordinate"}`);
  else if (above && above.answers !== decides) reasons.push(above.answers ? `let ${above.name} decide` : `ask you instead of ${above.name}`);
  if (!above && by !== null) {
    const name = s.told?.by_name ?? "its orchestrator";
    reasons.push(decides ? `end ${name}'s say` : `leave ${name}`);
  }
  if (s.orchestrator && !was) reasons.push("become orchestrator");
  if (!s.orchestrator && was) reasons.push("stop being orchestrator");
  if (s.orchestrator && was && s.told?.answers !== s.answers) reasons.push(s.answers ? "answer its sessions' questions" : "leave its sessions' questions to you");
  if (s.orchestrator && was && s.told?.instructions !== s.instructions_hash) reasons.push("use its new instructions");
  return reasons;
}

/** cthux doesn't know how a Claude typed by hand was started: only the user can restart that one. */
export const typedByHand = (s: SessionInfo): boolean => s.agent !== "claude";

/** The line that asks for a restart; null: none is needed. */
export function restartLine(sessions: SessionInfo[], s: SessionInfo): string | null {
  const reasons = restartReasons(sessions, s);
  if (reasons.length === 0) return null;
  return `${typedByHand(s) ? "Start claude again to" : "Restart to"} ${reasons.join(" and ")}`;
}

/** Who still decides for `s` until it restarts, though the line for it names another one or you; null: nobody. */
export function untilRestart(sessions: SessionInfo[], s: SessionInfo): string | null {
  const above = orchestratorOf(sessions, s);
  if (!above || !toldApplies(s) || !s.told?.by || !s.told.by_decides) return null;
  return s.told.by !== above.id || !above.answers ? `${s.told.by_name ?? "Another session"} decides until then` : null;
}

/** What it means to take `s` away from its parent, with what its card says from then on. */
export function disconnectHint(sessions: SessionInfo[], s: SessionInfo): string {
  const alone = { ...s, parent: null };
  const said = [`${s.name} will have no parent`];
  if (toldApplies(s) && s.told?.by) {
    const line = restartLine(sessions.map((o) => (o.id === s.id ? alone : o)), alone);
    said.push(line!);
    if (s.told.by_decides) said.push(`${s.told.by_name ?? "Its orchestrator"} decides until then`);
  }
  return `${said.join(". ")}.`;
}

/** Why `s` can't be restarted right now; null: it can. Registered questions don't count: they outlast a restart. */
export const cannotRestart = (s: SessionInfo): string | null => (s.state === "idle" && s.question === null ? null : "Only while it's idle");
