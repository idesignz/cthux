import { useEffect, useRef, useState, type FormEvent } from "react";
import type { IssueInfo, SessionInfo, SubIssueInfo, SubIssueList } from "./protocol";
import { useFormDialog } from "./useFormDialog";

interface Failure {
  key: string;
  why: string;
}

interface Props {
  issue: IssueInfo;
  list: SubIssueList;
  /** The orchestrator they go below; null: a new one is made. */
  lead: SessionInfo | null;
  /** The session that has a sub-issue already. */
  workerOn: (key: string) => SessionInfo | null;
  /** Makes the orchestrator, for these sub-issues. Rejects with an `Error` that says why it can't. */
  onLead: (keys: string[]) => Promise<SessionInfo>;
  /** Starts one below it. Rejects as `onLead` does. */
  onChild: (issue: IssueInfo, lead: SessionInfo) => Promise<void>;
  /** All of them have started. Not called once the dialog is hidden. */
  onDone: (lead: SessionInfo) => void;
  /** Once at the end if the dialog is hidden by then: what couldn't be started. */
  onLateError: (failed: Failure[]) => void;
  /** Rather one session that suggests how to split the issue. */
  onOneSession: () => void;
  onClose: () => void;
}

type Progress = { state: "starting" | "started" } | { state: "failed"; why: string };

const whyOf = (e: unknown) => (e instanceof Error ? e.message : String(e));
const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

function About({ sub }: { sub: SubIssueInfo }) {
  if (sub.about) return <span className="sub-about">{sub.about}</span>;
  if (sub.writing) return <span className="sub-about pending">Writing…</span>;
  return sub.start ? <span className="sub-about">“{sub.start}”</span> : null;
}

/** Which of an issue's sub-issues start now, each in a session of its own below one orchestrator. */
export function SubIssueDialog({ issue, list, lead: given, workerOn, onLead, onChild, onDone, onLateError, onOneSession, onClose }: Props) {
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());
  const [progress, setProgress] = useState<ReadonlyMap<string, Progress>>(new Map());
  /** The one made here. */
  const [made, setMade] = useState<SessionInfo | null>(null);
  const [leadError, setLeadError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { hidden, closing, overlay } = useFormDialog(busy, onClose);
  const formRef = useRef<HTMLFormElement>(null);
  const allRef = useRef<HTMLInputElement>(null);

  // On no control: you may still be typing when it opens.
  useEffect(() => formRef.current?.focus(), []);

  const lead = made ?? given;
  const started = (key: string) => progress.get(key)?.state === "started";
  const free = list.issues.filter(({ issue: { key } }) => !started(key) && !workerOn(key)).map((s) => s.issue);
  const chosen = free.filter((i) => ticked.has(i.key));
  const all = free.length > 0 && chosen.length === free.length;
  const touched = busy || made !== null || progress.size > 0;
  useEffect(() => {
    allRef.current!.indeterminate = chosen.length > 0 && !all;
  });

  const tick = (keys: string[], on: boolean) =>
    setTicked((now) => {
      const next = new Set(now);
      for (const k of keys) on ? next.add(k) : next.delete(k);
      return next;
    });

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy || chosen.length === 0) return;
    setBusy(true);
    setLeadError(null);
    const report = (key: string, p: Progress) => setProgress((now) => new Map(now).set(key, p));
    let at = lead;
    if (!at) {
      try {
        at = await onLead(chosen.map((i) => i.key));
        setMade(at);
      } catch (x) {
        if (hidden.current) onLateError([{ key: issue.key, why: whyOf(x) }]);
        setLeadError(whyOf(x));
        return setBusy(false);
      }
    }
    const failed: Failure[] = [];
    for (const i of chosen) {
      report(i.key, { state: "starting" });
      try {
        await onChild(i, at);
        report(i.key, { state: "started" });
      } catch (x) {
        const why = whyOf(x);
        failed.push({ key: i.key, why });
        report(i.key, { state: "failed", why });
      }
    }
    setBusy(false);
    if (hidden.current) {
      if (failed.length > 0) onLateError(failed);
    } else if (failed.length === 0) onDone(at);
  }

  return (
    <div className="overlay" {...overlay}>
      <form className="dialog wide sub-issues-dialog" role="dialog" aria-modal="true" aria-label={`Start sub-issues of ${issue.key}`} tabIndex={-1} ref={formRef} onSubmit={submit}>
        <h2>Start sub-issues of {issue.key}</h2>
        <p className="sub-parent">{issue.title}</p>
        <p className="more">{lead ? `Below ${lead.name}` : "Below a new orchestrator"}</p>
        <label className="sub-all">
          <input ref={allRef} type="checkbox" checked={all} disabled={busy || free.length === 0} onChange={() => tick(free.map((i) => i.key), !all)} />
          Select all
        </label>
        <ul className="sub-list">
          {list.issues.map((sub) => {
            const { key, title, status, subs } = sub.issue;
            const worker = started(key) ? null : workerOn(key);
            const now = progress.get(key);
            const below = subs ? subs.total - subs.done : 0;
            return (
              <li key={key}>
                <label>
                  <input
                    type="checkbox"
                    checked={started(key) || (!worker && ticked.has(key))}
                    disabled={busy || started(key) || worker !== null}
                    onChange={(e) => tick([key], e.target.checked)}
                  />
                  <span className="sub-text">
                    <span className="sub-title">
                      <span className="issue-num">{key}</span> {title}
                    </span>
                    <About sub={sub} />
                  </span>
                  <span className="sub-facts">
                    {status && <span>{status}</span>}
                    {below > 0 && <span>{count(below, "open sub-issue")}</span>}
                    {worker && now?.state !== "starting" && <span>in {worker.name}</span>}
                  </span>
                </label>
                <div role="status">
                  {now?.state === "starting" && <span>Starting…</span>}
                  {now?.state === "started" && <span>Started</span>}
                  {now?.state === "failed" && <span className="error">{now.why}</span>}
                </div>
              </li>
            );
          })}
        </ul>
        {list.elsewhere > 0 && <p className="more">{list.elsewhere === 1 ? "1 more is in another project." : `${list.elsewhere} more are in other projects.`}</p>}
        {leadError && <p className="error">Couldn't start the orchestrator: {leadError}</p>}
        <div className="actions">
          <button type="button" className="sub-one" disabled={touched} onClick={onOneSession}>
            One session for all
          </button>
          <button type="button" {...closing} />
          <button type="submit" className="primary" disabled={busy || chosen.length === 0}>
            {busy ? "Starting…" : chosen.length === 0 ? "Start" : `Start ${count(chosen.length, "session")}`}
          </button>
        </div>
      </form>
    </div>
  );
}
