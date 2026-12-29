import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { answerDialog, isCreateError } from "./bridge";
import { diffLines, type Dialogs } from "./dialogs";
import { Context } from "./PanelParts";
import type { ChoiceQuestion, DialogDecision, DialogInfo, PermissionDetail, SessionInfo } from "./protocol";
import { keepFocus, pressOnce } from "./WaitingParts";

interface Pick {
  chosen: number[];
  /** "Something else" is ticked, with these words. */
  other: boolean;
  own: string;
}
interface Draft {
  reason: string;
  picks: Pick[];
}

/** What the user has ticked and written, by `dialogKey`: it outlives a closed panel. */
const drafts = new Map<string, Draft>();
/** The ones answered here. */
const answered = new Set<string>();

/** Its number alone starts over with rlyehd. */
export const dialogKey = (session: string, d: DialogInfo): string => `${session}:${d.at}:${d.id}`;
/** The user had begun to answer it here, and somebody else did. */
export const wasLost = (key: string): boolean =>
  !answered.has(key) && (drafts.get(key)?.reason.trim() || drafts.get(key)?.picks.some((p) => p.other || p.chosen.length > 0)) ? true : false;
/** Whether words are written in a dialog that still waits. Ticks are none. */
export const hasDialogText = (sessions: SessionInfo[], dialogs: Dialogs): boolean =>
  sessions.some((s) =>
    (dialogs.get(s.id) ?? []).some((d) => {
      const key = dialogKey(s.id, d);
      const draft = drafts.get(key);
      return !answered.has(key) && !!draft && [draft.reason, ...draft.picks.map((p) => p.own)].some((text) => text.trim() !== "");
    }),
  );

interface Props {
  session: string;
  dialog: DialogInfo;
  /** False just after the dialogs changed: a click was meant for what stood here before. */
  settled: boolean;
  onBusy: (busy: boolean) => void;
  /** Goes to the terminal. */
  onTerminal: () => void;
}

/** A dialog of Claude, answered here instead of in its terminal. */
export function DialogBlock({ session, dialog: d, settled, onBusy, onTerminal }: Props) {
  const key = dialogKey(session, d);
  const blank: Draft = { reason: "", picks: d.ask.kind === "choice" ? d.ask.questions.map(() => ({ chosen: [], other: false, own: "" })) : [] };
  const [draft, setDraft] = useState(() => drafts.get(key) ?? blank);
  const [failed, setFailed] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const busy = useRef(false);
  /** The user has had the end of it before them. */
  const [read, setRead] = useState(false);
  const change = (next: Draft) => {
    drafts.set(key, next);
    setDraft(next);
    setFailed(null);
  };

  const decide = async (decision: DialogDecision): Promise<void> => {
    if (busy.current || !settled) return;
    busy.current = true;
    setSending(true);
    setFailed(null);
    onBusy(true);
    answered.add(key);
    try {
      await answerDialog(session, d.id, decision);
      // It stays "on its way" until the service takes it off the list.
    } catch (e) {
      answered.delete(key);
      setFailed(isCreateError(e) ? e.message : String(e));
      busy.current = false;
      setSending(false);
    }
    onBusy(false);
  };
  const toTerminal = async () => {
    if (busy.current || !settled) return;
    await decide({ decision: "terminal" });
    onTerminal();
  };

  const reason = draft.reason.trim();
  const answers = d.ask.kind === "choice" ? d.ask.questions.map((q, i) => answerOf(q, draft.picks[i]!)) : [];
  const complete = answers.every((a) => a !== "");
  const deny = () => void decide(reason === "" ? { decision: "deny" } : { decision: "deny", reason });
  const choose = () => {
    if (complete) void decide({ decision: "choose", answers });
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !e.metaKey) return;
    // Nothing is ever allowed by a key alone.
    if (!e.repeat && !d.cut) {
      if (d.ask.kind === "choice") choose();
      else if (reason !== "") deny();
    }
    e.preventDefault();
    e.stopPropagation();
  };
  const press = (label: string, onClick: () => void, more: { primary?: boolean; disabled?: boolean; title?: string } = {}) => (
    <button
      type="button"
      className={more.primary ? "primary" : undefined}
      aria-disabled={sending || !settled}
      disabled={more.disabled}
      title={more.title}
      onMouseDown={keepFocus}
      onKeyDown={pressOnce}
      onClick={onClick}
    >
      {label}
    </button>
  );
  const terminal = (
    <button type="button" className="pill" aria-disabled={sending || !settled} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={() => void toTerminal()}>
      Answer in the terminal
    </button>
  );

  return (
    <section className={`dialog-block dialog-${d.ask.kind}`} aria-label={titleOf(d)} onKeyDown={onKeyDown}>
      <h2>{titleOf(d)}</h2>
      {d.background && <span className="wait-by">from a background agent</span>}
      {d.said !== null && <Context text={d.said} />}
      {d.ask.kind === "permission" ? (
        <>
          {d.ask.note !== null && <p className="panel-text">{d.ask.note}</p>}
          {d.ask.warnings.map((w) => (
            <p key={w} className="dialog-warning">
              {w}
            </p>
          ))}
          <Detail detail={d.ask.detail} onRead={() => setRead(true)} />
          {!read && !d.cut && <p className="dialog-more">Scroll down to read the rest.</p>}
        </>
      ) : (
        d.ask.questions.map((q, i) => (
          <Question
            key={i}
            question={q}
            pick={draft.picks[i]!}
            off={sending || d.cut}
            onPick={(pick) => change({ ...draft, picks: draft.picks.map((p, j) => (j === i ? pick : p)) })}
          />
        ))
      )}
      {d.cut && <p>Too long to show in full.</p>}
      {d.ask.kind === "permission" && !d.cut && (
        <label className="field">
          Why not?
          <textarea rows={2} maxLength={1000} value={draft.reason} readOnly={sending} onChange={(e) => change({ ...draft, reason: e.target.value })} />
        </label>
      )}
      {failed !== null && (
        <p role="alert" className="panel-failed">
          {failed}
        </p>
      )}
      <footer className="actions">
        {terminal}
        <span className="panel-gap" />
        {!d.cut &&
          (d.ask.kind === "permission" ? (
            <>
              {press("Deny", deny, reason === "" ? {} : { title: "⌘↩" })}
              {press("Allow", () => void decide({ decision: "allow" }), {
                primary: true,
                disabled: !read || reason !== "",
                title: !read ? "Read all of it first" : reason !== "" ? "Deny it with your reason, or clear that to allow" : undefined,
              })}
            </>
          ) : (
            press("Send", choose, { primary: true, disabled: !complete, title: "⌘↩" })
          ))}
      </footer>
    </section>
  );
}

