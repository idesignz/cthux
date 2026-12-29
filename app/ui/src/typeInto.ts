import { notNowText } from "./blocked";
import { inDialog } from "./briefs";
import { isCreateError } from "./bridge";
import type { Blocked, SessionInfo } from "./protocol";
import { clearUnsent, dropPending, hasUnsent } from "./unsent";

function whyNot(s: SessionInfo, why: Blocked): string {
  switch (why.reason) {
    case "needs_you":
    case "starting":
    case "working":
      return notNowText(why.reason, s.name, inDialog(s) ? "needs_you" : s.state, "Try again when it's done.");
    case "unsent_text":
      return `You typed something in ${s.name} that isn't sent yet.`;
    default:
      return `${s.name} isn't running an AI.`;
  }
}

/**
 * Has rlyehd type the user's words into session `s`. `send`: the request,
 * given whether the session's prompt holds unsent text. Null: it is typed;
 * else why not, for the user.
 */
export async function typeInto(s: SessionInfo, send: (unsent: boolean) => Promise<Blocked | null>): Promise<string | null> {
  // Keys typed into the session until the answer stop it (TerminalView).
  dropPending.begin(s.id);
  try {
    const blocked = await send(hasUnsent(s.id));
    if (blocked) return whyNot(s, blocked);
  } catch (e) {
    return isCreateError(e) ? e.message : String(e);
  } finally {
    dropPending.end(s.id);
  }
  clearUnsent(s.id);
  return null;
}
