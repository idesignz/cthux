import { useState, type KeyboardEvent } from "react";
import { dismissQuestion, sendVerdict } from "./bridge";
import { InlineMarkdown } from "./Markdown";
import { Context, NotTyped } from "./PanelParts";
import type { AskedQuestion, SessionInfo } from "./protocol";
import { verdictText } from "./signoff";
import { useReply } from "./useReply";
import { keepFocus, pressOnce } from "./WaitingParts";

/** What the user has ticked and written, by number: it outlives a closed panel. */
const drafts = new Map<number, { tried: ReadonlySet<number>; remark: string }>();

/** Whether a remark is written on work that still waits. */
export const hasRemark = (sessions: SessionInfo[]): boolean => sessions.some((s) => s.asked.some((q) => drafts.get(q.number)?.remark.trim()));

interface Props {
  session: SessionInfo;
  work: AskedQuestion;
  /** What Claude wrote about it. */
  context: string | null;
  /** The panel is another session's. */
  foreign: boolean;
  onBusy: (busy: boolean) => void;
  onOpenTerminal: (id: string) => void;
}

/** Finished work: what to try, step by step, and the user's verdict on it. */
export function SignoffWork({ session: s, work, context, foreign, onBusy, onOpenTerminal }: Props) {
  const [draft, setDraft] = useState(() => drafts.get(work.number) ?? { tried: new Set<number>(), remark: "" });
  const { sending, failed, reply, forget } = useReply(`work:${work.number}`, onBusy);
  const change = (d: Partial<typeof draft>) => {
    const next = { ...draft, ...d };
    drafts.set(work.number, next);
    setDraft(next);
    // It was about what the card said then.
    if (d.remark !== undefined) forget();
  };
  const tick = (i: number) => {
    const tried = new Set(draft.tried);
    if (!tried.delete(i)) tried.add(i);
    change({ tried });
  };
  const writing = work.stage === "writing";
  const remark = draft.remark.trim();

  const give = async (remark: string | null) => {
    const text = verdictText(work, remark);
    if (await reply(s, [], (unsent) => sendVerdict(s.id, work.number, text, unsent))) drafts.delete(work.number);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !e.metaKey) return;
    if (remark !== "" && !writing && !e.repeat) void give(remark);
    // Else the app would switch to full-size, and the next words go into a terminal.
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <section className="signoff-work" aria-label="Signoff" onKeyDown={onKeyDown}>
      {foreign && <span className="wait-by">from {s.name}</span>}
      {context !== null && <Context text={context} />}
      <h2>Ready to try: {work.text}</h2>
      <ol>
        {work.steps.map((step, i) => (
          <li key={i} className={draft.tried.has(i) ? "tried" : undefined}>
            <input type="checkbox" aria-label={`Tried: ${step}`} checked={draft.tried.has(i)} onChange={() => tick(i)} />
            <span>
              <InlineMarkdown text={step} />
            </span>
          </li>
        ))}
      </ol>
      <label className="field">
        What isn't right?
        <textarea rows={3} maxLength={1000} value={draft.remark} readOnly={sending} onChange={(e) => change({ remark: e.target.value })} />
      </label>
      {failed !== null && <NotTyped why={failed} onOpenTerminal={() => onOpenTerminal(s.id)} />}
      <footer className="actions">
        <button type="button" className="pill" title="Take it off the list without a verdict" onMouseDown={keepFocus} onClick={() => void dismissQuestion(s.id, work.number).catch((e: unknown) => console.warn("cthux: dismiss_question:", e))}>
          Dismiss
        </button>
        <span className="panel-gap" />
        <button type="button" aria-disabled={sending} disabled={writing || remark === ""} title="⌘↩" onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={() => void give(remark)}>
          Send back
        </button>
        <button type="button" className="primary" aria-disabled={sending} disabled={writing || remark !== ""} title={remark !== "" ? "Send your remark back, or clear it to approve" : undefined} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={() => void give(null)}>
          Approve
        </button>
      </footer>
    </section>
  );
}