const titleOf = (d: DialogInfo): string => (d.ask.kind === "permission" ? `Wants to use ${d.ask.tool}` : "Asks you to choose");

/** Empty: there is none yet. */
function answerOf(q: ChoiceQuestion, pick: Pick): string {
  const own = pick.own.trim();
  // Ticked without words, it isn't finished.
  if (pick.other && own === "") return "";
  const labels = q.options.filter((_, i) => pick.chosen.includes(i)).map((o) => o.label);
  return [...labels, ...(pick.other ? [own] : [])].join(", ");
}

/** All of what would be done, as it is. */
function Detail({ detail: d, onRead }: { detail: PermissionDetail; onRead: () => void }) {
  const box = useRef<HTMLPreElement>(null);
  // Its end is in view: macOS hides scroll bars, so nothing else would tell that there is more.
  const look = () => {
    const el = box.current!;
    if (el.scrollHeight - el.clientHeight - el.scrollTop <= 4) onRead();
  };
  useLayoutEffect(look, []);
  const code = (children: ReactNode) => (
    // Focusable, so that the keyboard can scroll it.
    <pre ref={box} className="dialog-detail" tabIndex={0} onScroll={look}>
      {children}
    </pre>
  );
  switch (d.kind) {
    case "command":
      return code(d.command);
    case "write":
      return (
        <>
          <p className="dialog-file">{d.file}</p>
          {code(d.content)}
        </>
      );
    case "edit":
      return (
        <>
          <p className="dialog-file">
            {d.file}
            {d.all && ", everywhere in the file"}
          </p>
          {code(
            diffLines(d.old, d.new).map((l, i) => (
              <span key={i} className={l.sign === "+" ? "diff-line diff-new" : "diff-line diff-old"}>{`${l.sign} ${l.text}`}</span>
            )),
          )}
        </>
      );
    case "other":
      return code(d.input);
  }
}

function Question({ question: q, pick, off, onPick }: { question: ChoiceQuestion; pick: Pick; off: boolean; onPick: (p: Pick) => void }) {
  const name = useId();
  const kind = q.multiple ? "checkbox" : "radio";
  const toggle = (i: number) => {
    if (!q.multiple) return onPick({ ...pick, chosen: [i], other: false });
    onPick({ ...pick, chosen: pick.chosen.includes(i) ? pick.chosen.filter((c) => c !== i) : [...pick.chosen, i] });
  };
  const other = (on: boolean, own: string) => onPick({ chosen: q.multiple ? pick.chosen : on ? [] : pick.chosen, other: on, own });
  return (
    <fieldset className="dialog-question" disabled={off}>
      <legend>{q.text}</legend>
      {q.options.map((o, i) => (
        <label key={i}>
          <input type={kind} name={name} checked={pick.chosen.includes(i)} onChange={() => toggle(i)} />
          <span>
            {o.label}
            {o.description !== null && <span className="dialog-description">{o.description}</span>}
          </span>
        </label>
      ))}
      <label>
        <input type={kind} name={name} checked={pick.other} onChange={() => other(q.multiple ? !pick.other : true, pick.own)} />
        <span>Something else</span>
      </label>
      <div className="field">
        <textarea aria-label={`Something else: ${q.text}`} rows={1} maxLength={1000} value={pick.own} onChange={(e) => other(e.target.value.trim() !== "", e.target.value)} />
      </div>
    </fieldset>
  );
}
