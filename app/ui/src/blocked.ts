import type { SessionState } from "./protocol";

/** Why nothing can be done with session `name` right now; `idle`: what to do once it is idle. */
export function notNowText(reason: "needs_you" | "starting" | "working", name: string, state: SessionState | null, idle: string): string {
  switch (reason) {
    case "needs_you":
      // Also the reason for a session that isn't waiting, but may have a dialog open.
      return state === "needs_you"
        ? `${name} is waiting for your answer. Answer it first.`
        : `${name} may still have a question open. Check its terminal first.`;
    case "starting":
      return `${name} is still starting. Try again in a moment.`;
    case "working":
      return `${name} is working right now. ${idle}`;
  }
}
