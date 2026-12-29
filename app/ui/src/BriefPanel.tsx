import { createContext, useContext, useState, type MouseEvent, type ReactNode } from "react";
import { acceptSuggestion, dismissSuggestion, openAppleIntelligence, openLink, refreshBrief, unlinkIssue } from "./bridge";
import { appleHelp, questionsOf, quoteEnd, soFar, writtenBy, type BriefView, type ChildRow } from "./briefs";
import { labelTime } from "./edgePath";
import { PANEL_WIDTH } from "./MessagePanel";
import { PanelContext } from "./panel";
import type { Brief, Question, Report, SessionInfo } from "./protocol";
import { shownState, STATE_WORDS } from "./sessions";
import { StatusEye } from "./StatusEye";
import { byKey, pressOnce } from "./WaitingParts";

/** What the cards need about briefs: whose there are, and which one is open. */
export const BriefsContext = createContext<{
  view: (id: string) => BriefView | null;
  openId: string | null;
  open: (id: string | null) => void;
}>({ view: () => null, openId: null, open: () => {} });

/** Why Apple's model can't write the briefs, if it is to; null: it can, or Claude writes them. */
export const AppleContext = createContext<{ problem: string | null; openSettings: () => void }>({ problem: null, openSettings: () => {} });

const logErr = (what: string) => (e: unknown) => console.warn(`cthux: ${what}:`, e);
const refresh = (id: string) => void refreshBrief(id).catch(logErr("refresh_brief"));
const unlink = (id: string) => void unlinkIssue(id).catch(logErr("unlink_issue"));
const accept = (id: string) => void acceptSuggestion(id).catch(logErr("accept_suggestion"));
const dismiss = (id: string) => void dismissSuggestion(id).catch(logErr("dismiss_suggestion"));

/** `14:03`, or `22 Dec` when it wasn't today, as of this render. */
const when = (at: number) => labelTime(at, Date.now());

/** A press on a button leaves the keyboard where it is; one on text selects it. */
const keepKeyboard = (e: MouseEvent) => {
  if (e.target instanceof Element && e.target.closest("button")) e.preventDefault();
};

interface Props {
  session: SessionInfo;
  /** Null: neither the session nor a child of it has a brief. */
  view: BriefView | null;
  onClose: () => void;
  /** A child's row was clicked: show its brief. Only that: selecting it would take the keyboard from the terminal in use. */
  onShow: (id: string) => void;
  onOpenTerminal: (id: string) => void;
}

/** What a session works on, at the right of the canvas or over a full-size terminal. Everything in it is plain text. */
export function BriefPanel({ session: s, view, onClose, onShow, onOpenTerminal }: Props) {
  const b = view?.brief ?? null;
  const shown = shownState(s);
  const questions = questionsOf(s, b);
  const openTerminal = (
    <button type="button" className="pill" onClick={() => onOpenTerminal(s.id)}>
      open terminal
    </button>
  );
  return (
    <aside className="brief-panel" style={{ width: PANEL_WIDTH }} aria-label="Brief" data-no-drop onMouseDown={keepKeyboard}>
      <header className="brief-head">
        <div className="brief-who">
          <StatusEye state={shown} />
          <span className="brief-name">{s.name}</span>
          <span className="brief-state">
            {" · "}
            <span className={shown === "needs_you" ? "needs-you" : undefined}>{STATE_WORDS[shown]}</span>
          </span>
          <button type="button" className="pill" onClick={onClose}>
            close
          </button>
        </div>
        {view && <h2>{b?.issue ? <IssueTitle issue={b.issue} /> : (b?.name ?? s.name)}</h2>}
      </header>
      {/* Another session starts at the top, its report folded. */}
      <div className="brief-body" key={s.id}>
        {view === null && <p className="brief-none">No task yet.</p>}
        {b?.not_picked_up && (
          <div className="brief-note">
            <p>{s.name} hasn't picked this up yet</p>
            {openTerminal}
          </div>
        )}
        {b?.suggestion && (
          <div className="brief-note" title={b.suggestion.issue.title}>
            <p>{b.suggestion.switch ? `Now on ${b.suggestion.issue.key}?` : `Mentions ${b.suggestion.issue.key}. Link it?`}</p>
            <span className="brief-actions">
              <button type="button" className="pill" onClick={() => accept(s.id)}>
                {b.suggestion.switch ? "switch" : "link"}
              </button>
              <button type="button" className="pill" title={`Don't suggest ${b.suggestion.issue.key} here again`} onClick={() => dismiss(s.id)}>
                dismiss
              </button>
            </span>
          </div>
        )}
        {questions.length > 0 && <NeedsYou session={s.id} questions={questions} />}
        {b && <About brief={b} />}
        {b?.report && <Now session={s} report={b.report} subs={b.issue?.subs ?? null} />}
        {view && view.children.length > 0 && <Sessions rows={view.children} onShow={onShow} />}
        {b && (b.done.length > 0 || b.next.length > 0 ? (
          <>
            <Points title="Done" points={b.done} />
            <Points title="Next" points={b.next} />
          </>
        ) : (
          <SoFar lines={soFar(b)} />
        ))}
      </div>
      <footer className="brief-foot">
        {b?.written_at != null && <span title={writtenBy(b) || undefined}>Written {when(b.written_at)}</span>}
        <span className="brief-actions">
          {b && (
            <button type="button" className="pill" aria-busy={b.writing} onClick={() => refresh(s.id)}>
              refresh
            </button>
          )}
          {b?.issue && (
            <button type="button" className="pill" title={`Remove the link to ${b.issue.key}. The session keeps running.`} onClick={() => unlink(s.id)}>
              unlink
            </button>
          )}
          {openTerminal}
        </span>
      </footer>
    </aside>
  );
}

