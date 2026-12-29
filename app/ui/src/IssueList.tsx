import { memo, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent } from "react";
import { listIssues } from "./bridge";
import type { Briefs } from "./briefs";
import { ISSUES_FOLD, loadFold, saveFold } from "./folds";
import { issueRows, problemText, type IssueRow } from "./issues";
import { OrchestratorMark } from "./OrchestratorBadge";
import { SectionFold } from "./SectionFold";
import { DEFAULT_WORKSPACE_ID, type IssueInfo, type IssueProblem, type SessionInfo, type WorkspaceInfo } from "./protocol";

/** localStorage: the folded-open parents of a workspace, as a JSON list of issue keys. */
const openKey = (ws: string) => `cthux.issues.open.${ws}`;
const RELOAD_MS = 120_000;

function loadOpen(ws: string): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(openKey(ws)) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** What a workspace's last answers left: the list, and why the latest one wasn't good. */
type Entry = { issues: IssueInfo[]; more: boolean; loadedAt: number | null; problem: IssueProblem | null; answered: boolean };
const FRESH: Entry = { issues: [], more: false, loadedAt: null, problem: null, answered: false };

type Props = {
  workspace: WorkspaceInfo;
  sessions: SessionInfo[];
  briefs: Briefs;
  /** A session's "in <session>": select it and open its brief. */
  onShow: (sessionId: string) => void;
  /** A press on a row (not on its buttons), which may become a drag of its issue. */
  onPress: (e: PointerEvent, issue: IssueInfo) => void;
};

/** The selected workspace's open issues: search, fold, reload, and who works on what. */
export function IssueList({ workspace, sessions, briefs, onShow, onPress }: Props) {
  const ws = workspace.id;
  const [entries, setEntries] = useState<Record<string, Entry>>({});
  const [loading, setLoading] = useState<Record<string, boolean>>({});
  const [opens, setOpens] = useState<Record<string, string[]>>({});
  const [search, setSearch] = useState("");
  const [folded, setFolded] = useState(() => loadFold(ISSUES_FOLD));
  const fold = () => {
    saveFold(ISSUES_FOLD, !folded);
    setFolded(!folded);
  };
  /** The running request of each workspace, and when the last one began. */
  const inflight = useRef(new Map<string, Promise<void>>());
  const startedAt = useRef(new Map<string, number>());
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);

  const load = useCallback((id: string): Promise<void> => {
    const running = inflight.current.get(id);
    if (running) return running;
    startedAt.current.set(id, Date.now());
    setLoading((l) => ({ ...l, [id]: true }));
    const finish = (apply: (e: Entry) => Entry) => {
      inflight.current.delete(id);
      if (!alive.current) return;
      setEntries((m) => ({ ...m, [id]: apply(m[id] ?? FRESH) }));
      setLoading((l) => ({ ...l, [id]: false }));
    };
    const p = listIssues(id).then(
      (l) =>
        finish((e) =>
          l.problem
            ? { ...e, problem: l.problem, answered: true }
            : { issues: l.issues ?? [], more: l.more ?? false, loadedAt: Date.now(), problem: null, answered: true },
        ),
      (err: unknown) => {
        console.warn("cthux: list_issues:", err);
        finish((e) => ({ ...e, problem: "failed", answered: true }));
      },
    );
    inflight.current.set(id, p);
    return p;
  }, []);

  useEffect(() => setSearch(""), [ws]);
  // On selecting a workspace, and every two minutes while the window is
  // visible. Folded, not at all; unfolded again, only what is that old.
  const loadedFor = useRef<string | null>(null);
  useEffect(() => {
    if (folded) return;
    const old = () => Date.now() - (startedAt.current.get(ws) ?? 0) > RELOAD_MS;
    if (loadedFor.current !== ws || old()) void load(ws);
    loadedFor.current = ws;
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void load(ws);
    }, RELOAD_MS);
    const onVisible = () => {
      if (document.visibilityState !== "visible") return;
      if (old()) void load(ws);
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [ws, load, folded]);

  const entry = entries[ws] ?? FRESH;
  const busy = loading[ws] === true;
  const open = useMemo(() => new Set(opens[ws] ?? loadOpen(ws)), [opens, ws]);
  const here = useMemo(() => sessions.filter((s) => (s.workspace ?? DEFAULT_WORKSPACE_ID) === ws), [sessions, ws]);
  const rows = useMemo(() => issueRows(entry.issues, open, search, briefs, here), [entry.issues, open, search, briefs, here]);

  // Stable, so a row renders again only when its own data changes.
  const latest = useRef({ open, ws, onShow, onPress });
  latest.current = { open, ws, onShow, onPress };
  const toggle = useCallback((key: string) => {
    const { open, ws } = latest.current;
    const next = new Set(open);
    if (!next.delete(key)) next.add(key);
    const ids = [...next];
    localStorage.setItem(openKey(ws), JSON.stringify(ids));
    setOpens((m) => ({ ...m, [ws]: ids }));
  }, []);
  const show = useCallback((id: string) => latest.current.onShow(id), []);
  const press = useCallback((e: PointerEvent, issue: IssueInfo) => latest.current.onPress(e, issue), []);
  const onSearchKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape" && search !== "") {
      e.preventDefault();
      setSearch("");
    }
  };

  return (
    <section
      className={folded ? "issues folded" : "issues"}
      aria-label="Issues"
      // For the least height: no more than the rows need, one line for a hint.
      style={{ "--rows": Math.max(rows.length, 1) } as CSSProperties}
    >
      <div className="issues-head">
        <SectionFold label="Issues" folded={folded} onToggle={fold} />
        {!folded && entry.answered && (entry.problem === null || entry.issues.length > 0) && (
          <span className="issues-count">
            {entry.issues.length}
            {entry.more ? "+" : ""} open
          </span>
        )}
        {!folded && (
          <button
            type="button"
            className="issues-reload"
            aria-label="Refresh issues"
            title="Refresh issues"
            aria-busy={busy}
            disabled={busy}
            onClick={() => void load(ws)}
          >
            ⟳
          </button>
        )}
      </div>
      {!folded && (
        <>
          <input
            type="search"
            className="issues-search"
            aria-label="Search issues"
            placeholder="Search number or title"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={onSearchKey}
          />
          {entry.problem && <p className="hint issues-problem">{problemText(entry.problem, entry.loadedAt)}</p>}
          <ul className="issues-rows">
            {rows.map((r) => (
              <Row key={r.issue.key} row={r} onToggle={toggle} onShow={show} onPress={press} />
            ))}
          </ul>
          {rows.length === 0 &&
            (!entry.answered ? (
              <p className="hint">Loading issues…</p>
            ) : entry.problem !== null && entry.issues.length === 0 ? null : entry.issues.length === 0 ? (
              <p className="hint">No open issues.</p>
            ) : (
              <p className="hint">No match.</p>
            ))}
        </>
      )}
    </section>
  );
}

