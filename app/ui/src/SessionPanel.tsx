import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { sendAnswer } from "./bridge";
import { DialogBlock, dialogKey, wasLost } from "./DialogBlock";
import { InlineMarkdown } from "./Markdown";
import { answerText, draftKey, drafts, plainAnswer, type AskerBlock, type PanelView, type Part } from "./panel";
import { Context, NotTyped, WrittenBy } from "./PanelParts";
import type { AskedQuestion, OpenQuestion, SessionInfo } from "./protocol";
import { SignoffWork } from "./SignoffWork";
import { useReply } from "./useReply";
import { AnsweredButton, DIM_WORDS, keepFocus, pressOnce } from "./WaitingParts";

/** So long after the dialogs changed, a click is meant for what stands there now. */
const SETTLE_MS = 500;

interface Props {
  session: SessionInfo;
  view: PanelView;
  parentName: string | null;
  /** The latest opening: `n` counts them, `byKey`: it takes the keyboard. */
  opened: { byKey: boolean; n: number };
  onClose: () => void;
  onOpenTerminal: (id: string) => void;
}

/** All that waits for the user in one session, and where they answer it. */
export function SessionPanel({ session: s, view, parentName, opened, onClose, onOpenTerminal }: Props) {
  const [busy, setBusy] = useState(0);
  const onBusy = useCallback((on: boolean) => setBusy((n) => n + (on ? 1 : -1)), []);
  const { ref, onFocus, onBlur } = usePanelFocus(opened);
  const { settled, lost } = useDialogChange(view.dialogs.map((d) => dialogKey(s.id, d)));
  const empty = view.blocks.length + view.work.length + view.dialog.length + view.dialogs.length === 0;
  const working = s.state === "working";

  const toTerminal = () => {
    // It would lie over the terminal's prompt.
    onClose();
    onOpenTerminal(s.id);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && busy === 0) onClose();
    // Else the app would switch to full-size, and the next words go into a terminal.
    else if (e.key !== "Escape" && (e.key !== "Enter" || !e.metaKey)) return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <aside ref={ref} tabIndex={-1} className="session-panel" aria-label={`Panel of ${s.name}`} data-no-drop onKeyDown={onKeyDown} onFocus={onFocus} onBlur={onBlur}>
      <header>
        <span className="panel-who">
          {s.name}
          {parentName !== null && ` · below ${parentName}`}
        </span>
        <button type="button" className="pill" disabled={busy > 0} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={toTerminal}>
          terminal
        </button>
        <button type="button" className="pill" aria-label="Close panel" disabled={busy > 0} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={onClose}>
          close
        </button>
      </header>
      {lost && <p className="panel-state">It no longer waits for an answer here.</p>}
      {view.dialogs.map((d) => (
        <WrittenBy key={dialogKey(s.id, d)} session={s}>
          <DialogBlock session={s.id} dialog={d} settled={settled} onBusy={onBusy} onTerminal={toTerminal} />
        </WrittenBy>
      ))}
      {view.dialog.length > 0 && (
        <section className="panel-block" aria-label="Needs you in the terminal">
          <h2>Needs you in the terminal</h2>
          {view.dialog.map((q, i) => (
            <div key={i}>
              <p className="panel-text">{q.text}</p>
              {(q.choices ?? []).length > 0 && (
                <ul>
                  {q.choices!.map((c, j) => (
                    <li key={j}>{c}</li>
                  ))}
                </ul>
              )}
            </div>
          ))}
          <footer className="actions">
            <button type="button" className="primary" disabled={busy > 0} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={toTerminal}>
              Answer in the terminal
            </button>
          </footer>
        </section>
      )}
      {view.blocks.map((b) => (
        <WrittenBy key={b.asker.id} session={b.asker}>
          <Questions block={b} foreign={b.asker.id !== s.id} panel={s.id} onBusy={onBusy} onOpenTerminal={onOpenTerminal} />
        </WrittenBy>
      ))}
      {view.work.map(({ asker, work, context }) => (
        <WrittenBy key={work.number} session={asker}>
          <SignoffWork session={asker} work={work} context={context} foreign={asker.id !== s.id} onBusy={onBusy} onOpenTerminal={onOpenTerminal} />
        </WrittenBy>
      ))}
      {empty && !working && view.report !== null && (
        <WrittenBy session={s}>
          <Context text={view.report} />
        </WrittenBy>
      )}
      {(empty || working) && <p className="panel-state">{working ? `${s.name} is working…` : "Nothing waits for you here."}</p>}
    </aside>
  );
}

