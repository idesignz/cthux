import type { ReactNode } from "react";
import { AlertDialog, type Choice } from "./AlertDialog";
import { notNowText } from "./blocked";
import { runningAgent, type Blocked, type IssueInfo, type SessionInfo } from "./protocol";
import { shownState } from "./sessions";
import { hasUnsent } from "./unsent";

/** Why a dropped issue wasn't started: the service's reason, or what went wrong. */
export type Refusal = Blocked | { reason: "error"; message: string };

type NoSession = Extract<Refusal, { reason: "already_on" | "not_open" | "error" }>;

/** Why there is no new session for an issue. */
export const noSessionText = (key: string, why: NoSession): string =>
  why.reason === "already_on" ? `${why.name} is already working on ${why.issue.key}` : why.reason === "not_open" ? `${key} is already closed.` : why.message;

interface Props {
  /** Null for a drop that was to make a session: then it's the issue that can't be started. */
  session: SessionInfo | null;
  /** The session that has the issue already (`already_on`); null: it has ended since. */
  worker: SessionInfo | null;
  issue: IssueInfo;
  why: Refusal;
  onClose: () => void;
  onShowBrief: () => void;
  onOpenTerminal: () => void;
  /** Opens the panel where what the session asks is answered. */
  onAnswer: () => void;
  onSendAnyway: () => void;
  onShowWorker: () => void;
  /** A new child that starts on the issue. */
  onNewChild: () => void;
  /** The issue takes the place of the session's own. */
  onSwitch: () => void;
}

/** What the dialog says, and its button besides the one that closes it. */
type Content = { text: ReactNode; more?: string; close?: string; other?: { label: string; onClick: () => void }; others?: Choice[] };

/** Why `s` can't be given another issue right now; undefined: it can. The same rules as rlyehd's `may_start`. */
function cannotSwitch(s: SessionInfo): string | undefined {
  if (s.orchestrator) return `${s.name} is an orchestrator now.`;
  if (runningAgent(s) !== "claude") return `${s.name} isn't running an AI.`;
  if (s.state !== "idle") return notNowText(s.state === "unknown" ? "starting" : s.state, s.name, s.state, "Switch when it's idle.");
  return hasUnsent(s.id) ? `You typed something in ${s.name} that isn't sent yet.` : undefined;
}

function contentOf({ session, worker, issue, why, onShowBrief, onOpenTerminal, onAnswer, onSendAnyway, onShowWorker, onNewChild, onSwitch }: Props): Content {
  const { name, state } = session ?? { name: "The session", state: null };
  const notNow = (reason: Parameters<typeof notNowText>[0]) => notNowText(reason, name, state, "Drop the issue again when it's done.");
  switch (why.reason) {
    case "has_issue": {
      const title = `${why.issue.key} ${why.issue.title}`;
      return {
        text: (
          <>
            {name} is already working on{" "}
            <span className="one-line" title={title}>
              {title}
            </span>
          </>
        ),
        ...(why.issue.key === issue.key
          ? { other: { label: "Show brief", onClick: onShowBrief } }
          : {
              close: "Cancel",
              others: [
                { label: "New child session", onClick: onNewChild },
                { label: `Switch to ${issue.key}`, onClick: onSwitch, disabled: session ? cannotSwitch(session) : undefined },
              ],
            }),
      };
    }
    case "already_on":
      return {
        text: noSessionText(issue.key, why),
        close: "Cancel",
        others: [
          { label: "Show that session", onClick: onShowWorker, disabled: worker ? undefined : `${why.name} has ended.` },
          { label: "New child anyway", onClick: onNewChild },
        ],
      };
    case "no_agent":
      return { text: `${name} isn't running an AI, so it can't work on an issue.` };
    case "needs_you":
      // Not seen asking, it may still have a dialog open: only its terminal shows that.
      return {
        text: notNow(why.reason),
        other: session && shownState(session) === "needs_you" ? { label: "Answer", onClick: onAnswer } : { label: "Open terminal", onClick: onOpenTerminal },
      };
    case "starting":
    case "working":
      return { text: notNow(why.reason) };
    case "unsent_text":
      return {
        text: `You typed something in ${name} that isn't sent yet. The issue would be added to it.`,
        close: "Cancel",
        other: { label: "Send anyway", onClick: onSendAnyway },
      };
    case "not_open":
      return { text: noSessionText(issue.key, why) };
    case "error":
      return { text: `Couldn't start ${issue.key}.`, more: why.message };
  }
}

/** An answer can take seconds, and you may be typing by then: keys pressed this soon weren't meant for the dialog. */
export const UNREAD_MS = 800;

/** Says why a dropped issue wasn't started, and offers what helps. With several ways on, the first one, which types into no session, has the focus. */
export function StartDialog(props: Props) {
  const { text, more, close = "OK", other, others } = contentOf(props);
  return (
    <AlertDialog title={text} close={close} other={other} others={others} first={others && 0} unreadMs={UNREAD_MS} onClose={props.onClose}>
      {more && <p className="more">{more}</p>}
    </AlertDialog>
  );
}
