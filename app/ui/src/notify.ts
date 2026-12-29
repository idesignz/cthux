import type { Event, SessionInfo, SessionState } from "./protocol";
import { reduce } from "./sessions";
import { askedLine } from "./signoff";

/** Notify only on the change into needs_you, and only while the app isn't focused. */
export function shouldNotify(prev: SessionState | undefined, next: SessionState, appFocused: boolean): boolean {
  return next === "needs_you" && prev !== "needs_you" && !appFocused;
}

export type Notice = { title: string; body: string };

/** The notification for `s`, which needs you; its activity says why. */
export function needsYouNotice(s: SessionInfo): Notice {
  return { title: `${s.name} needs you`, body: s.activity ?? "Waiting for your answer" };
}

/** What `next` asks that `prev` didn't, as a notice says it; null: nothing. */
function newQuestion(prev: SessionInfo, next: SessionInfo): string | null {
  // One replied to counts again without a notice: it had its own.
  const opened = next.asked.filter((q) => q.stage === "open" && (prev.asked.find((p) => p.number === q.number)?.stage ?? "writing") === "writing");
  if (opened.length > 0) return opened.length === 1 ? askedLine(opened[0]!) : `${askedLine(opened[0]!)} (+${opened.length - 1})`;
  const plain = next.question;
  return plain && plain.text !== prev.question?.text ? plain.line : null;
}

/** The pull requests of `next` that were merged since `prev`. */
const newlyMerged = (prev: SessionInfo, next: SessionInfo) =>
  next.pulls.filter((p) => p.state === "merged" && prev.pulls.some((o) => o.url === p.url && o.state !== "merged"));

/** How long a notice waits for the activity that says why (see NeedsYouNotifier). */
export const NOTICE_DELAY_MS = 250;

/**
 * Needs-you notifications from rlyehd's events, applied in order.
 *
 * Whether to notify is decided at a `state_changed` into needs_you, from the
 * state before it: only after the first sync, only for a session already
 * known, only while the app isn't focused. Sessions (re)announced with the
 * list (at launch, after a reconnect) arrive as added/updated and never
 * notify.
 *
 * What it says comes a moment later: rlyehd sends the state first and the
 * `session_updated` with the new activity ("wants to use Bash") right after.
 * So the notice goes out at that update, or after NOTICE_DELAY_MS without
 * one, and not at all if the session has left needs_you or ended by then.
 * Its body is the activity only when that update changed it; otherwise
 * (needs_you from a hook that sets no activity) the activity is older than
 * the reason, so the body is the fixed line.
 *
 * Questions in plain text and registered ones come with a `session_updated`
 * and leave the state alone: they notify at once, for a session already known.
 * A plain one when it is new; registered ones, in
 * one notice, when they first count: once the turn they were asked in ends.
 */
export class NeedsYouNotifier {
  private sessions: SessionInfo[] = [];
  /** The merges notified of: two sessions may have the same pull request. */
  private merged = new Set<string>();
  /** Per session: the pending notice's timer and the activity at the change. */
  private due = new Map<string, { timer: ReturnType<typeof setTimeout>; activity: string | null }>();

  constructor(
    private readonly send: (n: Notice) => void,
    private readonly appFocused: () => boolean,
    private readonly delayMs = NOTICE_DELAY_MS,
  ) {}

  /** One rlyehd event; `synced`: the first sync is done (before it, nothing is news). */
  apply(ev: Event, synced: boolean): void {
    if (ev.type === "state_changed" && synced && !this.due.has(ev.id)) {
      const prev = this.sessions.find((s) => s.id === ev.id);
      if (prev && shouldNotify(prev.state, ev.state, this.appFocused())) {
        const timer = setTimeout(() => this.flush(ev.id, false), this.delayMs);
        this.due.set(ev.id, { timer, activity: prev.activity });
      }
    }
    if (ev.type === "session_updated" && synced && !this.appFocused()) {
      const prev = this.sessions.find((s) => s.id === ev.session.id);
      const line = prev && newQuestion(prev, ev.session);
      if (line) this.send(needsYouNotice({ ...ev.session, activity: line }));
      for (const p of prev ? newlyMerged(prev, ev.session) : []) {
        if (this.merged.has(p.url)) continue;
        this.merged.add(p.url);
        this.send({ title: `${ev.session.name}: PR #${p.number} is merged`, body: p.title });
      }
    }
    this.sessions = reduce(this.sessions, ev);
    if (ev.type === "session_updated") this.flush(ev.session.id, true);
    else if (ev.type === "session_removed" || (ev.type === "state_changed" && ev.state !== "needs_you")) this.cancel(ev.id);
  }

  dispose(): void {
    for (const d of this.due.values()) clearTimeout(d.timer);
    this.due.clear();
  }

  /** Sends the notice due for `id`, if any, as the session is now; `updated`: at its follow-up update. */
  private flush(id: string, updated: boolean): void {
    const d = this.cancel(id);
    const s = this.sessions.find((x) => x.id === id);
    if (!d || s?.state !== "needs_you") return;
    const reason = updated && s.activity !== d.activity ? s.activity : null;
    this.send(needsYouNotice({ ...s, activity: reason }));
  }

  private cancel(id: string) {
    const d = this.due.get(id);
    if (d === undefined) return undefined;
    clearTimeout(d.timer);
    this.due.delete(id);
    return d;
  }
}
