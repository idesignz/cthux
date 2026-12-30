import { memo, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent } from "react";
import { listIssues } from "./bridge";
import type { Briefs } from "./briefs";
import { ISSUES_FOLD, loadFold, saveFold } from "./folds";
import { issueRows, problemText, sourceId, sourceOf, type IssueRow } from "./issues";
import { OrchestratorMark } from "./OrchestratorBadge";
import { SectionFold } from "./SectionFold";
import { DEFAULT_WORKSPACE_ID, type IssueInfo, type IssueProblem, type SessionInfo, type WorkspaceInfo } from "./protocol";

/** localStorage: the folded-open parents of a place (`placeOf`), as a JSON list of issue keys. */
const openKey = (at: string) => `cthux.issues.open.${at}`;
const RELOAD_MS = 120_000;

function loadOpen(ws: string): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(openKey(ws)) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** What the lists are kept by: a workspace and its source, so that an answer of its last source shows nowhere. */
const placeOf = (w: WorkspaceInfo) => (sourceOf(w).tracker === "github" ? w.id : `${w.id}.${sourceId(sourceOf(w))}`);

/** What a place's last answers left: the list, and why the latest one wasn't good. */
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
  /** Choose where the workspace's issues come from. */
  onSource: (workspace: string) => void;
  onSettings: () => void;
  /** Changes when the Linear key has. */
  linearAt: number;
};

/** The selected workspace's open issues: search, fold, reload, and who works on what. */
export function IssueList({ workspace, sessions, briefs, onShow, onPress, onSource, onSettings, linearAt }: Props) {
  const ws = workspace.id;
  const source = sourceOf(workspace);
  const at = placeOf(workspace);
  const [entries, setEntries] = useState<Record<string, Entry>>({});
  const [loading, setLoading] = useState<Record<string, boolean>>({});
  const [opens, setOpens] = useState<Record<string, string[]>>({});
  const [search, setSearch] = useState("");
  const [folded, setFolded] = useState(() => loadFold(ISSUES_FOLD));
  const fold = () => {
    saveFold(ISSUES_FOLD, !folded);
    setFolded(!folded);
  };
  /** The running request of each place, and when the last one began. */
  const inflight = useRef(new Map<string, Promise<void>>());
  const startedAt = useRef(new Map<string, number>());
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);

  const load = useCallback((workspace: string, id: string, asked = false): Promise<void> => {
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
    const p = listIssues(workspace, asked).then(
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

  useEffect(() => setSearch(""), [at]);
  // On selecting a workspace, and every two minutes while the window is
  // visible. Folded, not at all; unfolded again, only what is that old.
  const loadedFor = useRef<string | null>(null);
  useEffect(() => {
    if (folded) return;
    const old = () => Date.now() - (startedAt.current.get(at) ?? 0) > RELOAD_MS;
    if (loadedFor.current !== at || old()) void load(ws, at);
    loadedFor.current = at;
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void load(ws, at);
    }, RELOAD_MS);
    const onVisible = () => {
      if (document.visibilityState !== "visible") return;
      if (old()) void load(ws, at);
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [ws, at, load, folded]);
  const keyAt = useRef(linearAt);
  useEffect(() => {
    if (keyAt.current === linearAt) return;
    keyAt.current = linearAt;
    // What was read with the last key is out of date in every workspace.
    startedAt.current.clear();
    // A request under way may still have the last key.
    if (source.tracker === "linear" && !folded) void (inflight.current.get(at) ?? Promise.resolve()).then(() => load(ws, at));
  }, [linearAt, source.tracker, folded, ws, at, load]);

  const entry = entries[at] ?? FRESH;
  const busy = loading[at] === true;
  const open = useMemo(() => new Set(opens[at] ?? loadOpen(at)), [opens, at]);
  const here = useMemo(() => sessions.filter((s) => (s.workspace ?? DEFAULT_WORKSPACE_ID) === ws), [sessions, ws]);
  const rows = useMemo(() => issueRows(entry.issues, open, search, briefs, here), [entry.issues, open, search, briefs, here]);

  // Stable, so a row renders again only when its own data changes.
  const latest = useRef({ open, at, onShow, onPress });
  latest.current = { open, at, onShow, onPress };
  const toggle = useCallback((key: string) => {
    const { open, at } = latest.current;
    const next = new Set(open);
    if (!next.delete(key)) next.add(key);
    const ids = [...next];
    localStorage.setItem(openKey(at), JSON.stringify(ids));
    setOpens((m) => ({ ...m, [at]: ids }));
  }, []);
  const show = useCallback((id: string) => latest.current.onShow(id), []);
  const press = useCallback((e: PointerEvent, issue: IssueInfo) => latest.current.onPress(e, issue), []);
  const onSearchKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape" && search !== "") {
      e.preventDefault();
      setSearch("");
    }
  };

  const from = source.tracker === "linear" ? `Linear ${source.team.key}` : "GitHub";
  /** What helps against the problem, if a button can. */
  const wayOut = (): [label: string, go: () => void] | null => {
    if (entry.problem === "no_project") return ["Use Linear…", () => onSource(ws)];
    if (source.tracker === "github") return null;
    if (entry.problem === "team_gone") return ["Choose a team…", () => onSource(ws)];
    return entry.problem === "signed_out" || entry.problem === "key_refused" ? ["Open settings", onSettings] : null;
  };
  const way = wayOut();

  return (
    <section
      className={folded ? "issues folded" : "issues"}
      aria-label="Issues"
      // For the least height: no more than the rows need, one line for a hint.
      style={{ "--rows": Math.max(rows.length, 1) } as CSSProperties}
    >
      <div className="issues-head">
        <SectionFold label="Issues" folded={folded} onToggle={fold} />
        {!folded && (
          <button
            type="button"
            className="issues-source"
            aria-label={`Issues from ${from}`}
            title="Where these issues come from"
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => onSource(ws)}
          >
            {from}
          </button>
        )}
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
            onClick={() => void load(ws, at, true)}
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
          {entry.problem && <p className="hint issues-problem">{problemText(entry.problem, entry.loadedAt, source)}</p>}
          {way && (
            <button type="button" className="issues-way" onMouseDown={(e) => e.preventDefault()} onClick={way[1]}>
              {way[0]}
            </button>
          )}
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
            <button type="button" className="issue-fold" aria-expanded={!r.folded} aria-label={`Sub-issues of ${issue.key}`} onClick={() => onToggle(issue.key)}>
              <span className="chevron" />
            </button>
          ))}
        <span className="issue-id">
          <span className="issue-num">{issue.key}</span>
          {issue.status && (
            <span className="issue-status" title={issue.status}>
              {issue.status}
            </span>
          )}
        </span>
        <span className="issue-body">
          <span className="issue-title">
            {issue.mine && <span className="issue-mine" role="img" aria-label="Assigned to you" title="Assigned to you" />}
            {issue.title}
          </span>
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