/** What a change of the open dialogs means. `keys`: of those that are open. */
function useDialogChange(keys: string[]): { settled: boolean; lost: boolean } {
  const now = keys.join("\n");
  const [settledFor, setSettledFor] = useState<string | null>(null);
  /** The dialogs at the last render, and whether one that the user had begun to answer went without them. */
  const [seen, setSeen] = useState({ keys, now, lost: false });
  if (seen.now !== now) {
    const more = keys.some((k) => !seen.keys.includes(k));
    setSeen({ keys, now, lost: !more && seen.keys.some((k) => !keys.includes(k) && wasLost(k)) });
  }
  useEffect(() => {
    const timer = window.setTimeout(() => setSettledFor(now), SETTLE_MS);
    return () => window.clearTimeout(timer);
  }, [now]);
  return { settled: settledFor === now, lost: seen.lost };
}

/** Takes the keyboard if a key opened the panel, keeps it when what has it goes, and gives it back at the end. */
function usePanelFocus(opened: { byKey: boolean; n: number }) {
  const ref = useRef<HTMLElement>(null);
  /** The keyboard is in here. */
  const inside = useRef(false);
  /** What had it was answered: the next question is to get it. */
  const lost = useRef(false);
  const focusField = () => {
    const el = ref.current!;
    const dialog = el.querySelector(".dialog-block");
    // Not the field for a reason to deny: most are allowed.
    if (dialog?.matches(".dialog-permission")) return;
    (dialog?.querySelector<HTMLElement>("input:enabled") ?? el.querySelector<HTMLElement>("textarea:enabled:not(:read-only)"))?.focus();
  };

  useLayoutEffect(() => {
    const el = ref.current!;
    const before = document.activeElement;
    return () => {
      if (el.contains(document.activeElement) && before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  useLayoutEffect(() => {
    if (!opened.byKey) return;
    ref.current!.focus();
    focusField();
  }, [opened]);
  useLayoutEffect(() => {
    // An element that is taken away leaves the focus on the body, and sends no blur.
    if (inside.current && document.activeElement === document.body) {
      ref.current!.focus();
      lost.current = true;
    }
    if (lost.current) focusField();
  });

  const onFocus = (e: { target: EventTarget }) => {
    inside.current = true;
    if (e.target !== ref.current) lost.current = false;
  };
  const onBlur = (e: { target: EventTarget }) => {
    // When the whole window loses the focus, its element stays the active one.
    if (document.activeElement === e.target) return;
    inside.current = false;
    // The user went elsewhere: the next question isn't to fetch them back.
    lost.current = false;
  };
  return { ref, onFocus, onBlur };
}

interface QuestionsProps {
  block: AskerBlock;
  /** The panel is another session's. */
  foreign: boolean;
  /** Whose panel it is. */
  panel: string;
  onBusy: (busy: boolean) => void;
  onOpenTerminal: (id: string) => void;
}

/** What one session asks. The questions it registered are answered together, one in plain text by itself: those are two different lines. */
function Questions({ block: { asker, parts }, foreign, panel, onBusy, onOpenTerminal }: QuestionsProps) {
  const registered = parts.filter((p) => p.questions.length > 0);
  const plain = parts.find((p) => p.plain);
  const shared = { asker, onBusy, onOpenTerminal };
  return (
    <section className="panel-block" aria-label={`Questions from ${asker.name}`}>
      {foreign && <span className="wait-by">asked by {asker.name}</span>}
      {registered.length > 0 && <Answers {...shared} id={`${panel}:${asker.id}`} parts={registered.map((p) => ({ ...p, plain: null }))} />}
      {plain && (
        <Answers {...shared} id={`${panel}:${asker.id}:plain`} parts={[{ ...plain, context: registered.includes(plain) ? null : plain.context, questions: [] }]} />
      )}
    </section>
  );
}

/** `id`: of what is sent together. */
function Answers({ asker: s, id, parts, onBusy, onOpenTerminal }: Omit<QuestionsProps, "block" | "foreign" | "panel"> & { asker: SessionInfo; id: string; parts: Part[] }) {
  const keysOf = (list: (AskedQuestion | OpenQuestion)[]) => list.map((q) => draftKey(s.id, q));
  const open = keysOf(parts.flatMap((p) => [...p.questions, ...(p.plain ? [p.plain] : [])]));
  const { sending, failed, reply, forget } = useReply(id, onBusy, open);
  // Renders again, for the drafts.
  const [, setEdits] = useState(0);
  const draftOf = (q: AskedQuestion | OpenQuestion) => drafts.get(draftKey(s.id, q)) ?? "";
  const write = (q: AskedQuestion | OpenQuestion, text: string) => {
    drafts.set(draftKey(s.id, q), text);
    setEdits((n) => n + 1);
    forget();
  };
  const filled = parts
    .flatMap((p) => p.questions)
    .filter((q) => q.stage !== "writing" && draftOf(q).trim() !== "");
  const plain = parts.map((p) => p.plain).find((q) => q !== null && draftOf(q).trim() !== "") ?? null;
  const nothing = filled.length === 0 && plain === null;

  const send = async () => {
    if (nothing) return;
    const sent = plain ? [plain] : filled;
    const text = plain ? plainAnswer(draftOf(plain)) : answerText(filled.map((question) => ({ question, text: draftOf(question) })));
    const numbers = plain ? [] : filled.map((q) => q.number);
    if (await reply(s, keysOf(sent), (unsent) => sendAnswer(s.id, numbers, plain?.text ?? null, text, unsent))) {
      for (const key of keysOf(sent)) drafts.delete(key);
      setEdits((n) => n + 1);
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !e.metaKey) return;
    if (!e.repeat) void send();
    e.preventDefault();
    e.stopPropagation();
  };
  const field = (q: AskedQuestion | OpenQuestion, off = false) => (
    <textarea aria-label={`Answer: ${q.text}`} rows={2} maxLength={1000} placeholder="Your answer" value={draftOf(q)} disabled={off} readOnly={sending} onChange={(e) => write(q, e.target.value)} />
  );

  return (
    <div className="panel-answers field" onKeyDown={onKeyDown}>
      {/* One flat list by number: a question keeps its field, and the keyboard in it, when one above it goes. */}
      {parts.flatMap((p) => [
        ...(p.context === null ? [] : [<Context key={`message ${p.questions[p.questions.length - 1]?.number ?? "plain"}`} text={p.context} />]),
        ...p.questions.map((q) => (
          <div key={q.number} className={q.stage === "open" ? "panel-question" : "panel-question dim"}>
            <div className="panel-asked">
              <span className="asked-number">{q.number}</span>
              <span className="asked-text">
                <InlineMarkdown text={q.text} />
              </span>
              {q.stage !== "open" && <span className="wait-time">{DIM_WORDS[q.stage]}</span>}
              <AnsweredButton session={s.id} number={q.number} text={q.text} />
            </div>
            {field(q, q.stage === "writing")}
          </div>
        )),
        ...(p.plain === null
          ? []
          : [
              <div key="plain" className="panel-question">
                <div className="panel-asked">
                  <span className="asked-text">
                    <InlineMarkdown text={p.plain.text} />
                  </span>
                  <AnsweredButton session={s.id} number={null} text={p.plain.text} />
                </div>
                {field(p.plain)}
              </div>,
            ]),
      ])}
      {failed !== null && <NotTyped why={failed} onOpenTerminal={() => onOpenTerminal(s.id)} />}
      <footer className="actions">
        <button type="button" className="primary" aria-disabled={sending} disabled={nothing} title="⌘↩" onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={() => void send()}>
          Send
        </button>
      </footer>
    </div>
  );
}