type RowProps = {
  row: IssueRow;
  onToggle: (key: string) => void;
  onShow: (sessionId: string) => void;
  onPress: (e: PointerEvent, issue: IssueInfo) => void;
};

const onButton = (e: MouseEvent) => e.target instanceof Element && e.target.closest("button") !== null;

/** What a row shows of the sessions working on it. */
const who = (r: IssueRow) => r.sessions.map((s) => `${s.id}\0${s.name}\0${s.orchestrator}`).join("\n");

/** One line of the list; it renders again only when its issue, folding or sessions change. */
const Row = memo(
  function Row({ row: r, onToggle, onShow, onPress }: RowProps) {
    const { issue } = r;
    const number = issue.key.startsWith("#") ? issue.key : `#${issue.key}`;
    return (
      <li
        className={`issue-row${r.sub ? " sub" : ""}`}
        title={`${issue.title}\nDrag onto a session to start it there.`}
        onPointerDown={(e) => {
          if (!onButton(e)) onPress(e.nativeEvent, issue);
        }}
        // A terminal in use keeps the keyboard, and a drag selects no text.
        onMouseDown={(e) => {
          if (!onButton(e)) e.preventDefault();
        }}
      >
        {!r.sub &&
          (r.folded === null ? (
            <span className="issue-fold" />
          ) : (
            <button type="button" className="issue-fold" aria-expanded={!r.folded} aria-label={`Sub-issues of ${number}`} onClick={() => onToggle(issue.key)}>
              <span className="chevron" />
            </button>
          ))}
        <span className="issue-num">{number}</span>
        <span className="issue-body">
          <span className="issue-title">{issue.title}</span>
          {r.sessions.length > 0 && (
            <span className="issue-in">
              in{" "}
              {r.sessions.map((s, i) => (
                <span key={s.id}>
                  {i > 0 && ", "}
                  {s.orchestrator && <OrchestratorMark />}
                  <button
                    type="button"
                    className="issue-session"
                    aria-label={`in ${s.name}`}
                    // The press moves no focus: a terminal in use keeps the keyboard.
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => onShow(s.id)}
                  >
                    {s.name}
                  </button>
                </span>
              ))}
            </span>
          )}
        </span>
        {issue.subs && !r.sub && (
          <span className="issue-prog">
            {issue.subs.done}/{issue.subs.total}
          </span>
        )}
      </li>
    );
  },
  (a, b) =>
    a.row.issue === b.row.issue &&
    a.row.sub === b.row.sub &&
    a.row.folded === b.row.folded &&
    who(a.row) === who(b.row) &&
    a.onToggle === b.onToggle &&
    a.onShow === b.onShow &&
    a.onPress === b.onPress,
);