/** Not an `<a>`: the window must never navigate to it. */
function IssueTitle({ issue }: { issue: NonNullable<Brief["issue"]> }) {
  return (
    <>
      <button type="button" role="link" className="brief-link" title={issue.url} onClick={() => openLink(issue.url)}>
        {issue.key} ↗
      </button>{" "}
      {!issue.open && <span className="brief-closed">closed</span>}
      {!issue.open && " "}
      {issue.title}
    </>
  );
}

function Part({ title, className, children }: { title: string; className?: string; children: ReactNode }) {
  return (
    <section className={className ? `brief-part ${className}` : "brief-part"}>
      <h3>{title}</h3>
      {children}
    </section>
  );
}

/** Word for word; the answer is given in the session's panel. */
function NeedsYou({ session, questions }: { session: string; questions: Question[] }) {
  const { answer } = useContext(PanelContext);
  return (
    <Part title="Needs you" className="brief-needs">
      {questions.map((q, i) => (
        <div key={i} className="brief-question">
          <p>{q.text}</p>
          {q.choices && q.choices.length > 0 && (
            <ul>
              {q.choices.map((c, j) => (
                <li key={j}>{c}</li>
              ))}
            </ul>
          )}
        </div>
      ))}
      <button type="button" className="pill" onKeyDown={pressOnce} onClick={(e) => answer(session, byKey(e))}>
        Answer
      </button>
    </Part>
  );
}

function About({ brief: b }: { brief: Brief }) {
  const apple = useContext(AppleContext);
  const reading = b.writing && b.about === null;
  const help = b.about === null && !reading ? appleHelp(apple.problem) : null;
  if (help) {
    return (
      <Part title="What it's about">
        <p className="brief-dim">{apple.problem} It writes this summary.</p>
        <div className="brief-ways">
          {help === "turn-on" && (
            <button type="button" className="pill" onClick={() => void openAppleIntelligence().catch(logErr("open_apple_intelligence"))}>
              open System Settings
            </button>
          )}
          <button type="button" className="pill" onClick={apple.openSettings}>
            choose Claude instead
          </button>
        </div>
      </Part>
    );
  }
  if (b.about === null && !reading && !b.failed) return null;
  return (
    <Part title="What it's about">
      {b.about !== null && <p>{b.about}</p>}
      {reading && <p className="brief-dim">{b.issue ? "Reading the issue…" : "Reading the task…"}</p>}
      {b.failed && (
        <p className="brief-dim">
          Couldn't write the summary{" "}
          <button type="button" className="link" onClick={() => refresh(b.session)}>
            try again
          </button>
        </p>
      )}
    </Part>
  );
}

/** The end of the latest report in its own words, below the issue's progress and what the session is doing. */
function Now({ session: s, report, subs }: { session: SessionInfo; report: Report; subs: { done: number; total: number } | null }) {
  const [all, setAll] = useState(false);
  const { quote, cut } = quoteEnd(report.text);
  return (
    <Part title="Now">
      {subs && subs.total > 0 && (
        <p>
          {subs.done} of {subs.total} sub-issues closed
        </p>
      )}
      {s.state === "working" && s.activity && <p className="brief-activity">{s.activity}</p>}
      <blockquote>{all && cut ? report.text : quote}</blockquote>
      <p className="brief-when">
        last report, {when(report.at)}
        {cut && (
          <>
            {" · "}
            <button type="button" className="link" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? "show less" : "show all"}
            </button>
          </>
        )}
      </p>
    </Part>
  );
}

function Sessions({ rows, onShow }: { rows: ChildRow[]; onShow: (id: string) => void }) {
  return (
    <Part title="Sessions">
      {rows.map(({ session: s, label, line }) => {
        // Without an issue or a task, the label is the name already.
        const name = label === s.name ? "" : s.name;
        return (
          <button key={s.id} type="button" className="brief-kid" onClick={() => onShow(s.id)}>
            <StatusEye state={shownState(s)} label={STATE_WORDS[shownState(s)]} />
            <span className="brief-kid-text">
              <span>{label}</span>
              {(name || line) && (
                <small title={[name, line].filter(Boolean).join(" · ")}>
                  {name}
                  {name && line && " · "}
                  <span className={shownState(s) === "needs_you" ? "needs-you" : undefined}>{line}</span>
                </small>
              )}
            </span>
          </button>
        );
      })}
    </Part>
  );
}

function SoFar({ lines }: { lines: Report[] }) {
  if (lines.length === 0) return null;
  return (
    <Part title="So far">
      <ul className="brief-log">
        {lines.map((r, i) => (
          <li key={i}>
            <time>{when(r.at)}</time> <span>{r.text}</span>
          </li>
        ))}
      </ul>
    </Part>
  );
}

function Points({ title, points }: { title: string; points: string[] }) {
  if (points.length === 0) return null;
  return (
    <Part title={title}>
      <ul>
        {points.map((p, i) => (
          <li key={i}>{p}</li>
        ))}
      </ul>
    </Part>
  );
}
