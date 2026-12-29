import { useContext } from "react";
import type { AskedQuestion, SessionInfo } from "./protocol";
import { PanelContext } from "./panel";
import { askedLine, isWork } from "./signoff";
import { subjectOf } from "./waiting";
import { AnsweredButton, byKey, DIM_WORDS, keepFocus, pressOnce, useRowFocus } from "./WaitingParts";

interface Props {
  session: SessionInfo;
  /** Every session: another one's question may be about this one. */
  sessions: SessionInfo[];
  /** Gives the keyboard to the terminal below. */
  focusTerminal: () => void;
  className?: string;
}

const shown = (q: AskedQuestion) => q.stage !== "writing";

/** Above a session's terminal: the open questions it registered, and those that others registered about it. */
export function AskedBar({ session: s, sessions, focusTerminal, className }: Props) {
  const rowFocus = useRowFocus([".wait-close"], focusTerminal);
  const { open } = useContext(PanelContext);
  const own = s.asked.filter(shown);
  const about = sessions
    .filter((o) => o.id !== s.id)
    .flatMap((asker) => asker.asked.filter((q) => shown(q) && q.about === s.id).map((q) => ({ q, asker })))
    .sort((a, b) => a.q.at - b.q.at || a.q.number - b.q.number);
  if (own.length + about.length === 0) return null;
  return (
    <section {...rowFocus} className={className ? `asked-bar ${className}` : "asked-bar"} aria-label="Open questions" onMouseDown={keepFocus}>
      <ul>
        {own.map((q) => (
          <li key={q.number} data-key={q.number} className={rowClass(q)}>
            <button type="button" className="asked-by" title="Answer" onKeyDown={pressOnce} onClick={(e) => open(subjectOf(sessions, s, q).id, byKey(e))}>
              <Question q={q} />
            </button>
            {isWork(q) ? (
              <button type="button" className="pill" aria-label={`Try it: ${q.text}`} onKeyDown={pressOnce} onClick={(e) => open(subjectOf(sessions, s, q).id, byKey(e))}>
                Try it
              </button>
            ) : (
              <AnsweredButton session={s.id} number={q.number} text={q.text} />
            )}
          </li>
        ))}
        {about.map(({ q, asker }) => (
          <li key={q.number} data-key={q.number} className={rowClass(q)}>
            <button type="button" className="asked-by" title="Answer" onKeyDown={pressOnce} onClick={(e) => open(s.id, byKey(e))}>
              <Question q={q} by={asker.name} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

const rowClass = (q: AskedQuestion) => (q.stage === "replied" ? "asked-row dim" : "asked-row");

function Question({ q, by }: { q: AskedQuestion; by?: string }) {
  return (
    <>
      <span className="asked-number">{q.number}</span>
      <span className="asked-text">{askedLine(q)}</span>
      {by !== undefined && <span className="wait-by">asked by {by}</span>}
      {q.stage === "replied" && <span className="wait-time">{DIM_WORDS.replied}</span>}
    </>
  );
}
