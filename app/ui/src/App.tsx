import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { checkForUpdate, createForIssue, dropSubBriefs, getBriefSettings, homeDir, isCreateError, listSessions, listSubIssues, listWorkspaces, notify, sendNotice, setBriefWriter, setUnsent, startIssue, subscribe, termStyle, watchUpdate } from "./bridge";
import { AlertDialog } from "./AlertDialog";
import { AppleContext } from "./BriefPanel";
import { reduceBriefs, type Briefs } from "./briefs";
import { reduceDialogs, type Dialogs } from "./dialogs";
import { hasDialogText } from "./DialogBlock";
import { Canvas, type CanvasHandle, type CanvasView } from "./Canvas";
import { abandonStressRun } from "./debug/stress-plan";
import { prepareEngine, saveEngine, savedEngine, termOptions, type Engine, type TermOptions } from "./engine";
import { workspaceFold } from "./folds";
import { FullSize } from "./FullSize";
import { newChildPosition } from "./graph";
import { Grid, type GridHandle } from "./Grid";
import { useIssueDrag } from "./IssueDrag";
import { classifyKey, type AppAction } from "./keymap";
import { NeedsYouNotifier } from "./notify";
import { loadGridPerRow, loadPerRow, saveGridPerRow, savePerRow } from "./perRow";
import { DEFAULT_WORKSPACE_ID, type BriefSettings, type BriefWriter, type Event, type IssueInfo, type MessageInfo, type Pos, type SessionInfo, type SubIssueList, type UpdateState, type WorkspaceInfo } from "./protocol";
import { confirmMoves, dropMoves, reduce, serviceUnreachable, shownState, withMoves, type Moves, type Status } from "./sessions";
import { IssueSourceDialog } from "./IssueSourceDialog";
import { RemoveWorkspaceDialog } from "./RemoveWorkspaceDialog";
import { OrchestratorDialog } from "./OrchestratorDialog";
import { RestartDialog } from "./RestartDialog";
import { hasDraft, PanelContext, panelFor, panelView, parentName } from "./panel";
import { SessionPanel } from "./SessionPanel";
import { SettingsDialog } from "./SettingsDialog";
import { ShowSidebar } from "./ShowSidebar";
import { hasRemark } from "./SignoffWork";
import { noSessionText, StartDialog, UNREAD_MS, type Refusal } from "./StartDialog";
import { SubIssueDialog } from "./SubIssueDialog";
import { hasOpenSubs, leadOf, workerOn } from "./subIssues";
import { RenameContext, TitlesContext, useTitles } from "./titles";
import { UpdateBadge } from "./UpdateBadge";
import { UpdateDialog } from "./UpdateDialog";
import { WorkspaceDialog } from "./WorkspaceDialog";
import { reduceMessages } from "./messages";
import { clearUnsent, dropPending, forgetSession, hasUnsent, keepSessions, noteRun, onUnsent, rememberIn, tellUnsent } from "./unsent";
import { SWITCH_WINDOW_MS } from "./sanity";
import { nextWaiting, waitingCount, waitingRows } from "./waiting";
import { dropRepeats } from "./WaitingParts";
import { useLiveSize } from "./useLiveSize";
import { WarningsBanner } from "./WarningsBanner";
import { neighbour, reduceWorkspaces } from "./workspaces";
import { WorkspaceSidebar } from "./WorkspaceSidebar";
import { withFont } from "./termFont";

const WORKSPACE_KEY = "cthux.workspace";
/** localStorage: "hidden" while the sidebar is hidden. */
const SIDEBAR_KEY = "cthux.sidebar";
const liveKey = (ws: string) => `cthux.live.${ws}`;
/** The view of a canvas that opens for a terminal to be centred in. */
const AT_ONE_TO_ONE: CanvasView = { viewport: { x: 0, y: 0, zoom: 1 }, card: null };
/** How often a notice that couldn't be typed is tried again. */
const NOTICE_RETRY_MS = 10_000;
const wsOf = (s: SessionInfo) => s.workspace ?? DEFAULT_WORKSPACE_ID;

function loadLive(ws: string): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(liveKey(ws)) ?? "[]");
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

/** A drop that wasn't accepted. */
interface Refused {
  issue: IssueInfo;
  /** The session it was to be typed into; null: it was to make one. */
  id: string | null;
  why: Refusal;
  /** The session's own issue whose place it was to take. */
  replace?: string;
  /** The session it was dropped on, and that one's workspace: a new child goes there. Null for the empty canvas. */
  on: { id: string; ws: string } | null;
}

/** A dropped issue whose sub-issues the user chooses from. */
interface Picking {
  issue: IssueInfo;
  ws: string;
  /** Where a new orchestrator goes. */
  position: Pos | null;
  /** The orchestrator it was dropped on; null: the empty canvas. */
  onto: string | null;
  list: SubIssueList;
}

/** The briefs of sub-issues by key; null: it can't be written. */
type SubBriefs = ReadonlyMap<string, string | null>;
const withBriefs = (list: SubIssueList, briefs: SubBriefs): SubIssueList => ({
  ...list,
  issues: list.issues.map((s) => (briefs.has(s.issue.key) ? { ...s, about: briefs.get(s.issue.key) ?? s.about, writing: false } : s)),
});

const refusalOf = (e: unknown): Refusal => ({ reason: "error", message: isCreateError(e) ? e.message : String(e) });

export default function App() {
  // A stress run cut short must not leave its engine under test behind.
  const engine = useMemo(() => {
    abandonStressRun(localStorage, saveEngine);
    return savedEngine();
  }, []);
  const [engineReady, setEngineReady] = useState(false);
  const [options, setOptions] = useState<TermOptions | null>(null);
  /** The sessions as rlyehd has them; `sessions` is what the app shows. */
  const [ownSessions, setOwnSessions] = useState<SessionInfo[]>([]);
  const [moves, setMoves] = useState<Moves>(() => new Map());
  const sessions = useMemo(() => withMoves(ownSessions, moves), [ownSessions, moves]);
  const [workspaces, setWorkspaces] = useState<WorkspaceInfo[]>([]);
  const [messages, setMessages] = useState<MessageInfo[]>([]);
  const [briefs, setBriefs] = useState<Briefs>(() => new Map());
  const [dialogs, setDialogs] = useState<Dialogs>(() => new Map());
  const [settings, setSettings] = useState<BriefSettings | null>(null);
  /** The session whose brief is open, on the canvas or in full-size. */
  const [briefFor, setBriefFor] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  /** The session list reflects rlyehd (first sync done). */
  const [synced, setSynced] = useState(false);
  const [status, setStatus] = useState<Status | null>({ message: "Connecting…" });
  const [wsId, setWsId] = useState(() => localStorage.getItem(WORKSPACE_KEY) ?? DEFAULT_WORKSPACE_ID);
  /** Each workspace's live nodes, as saved; read from storage on first use. */
  const [liveByWs, setLiveByWs] = useState<Record<string, string[]>>({});
  const [selected, setSelected] = useState<string | null>(null);
  /** The session shown full-size (⌘↩) instead of the canvas. */
  const [full, setFull] = useState<string | null>(null);
  /** Every terminal side by side instead of the canvas; a session shown full-size goes before it. */
  const [grid, setGrid] = useState(false);
  /** Null while the grid isn't shown. */
  const gridRef = useRef<GridHandle>(null);
  const gridScroll = useRef(0);
  /** Goes up when the session shown full-size is to have the keyboard again. */
  const [focusAsked, setFocusAsked] = useState(0);
  /** The canvas view to come back to from full-size or the grid. */
  const [back, setBack] = useState<{ ws: string; view: CanvasView } | null>(null);
  const mainRef = useRef<HTMLElement>(null);
  const liveSize = useLiveSize(mainRef);
  const [sidebarHidden, setSidebarHidden] = useState(() => localStorage.getItem(SIDEBAR_KEY) === "hidden");
  const [wsDialog, setWsDialog] = useState(false);
  /** What couldn't be made after its dialog was hidden, and why. */
  const [lateError, setLateError] = useState<{ what: string; why: string } | null>(null);
  const onLateSession = useCallback((name: string, why: string) => setLateError({ what: `Couldn't start ${name}`, why }), []);
  const [settingsOpen, setSettingsOpen] = useState(false);
  /** The workspace whose issue source is being chosen. */
  const [choosingFor, setChoosingFor] = useState<string | null>(null);
  /** Goes up when the Linear key has changed. */
  const [linearAt, setLinearAt] = useState(0);
  const [update, setUpdate] = useState<UpdateState | null>(null);
  /** The update dialog: the plain question, or an update under way and how it ended. */
  const [updating, setUpdating] = useState<"asked" | "trying" | null>(null);
  /** The sessions and workspaces that are gone, known here before the next render shows it. */
  const gone = useRef(new Set<string>());
  /** What had the focus when the settings opened. */
  const settingsFrom = useRef<Element | null>(null);
  const [perRow, setPerRow] = useState(loadPerRow);
  const [gridPerRow, setGridPerRow] = useState(loadGridPerRow);
  /** The workspace the user is asked about removing. */
  const [removing, setRemoving] = useState<string | null>(null);
  /** The issue whose drop is being answered; one at a time. */
  const [starting, setStarting] = useState<string | null>(null);
  /** The drop that wasn't accepted, while its dialog is open. */
  const [refused, setRefused] = useState<Refused | null>(null);
  const refusedBy = (refused && sessions.find((s) => s.id === refused.id)) ?? null;
  const refusal = refused && (refused.id === null || refusedBy) ? refused : null;
  const workerId = refusal?.why.reason === "already_on" ? refusal.why.session : null;
  const worker = sessions.find((s) => s.id === workerId) ?? null;
  const [picking, setPicking] = useState<Picking | null>(null);
  /** Those that came since the sub-issues were asked for: some do before the answer. */
  const subBriefs = useRef<{ ws: string; about: Map<string, string | null> } | null>(null);
  /** The session the user is asked about: its orchestrator settings, or a restart. */
  const [asked, setAsked] = useState<{ about: "orchestrator" | "restart"; session: SessionInfo } | null>(null);
  const askedNow = asked && sessions.find((s) => s.id === asked.session.id);
  const askOrchestrator = useCallback((session: SessionInfo) => setAsked({ about: "orchestrator", session }), []);
  const askRestart = useCallback((session: SessionInfo) => setAsked({ about: "restart", session }), []);
  /** The orchestrator that the chosen sub-issues go below; null: a new one. */
  const pickedLead = picking && (sessions.find((s) => s.id === picking.onto && s.orchestrator) ?? leadOf(picking.issue.key, picking.ws, sessions, briefs));
  const canvasRef = useRef<CanvasHandle>(null);
  const notifier = useMemo(
    () =>
      new NeedsYouNotifier(
        (n) => notify(n.title, n.body).catch((e) => console.warn("cthux: notify:", e)),
        () => document.hasFocus(),
      ),
    [],
  );
  useEffect(() => () => notifier.dispose(), [notifier]);

  useEffect(() => {
    prepareEngine(engine)
      .then(() => setEngineReady(true))
      .catch((e) => setStatus({ message: `Couldn't load the ${engine} terminal.`, details: String(e) }));
    let gone = false;
    termStyle()
      .catch(() => null)
      .then((st) => withFont(termOptions(st)))
      .then((o) => gone || setOptions(o));
    return () => void (gone = true);
  }, [engine]);

  // Every state passes here, none is skipped as a render could.
  useEffect(() => {
    watchUpdate((s) => {
      setUpdate(s);
      const { state } = s.install;
      // Also after a reload of the page.
      if (state === "loading" || state === "installing") return setUpdating("trying");
      // Cancelled.
      if (state === "idle") setUpdating((u) => (u === "trying" ? null : u));
      if (!s.available) setUpdating((u) => (u === "asked" ? null : u));
    }).catch((e) => console.warn("cthux: watch_update:", e));
  }, []);

  useEffect(() => {
    rememberIn(localStorage);
    onUnsent(setUnsent);
    return () => {
      onUnsent(null);
      rememberIn(null);
    };
  }, []);

  // rlyehd: List once (starts it if needed and surfaces errors), then follow
  // events only — the subscription starts with every live session, then the
  // workspaces. The list counts as synced once every listed session has come
  // in (or after 1 s, in case one ended in between), so saved positions and
  // live nodes aren't judged on a partial list.
  //
  // An rlyehd without workspaces (a Plan-1 one that could not be replaced)
  // fails ListWorkspaces only: its sessions all belong to Home then.
  //
  // Notifications: see NeedsYouNotifier (live changes after the sync only).
  //
  // Messages come in bursts, each its own callback (up to 500 replayed at
  // every connect): they are applied once per animation frame, not each.
  useEffect(() => {
    let retry = 0;
    let queued: Event[] = [];
    let frame = 0;
    const applyMessages = () => {
      frame = 0;
      const evs = queued;
      queued = [];
      if (evs.length > 0) setMessages((m) => evs.reduce(reduceMessages, m));
    };
    const workspacesOrHome = () =>
      listWorkspaces().catch(async (e: unknown) => {
        console.warn("cthux: list_workspaces:", e);
        const home: WorkspaceInfo = { id: DEFAULT_WORKSPACE_ID, name: "Home", folder: await homeDir(), tidy: false };
        return [home];
      });
    const connect = () =>
      Promise.all([listSessions(), workspacesOrHome()])
        .then(([list, ws]) => {
          setStatus(null);
          for (const s of list) noteRun(s.id, s.run);
          keepSessions(list.map((s) => s.id));
          setWorkspaces((old) => ws.reduce((acc, workspace) => reduceWorkspaces(acc, { type: "workspace_added", workspace }), old));
          const pending = new Set(list.map((s) => s.id));
          let listed = false;
          const done = () => {
            listed = true;
            window.clearTimeout(fallback);
            setSynced(true);
          };
          const fallback = window.setTimeout(done, 1000);
          if (pending.size === 0) done();
          return subscribe((ev) => {
            notifier.apply(ev, listed);
            if (ev.type === "message") {
              queued.push(ev);
              frame ||= requestAnimationFrame(applyMessages);
              return;
            }
            if (ev.type === "warnings") {
              setWarnings(ev.warnings);
              return;
            }
            if (ev.type === "brief_settings_changed") {
              settingsSeq.current++;
              setSettings(ev.settings);
              return;
            }
            if (ev.type === "sub_brief") {
              if (subBriefs.current?.ws === ev.workspace) subBriefs.current.about.set(ev.key, ev.about);
              setPicking((p) => (p?.ws === ev.workspace ? { ...p, list: withBriefs(p.list, new Map([[ev.key, ev.about]])) } : p));
              return;
            }
            if (ev.type === "session_removed" || ev.type === "workspace_removed") gone.current.add(ev.id);
            else if (ev.type === "session_added") {
              gone.current.delete(ev.session.id);
              // It may be another rlyehd, which knows nothing of it.
              tellUnsent(ev.session.id);
            }
            else if (ev.type === "workspace_added") gone.current.delete(ev.workspace.id);
            setBriefs((b) => reduceBriefs(b, ev));
            setDialogs((d) => reduceDialogs(d, ev));
            if (ev.type === "session_removed") {
              forgetSession(ev.id);
              setBriefFor((open) => (open === ev.id ? null : open));
              setPanel((open) => (open?.id === ev.id ? null : open));
              setRefused((r) => (r?.id === ev.id ? null : r));
              // A restart that failed has yet to say why.
              setAsked((a) => (a?.about === "orchestrator" && a.session.id === ev.id ? null : a));
            }
            if (ev.type === "session_added" || ev.type === "session_updated") noteRun(ev.session.id, ev.session.run);
            setOwnSessions((s) => reduce(s, ev));
            setMoves((m) => confirmMoves(m, ev));
            if (ev.type === "workspace_removed") dropWorkspaceRef.current(ev.id);
            else setWorkspaces((w) => reduceWorkspaces(w, ev));
            if (ev.type === "session_added") pending.delete(ev.session.id);
            else if (ev.type === "session_removed") pending.delete(ev.id);
            if (pending.size === 0 && !listed) done();
          });
        })
        .catch((e) => {
          setStatus(serviceUnreachable(e));
          retry = window.setTimeout(connect, 3000);
        });
    connect();
    return () => {
      window.clearTimeout(retry);
      cancelAnimationFrame(frame);
      applyMessages();
    };
  }, [notifier]);

  // The brief writer: once connected, and again whenever the window becomes
  // visible (Apple's model may have become ready meanwhile).
  // Counts the settings events: an answer asked for before one is out of date.
  const settingsSeq = useRef(0);
  const connected = status === null;
  useEffect(() => {
    if (!connected) return;
    const ask = () => {
      const asked = settingsSeq.current;
      getBriefSettings()
        .then((st) => {
          if (settingsSeq.current === asked) setSettings(st);
        })
        .catch((e) => console.warn("cthux: get_brief_settings:", e));
    };
    ask();
    const onVisible = () => {
      if (document.visibilityState === "visible") ask();
    };
    document.addEventListener("visibilitychange", onVisible);
    // System Settings beside the window doesn't hide it.
    window.addEventListener("focus", ask);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", ask);
    };
  }, [connected]);

  const workspace = workspaces.find((w) => w.id === wsId) ?? workspaces[0] ?? null;
  const workspacesRef = useRef(workspaces);
  workspacesRef.current = workspaces;

  const shownWs = workspace?.id ?? null;
  const toRemove = workspaces.find((w) => w.id === removing) ?? null;
  const live = useMemo(() => new Set(shownWs ? (liveByWs[shownWs] ?? loadLive(shownWs)) : []), [liveByWs, shownWs]);
  const fullSession = full ? sessions.find((s) => s.id === full && wsOf(s) === shownWs) : undefined;
  // Read by the key handlers.
  const liveRef = useRef(live);
  liveRef.current = live;
  const sessionsRef = useRef(sessions);
  sessionsRef.current = sessions;
  const shownWsRef = useRef(shownWs);
  shownWsRef.current = shownWs;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const fullRef = useRef<string | null>(null);
  fullRef.current = fullSession?.id ?? null;
  const waiting = useMemo(() => waitingRows(sessions, briefs), [sessions, briefs]);
  /** The list of what waits is complete, also when it is empty. */
  const waitingKnown = synced && (connected || sessions.length > 0);
  const selectedSession = sessions.find((s) => s.id === selected);
  /** The session whose terminal is in use: shown full-size, or the selected one if its terminal is open. */
  const inUse = fullSession?.id ?? (selectedSession && (grid ? wsOf(selectedSession) === shownWs : live.has(selectedSession.id)) ? selectedSession.id : null);
  const inUseRef = useRef(false);
  inUseRef.current = inUse !== null;
  /** When the user went from one session's terminal to another's, for the sanity meter. */
  const [switches, setSwitches] = useState<number[]>([]);
  const lastUsed = useRef<string | null>(null);
  useEffect(() => {
    if (inUse === null) return;
    const last = lastUsed.current;
    lastUsed.current = inUse;
    const now = Date.now();
    if (last !== null && last !== inUse) setSwitches((all) => [...all.filter((at) => now - at < SWITCH_WINDOW_MS), now]);
  }, [inUse]);
  // What an orchestrator is to be told is typed when it is idle, and never
  // into the terminal the user is in.
  const telling = useRef(new Set<string>());
  useEffect(() => {
    const tell = () => {
      for (const s of sessions) {
        const here = s.id === inUse && document.hasFocus();
        if (!s.notice || s.state !== "idle" || s.question || here || hasUnsent(s.id) || telling.current.has(s.id)) continue;
        telling.current.add(s.id);
        // Keys typed into the session until the answer stop it (TerminalView).
        dropPending.begin(s.id);
        void sendNotice(s.id, false)
          .catch((e: unknown) => console.warn("cthux: send_notice:", e))
          .finally(() => {
            dropPending.end(s.id);
            telling.current.delete(s.id);
          });
      }
    };
    tell();
    // Refused, or the user is there: tried again.
    const timer = window.setInterval(tell, NOTICE_RETRY_MS);
    return () => window.clearInterval(timer);
  }, [sessions, inUse]);
  /** The session whose panel is open. */
  const [panel, setPanel] = useState<{ id: string; byKey: boolean; n: number } | null>(null);
  const inPanel = useMemo(() => (panel ? panelView(panel.id, sessions, briefs, dialogs) : null), [panel, sessions, briefs, dialogs]);
  const waitingRef = useRef(waiting);
  waitingRef.current = waiting;
  // The same at every render, or each would render every card.
  const panels = useMemo(() => {
    const open = (id: string, byKey: boolean) => setPanel((last) => ({ id, byKey, n: (last?.n ?? 0) + 1 }));
    return { open, answer: (id: string, byKey: boolean) => open(panelFor(waitingRef.current, id), byKey) };
  }, []);
  const next = waitingKnown ? nextWaiting(waiting, inPanel ? panel!.id : null) : null;

  const setLiveAll = useCallback(
    (ids: string[]) => {
      if (!shownWs) return;
      localStorage.setItem(liveKey(shownWs), JSON.stringify(ids));
      setLiveByWs((m) => ({ ...m, [shownWs]: ids }));
    },
    [shownWs],
  );
  const setLive = useCallback(
    (id: string, on: boolean) => {
      // Saved without the sessions that have ended since.
      const ids = [...liveRef.current].filter((x) => x !== id && sessionsRef.current.some((s) => s.id === x));
      if (on) ids.push(id);
      setLiveAll(ids);
    },
    [setLiveAll],
  );

  /** Selects a session, or none. An open brief follows to another one; a press in the selected one, or in none, leaves it. */
  const select = useCallback((id: string | null) => {
    setSelected(id);
    if (id !== null && id !== selectedRef.current) setBriefFor((open) => (open === null ? null : id));
  }, []);

  const selectWorkspace = useCallback((id: string) => {
    localStorage.setItem(WORKSPACE_KEY, id);
    setWsId(id);
    setSelected(null);
    setBriefFor(null);
    setFull(null);
    setGrid(false);
    setBack(null);
  }, []);

  /** A workspace is gone, by its event or by the answer to our request, whichever comes first. */
  const dropWorkspace = (id: string) => {
    const next = neighbour(workspacesRef.current, id);
    localStorage.removeItem(liveKey(id));
    localStorage.removeItem(workspaceFold(id));
    setRemoving((r) => (r === id ? null : r));
    setPicking((p) => (p?.ws === id ? null : p));
    setWorkspaces((list) => reduceWorkspaces(list, { type: "workspace_removed", id }));
    if (id === shownWsRef.current && next) selectWorkspace(next);
  };
  const dropWorkspaceRef = useRef(dropWorkspace);
  dropWorkspaceRef.current = dropWorkspace;

  const showFull = useCallback(
    (id: string) => {
      select(id);
      setFull(id);
    },
    [select],
  );

  /**
   * ⌘↩: back to the canvas or the grid, or full-size for the selected node (else the
   * live node that has the focus). The canvas unmounts meanwhile, so its
   * live terminals detach: one client per session.
   */
  const toggleFull = useCallback(() => {
    if (fullRef.current) return setFull(null);
    const ws = shownWsRef.current;
    const here = (id: string | null | undefined): id is string =>
      !!id && sessionsRef.current.some((s) => s.id === id && wsOf(s) === ws);
    const focusedLive = document.activeElement?.closest(".react-flow__node")?.getAttribute("data-id");
    const id = here(selectedRef.current) ? selectedRef.current : here(focusedLive) && liveRef.current.has(focusedLive) ? focusedLive : null;
    if (!id || !ws) return;
    // In the grid, `back` is the view to come back to already.
    if (!gridRef.current) {
      const view = canvasRef.current?.view(id);
      setBack(view ? { ws, view } : null);
    }
    showFull(id);
  }, [showFull]);

  const openGrid = useCallback(() => {
    const ws = shownWsRef.current;
    const id = selectedRef.current;
    const view = canvasRef.current?.view(id ?? "");
    if (!ws || !view) return;
    setBack({ ws, view });
    gridScroll.current = 0;
    // Only the terminal you were in goes on taking the keyboard.
    if (id !== null && !liveRef.current.has(id)) setSelected(null);
    setGrid(true);
  }, []);

  const onMoved = useCallback((moved: Moves) => setMoves((m) => new Map([...m, ...moved])), []);
  const onMoveFailed = useCallback((failed: Moves) => setMoves((m) => dropMoves(m, failed)), []);

  const onTidy = useCallback(
    (tidy: boolean) => setWorkspaces((list) => list.map((w) => (w.id === shownWs ? { ...w, tidy } : w))),
    [shownWs],
  );

  const onCreated = useCallback(
    (s: SessionInfo) => {
      setOwnSessions((list) => reduce(list, { type: "session_added", session: s }));
      select(s.id);
    },
    [select],
  );

  const hideRef = useRef<HTMLButtonElement>(null);
  const showRef = useRef<HTMLButtonElement>(null);
  /** The focus was in what the last toggle took away. */
  const focusLost = useRef(false);
  const showSidebar = useCallback((on: boolean) => {
    const at = document.activeElement;
    focusLost.current = !!at?.closest(on ? ".show-sidebar" : ".sidebar");
    if (on) localStorage.removeItem(SIDEBAR_KEY);
    else localStorage.setItem(SIDEBAR_KEY, "hidden");
    setSidebarHidden(!on);
  }, []);
  // The other button takes over, or keys would go nowhere.
  useLayoutEffect(() => {
    if (focusLost.current) (sidebarHidden ? showRef : hideRef).current?.focus();
    focusLost.current = false;
  }, [sidebarHidden]);

  /** Not over another dialog, wherever the focus is. */
  const openSettings = useCallback(() => {
    if (document.querySelector(".overlay")) return;
    settingsFrom.current = document.activeElement;
    setSettingsOpen(true);
  }, []);
  const appleProblem = (settings?.writer === "apple" && settings.apple_problem) || null;
  const apple = useMemo(() => ({ problem: appleProblem, openSettings }), [appleProblem, openSettings]);
  // Closed, the focus goes back to where it was in the sidebar. A selected
  // terminal has just taken it (its effect ran before this one), and what you
  // go on typing into the search must not go there.
  useEffect(() => {
    if (settingsOpen) return;
    const from = settingsFrom.current;
    settingsFrom.current = null;
    if (from instanceof HTMLElement && from.closest(".sidebar")) from.focus();
  }, [settingsOpen]);

  const goToNextRef = useRef((_byKey: boolean) => {});
  const goToSessionRef = useRef((_id: string) => {});
  /** The same function at every render, or each would render every node. */
  const goTo = useCallback((id: string) => goToSessionRef.current(id), []);
  const runAction = useCallback(
    (a: AppAction) => {
      // In full-size and in the grid there is no canvas: a new session goes back to it, fitting does nothing.
      if (a === "new-session") {
        if (!canvasRef.current && !document.querySelector(".overlay")) {
          flushSync(() => {
            setFull(null);
            setGrid(false);
          });
        }
        canvasRef.current?.newSession();
      } else if (a === "fit-view") canvasRef.current?.fitView();
      else if (a === "toggle-fullsize") toggleFull();
      else if (a === "toggle-sidebar") showSidebar(sidebarHidden);
      else if (a === "settings") openSettings();
      else if (a === "next-waiting") {
        // Not from under a dialog, wherever the focus is.
        if (!document.querySelector(".overlay")) goToNextRef.current(true);
      } else if (a.startsWith("workspace-")) {
        const w = workspacesRef.current[Number(a.slice("workspace-".length)) - 1];
        if (w) selectWorkspace(w.id);
      }
      // copy/paste: terminal-only (see TerminalView).
    },
    [selectWorkspace, toggleFull, showSidebar, sidebarHidden, openSettings],
  );

  // App keys outside a terminal (sidebar, canvas, cards). Inside a terminal
  // the terminal's key handler runs them and prevents the default. Inside a
  // dialog they do nothing.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const c = classifyKey(e);
      if (c.kind !== "app" || c.action === "copy" || c.action === "paste") return;
      e.preventDefault();
      if (e.target instanceof Element && e.target.closest(".overlay")) return;
      runAction(c.action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [runAction]);

  // ⌘J held down goes on once. Before the terminal's own key handler, as the
  // key may be pressed there, and the next terminal gets its repeats.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const c = classifyKey(e);
      if (c.kind === "app" && c.action === "next-waiting") dropRepeats(e);
    };
    window.addEventListener("keydown", onKey, { capture: true });
    return () => window.removeEventListener("keydown", onKey, { capture: true });
  }, []);

  /** Opens a session's brief, and selects it unless a terminal is in use: that one keeps the keyboard. */
  const showSession = useCallback((id: string) => {
    // In the grid, its terminal would take the keyboard.
    if (!inUseRef.current && !gridRef.current) setSelected(id);
    setBriefFor(id);
    canvasRef.current?.uncover(id);
  }, []);

  /** Has the service type an issue into a session, in place of its open issue `replace`, if given. It reads the issue first, so its answer can take many seconds. */
  const start = useCallback(
    async (issue: IssueInfo, id: string, unsent: boolean, replace?: string) => {
      setStarting(issue.key);
      // Keys typed into the session until the answer stop it (TerminalView).
      dropPending.begin(id);
      let why: Refusal | null;
      try {
        why = await startIssue(id, issue.key, unsent, replace);
      } catch (e) {
        why = refusalOf(e);
      } finally {
        dropPending.end(id);
      }
      setStarting(null);
      const s = sessionsRef.current.find((s) => s.id === id);
      if (!s) return; // it ended meanwhile
      if (why) return setRefused({ issue, id, why, replace, on: { id, ws: wsOf(s) } });
      clearUnsent(id);
      // You may be in another workspace by now: nothing changes there.
      if (wsOf(s) === shownWsRef.current) showSession(id);
    },
    [showSession],
  );
  /** Goes to a session just made for an issue; `below`: another one, which it was dropped on. */
  const showNew = useCallback(
    (s: SessionInfo, below: boolean) => {
      // You may be in another workspace by now: nothing changes there.
      if (wsOf(s) !== shownWsRef.current) return;
      // From full-size, you stay with the session it was dropped on.
      if (below && fullRef.current !== null) return;
      const typing = inUseRef.current;
      showSession(s.id);
      // An arranged workspace may put it out of view.
      if (!typing) canvasRef.current?.show(s.id);
    },
    [showSession],
  );
  /** Has the service make a session for an issue, below another one if given. As slow as `start`. */
  const startNew = useCallback(
    async (issue: IssueInfo, ws: string, position: Pos | null, below?: { parent: string; anyway: boolean }) => {
      setStarting(issue.key);
      const answer = await createForIssue(ws, issue.key, position, below).catch((e: unknown) => ({ blocked: refusalOf(e) }));
      setStarting(null);
      if ("blocked" in answer) {
        return setRefused({ issue, id: null, why: answer.blocked, on: below ? { id: below.parent, ws } : null });
      }
      const s = answer.session;
      // Its event may still be on the way.
      setOwnSessions((list) => reduce(list, { type: "session_added", session: s }));
      showNew(s, below !== undefined);
    },
    [showNew],
  );
  /** Also right after another one was made, before the next render. */
  const childPosition = (ws: string, parent: string) => {
    const w = workspacesRef.current.find((w) => w.id === ws);
    return w ? newChildPosition(sessionsRef.current, w, parent) : null;
  };
  /** The issue becomes a new child of a session. */
  const startChild = (issue: IssueInfo, { id, ws }: { id: string; ws: string }, anyway: boolean) =>
    void startNew(issue, ws, childPosition(ws, id), { parent: id, anyway });
  /** One new session for the whole issue. */
  const startWhole = ({ issue, ws, position, onto }: Omit<Picking, "list">) =>
    onto === null ? void startNew(issue, ws, position) : startChild(issue, { id: onto, ws }, false);
  /** The issue is to make a session: which of its open sub-issues are to start instead, if it has any? */
  const startOrPick = async (drop: Omit<Picking, "list">) => {
    if (!hasOpenSubs(drop.issue)) return startWhole(drop);
    setStarting(drop.issue.key);
    const briefs = new Map<string, string | null>();
    subBriefs.current = { ws: drop.ws, about: briefs };
    const answer = await listSubIssues(drop.ws, drop.issue.key).catch((e: unknown) => refusalOf(e));
    setStarting(null);
    if (gone.current.has(drop.ws)) return;
    if ("reason" in answer) return setRefused({ issue: drop.issue, id: null, why: answer, on: null });
    // The list was out of date.
    if (answer.issues.length === 0) return startWhole(drop);
    setPicking({ ...drop, list: withBriefs(answer, briefs) });
  };
  const stopPicking = (ws: string) => {
    setPicking(null);
    void dropSubBriefs(ws).catch((e: unknown) => console.warn("cthux: drop_sub_briefs:", e));
  };
  /** A session for one of several issues that start; rejects with the reason if there is none. */
  const startOneOf = async (...args: Parameters<typeof createForIssue>) => {
    const answer = await createForIssue(...args).catch((e: unknown) => ({ blocked: refusalOf(e) }));
    if ("blocked" in answer) {
      const why = answer.blocked;
      throw new Error(why.reason === "already_on" || why.reason === "not_open" || why.reason === "error" ? noSessionText(args[1], why) : why.reason);
    }
    // At once: the place of the next one depends on it.
    flushSync(() => setOwnSessions((list) => reduce(list, { type: "session_added", session: answer.session })));
    return answer.session;
  };
  const orchestrator = (id: string) => sessionsRef.current.find((s) => s.id === id && s.orchestrator);
  const drag = useIssueDrag(
    (issue, to) => {
      if ("canvas" in to) {
        if (shownWs) void startOrPick({ issue, ws: shownWs, position: canvasRef.current?.dropPosition(to.canvas) ?? null, onto: null });
        return;
      }
      // Nothing is ever typed into an orchestrator.
      const lead = orchestrator(to.session);
      if (lead) void startOrPick({ issue, ws: wsOf(lead), position: childPosition(wsOf(lead), lead.id), onto: lead.id });
      else void start(issue, to.session, hasUnsent(to.session));
    },
    starting,
    (id) => orchestrator(id)?.name ?? null,
  );

  /**
   * To the workspace of a session. At once: what follows needs that
   * workspace's canvas. `view`: where that one opens, instead of with its
   * whole tree in view.
   */
  const enterWorkspaceOf = (s: SessionInfo, view: CanvasView | null) => {
    const ws = wsOf(s);
    if (ws === shownWsRef.current) return;
    flushSync(() => {
      selectWorkspace(ws);
      setBack(view && { ws, view });
    });
  };
  /** From the dialog to its session, in whose workspace you may not be any more. */
  const leaveDialogTo = (s: SessionInfo, view: CanvasView | null) => {
    flushSync(() => setRefused(null));
    enterWorkspaceOf(s, view);
  };
  /** A click in the session list, or on what waits for you: its terminal, on the canvas, in the grid or, if one is shown so, full-size. */
  const goToSession = (id: string) => {
    const s = sessionsRef.current.find((s) => s.id === id);
    if (!s || gone.current.has(id) || gone.current.has(wsOf(s))) return;
    const shownFull = fullRef.current;
    if (shownFull === null) {
      enterWorkspaceOf(s, AT_ONE_TO_ONE);
      // Another workspace has left the grid.
      return gridRef.current ? gridRef.current.show(id) : canvasRef.current?.openTerminal(id);
    }
    if (shownFull !== id) {
      // In one go, or that workspace's canvas would show for a moment and open its terminals.
      if (wsOf(s) !== shownWsRef.current) selectWorkspace(wsOf(s));
      return showFull(id);
    }
    setBriefFor(null);
    setFocusAsked((n) => n + 1);
  };
  goToSessionRef.current = goToSession;
  const goToNext = (byKey: boolean) => {
    if (next !== null) panels.open(next, byKey);
  };
  goToNextRef.current = goToNext;
  /** As "open terminal" in a brief does. */
  const openTerminal = (id: string) => {
    if (gridRef.current) gridRef.current.show(id);
    else if (fullRef.current === null) canvasRef.current?.openTerminal(id);
    // This one is open already: the panel gives way.
    else if (fullRef.current === id) setBriefFor(null);
    else showFull(id);
  };

  const onWriter = useCallback((w: BriefWriter) => {
    setBriefWriter(w).catch((e) => console.warn("cthux: set_brief_writer:", e));
  }, []);

  const pickEngine = (e: Engine) => {
    if (e === engine) return;
    saveEngine(e);
    location.reload();
  };

  const askUpdate = () => setUpdating("asked");
  const renameFailed = useCallback((what: string, why: string) => setLateError({ what, why }), []);
  const { titles, rename, menu } = useTitles(sessions, briefs, [workspace?.id, full, grid, sidebarHidden].join("\n"), renameFailed);
  const newVersion = update?.available?.version ?? null;

  const term = useMemo(() => (options && engineReady ? { engine, options } : null), [options, engineReady, engine]);
  // A dialog has the keyboard.
  const choosing = workspaces.find((w) => w.id === choosingFor);
  const active = !wsDialog && !lateError && !settingsOpen && !choosing && !updating && !picking && !refusal && !toRemove && !asked;
  const home = workspaces.find((w) => w.id === DEFAULT_WORKSPACE_ID)?.folder ?? workspace?.folder ?? "/";

  return (
    <AppleContext value={apple}>
    <PanelContext value={panels}>
    <TitlesContext value={titles}>
    <RenameContext value={rename}>
    <div className={sidebarHidden ? "app sidebar-hidden" : "app"}>
      <WorkspaceSidebar
        workspaces={workspaces}
        sessions={sessions}
        selected={workspace?.id ?? null}
        session={selected}
        status={status}
        onSelect={selectWorkspace}
        onAdd={() => setWsDialog(true)}
        onRemove={setRemoving}
        onGoTo={goToSession}
        briefs={briefs}
        waiting={waiting}
        waitingKnown={waitingKnown}
        switches={switches}
        hasNext={next !== null}
        onNext={goToNext}
        onShowSession={showSession}
        onIssuePress={drag.press}
        onSettings={openSettings}
        onIssueSource={setChoosingFor}
        linearAt={linearAt}
        hidden={sidebarHidden}
        onHide={() => showSidebar(false)}
        hideRef={hideRef}
        version={update?.current ?? null}
        newVersion={newVersion}
        onUpdate={askUpdate}
      />
      <main className="main" ref={mainRef}>
        <div className="main-content">
          {sidebarHidden && (
            <ShowSidebar ref={showRef} needsYou={sessions.filter((s) => shownState(s) === "needs_you").length} onShow={() => showSidebar(true)} />
          )}
          <WarningsBanner warnings={warnings} status={sidebarHidden ? status : null} />
          {synced && workspace && fullSession ? (
            <FullSize
              workspace={workspace}
              sessions={sessions}
              session={fullSession}
              live={live}
              perRow={perRow}
              liveSize={liveSize}
              briefs={briefs}
              briefFor={briefFor}
              onBrief={setBriefFor}
              term={term}
              active={active}
              focusAsked={focusAsked}
              onPick={showFull}
              waiting={next === null ? null : waitingCount(waiting)}
              onNext={goToNext}
              onOrchestrator={askOrchestrator}
              onRestart={askRestart}
              onAppAction={runAction}
              backTo={grid ? "grid" : "canvas"}
            />
          ) : synced && workspace && grid ? (
            <Grid
              ref={gridRef}
              workspace={workspace}
              sessions={sessions}
              perRow={gridPerRow}
              selected={selected}
              term={term}
              active={active}
              briefs={briefs}
              briefFor={briefFor}
              onBrief={setBriefFor}
              scroll={gridScroll}
              waiting={next === null ? null : waitingCount(waiting)}
              onNext={goToNext}
              onSelect={select}
              onFull={showFull}
              onGoTo={goTo}
              onBack={() => setGrid(false)}
              onAppAction={runAction}
            />
          ) : synced && workspace ? (
            <Canvas
              key={workspace.id}
              ref={canvasRef}
              workspace={workspace}
              sessions={sessions}
              messages={messages}
              briefs={briefs}
              briefFor={briefFor}
              onBrief={setBriefFor}
              live={live}
              perRow={perRow}
              liveSize={liveSize}
              selected={sessions.some((s) => s.id === selected) ? selected : null}
              term={term}
              active={active}
              back={back?.ws === workspace.id ? back.view : undefined}
              onSelect={select}
              onLive={setLive}
              onLiveAll={setLiveAll}
              onMoved={onMoved}
              onMoveFailed={onMoveFailed}
              onTidy={onTidy}
              onCreated={onCreated}
              onLateError={onLateSession}
              onOrchestrator={askOrchestrator}
              onRestart={askRestart}
              onGrid={openGrid}
              onGoTo={goTo}
              onAppAction={runAction}
            />
          ) : (
            <div className="empty">{status ? null : <p>Loading…</p>}</div>
          )}
          {panel && inPanel && (
            <SessionPanel
              key={panel.id}
              session={sessions.find((s) => s.id === panel.id)!}
              view={inPanel}
              parentName={parentName(sessions, panel.id)}
              opened={panel}
              onClose={() => setPanel(null)}
              onOpenTerminal={goToSession}
            />
          )}
        </div>
        {sidebarHidden && newVersion !== null && (
          <div className="update-row">
            <UpdateBadge version={newVersion} onClick={askUpdate} />
          </div>
        )}
      </main>
      {wsDialog && (
        <WorkspaceDialog
          base={home}
          onClose={() => setWsDialog(false)}
          onCreated={(w) => {
            setWsDialog(false);
            setWorkspaces((list) => reduceWorkspaces(list, { type: "workspace_added", workspace: w }));
            selectWorkspace(w.id);
          }}
          onLateError={(name, why) => setLateError({ what: `Couldn't create ${name}`, why })}
        />
      )}
      {menu}
      {lateError && (
        <AlertDialog title={lateError.what} close="Close" unreadMs={UNREAD_MS} onClose={() => setLateError(null)}>
          <p className="error">{lateError.why}</p>
        </AlertDialog>
      )}
      {choosing && (
        <IssueSourceDialog
          workspace={choosing}
          linked={sessions.filter((s) => (s.workspace ?? DEFAULT_WORKSPACE_ID) === choosing.id && briefs.get(s.id)?.issue).length}
          onSettings={() => {
            setChoosingFor(null);
            setSettingsOpen(true);
          }}
          onClose={() => setChoosingFor(null)}
        />
      )}
      {settingsOpen && (
        <SettingsDialog
          perRow={perRow}
          onPerRow={(n) => {
            savePerRow(n);
            setPerRow(n);
          }}
          gridPerRow={gridPerRow}
          onGridPerRow={(n) => {
            saveGridPerRow(n);
            setGridPerRow(n);
          }}
          engine={engine}
          onEngine={pickEngine}
          settings={settings}
          onWriter={onWriter}
          onLinear={() => setLinearAt((n) => n + 1)}
          update={update}
          onCheck={checkForUpdate}
          onUpdate={() => {
            // The question takes the focus: the button these were opened from must not.
            settingsFrom.current = null;
            setSettingsOpen(false);
            askUpdate();
          }}
          onClose={() => setSettingsOpen(false)}
        />
      )}
      {update && updating && (
        <UpdateDialog
          // A failure from before this dialog isn't shown in it.
          update={updating === "asked" && update.install.state === "failed" ? { ...update, install: { state: "idle" } } : update}
          unsent={hasDraft(sessions) || hasRemark(sessions) || hasDialogText(sessions, dialogs)}
          onClose={() => setUpdating(null)}
        />
      )}
      {toRemove && (
        <RemoveWorkspaceDialog
          workspace={toRemove}
          sessions={sessions}
          onClose={() => setRemoving(null)}
          onRemoved={() => dropWorkspace(toRemove.id)}
        />
      )}
      {asked?.about === "orchestrator" && askedNow && (
        <OrchestratorDialog session={askedNow} sessions={sessions} onClose={() => setAsked(null)} />
      )}
      {asked?.about === "restart" && <RestartDialog session={askedNow ?? asked.session} gone={!askedNow} onClose={() => setAsked(null)} />}
      {refusal && (
        <StartDialog
          session={refusedBy}
          worker={worker}
          issue={refusal.issue}
          why={refusal.why}
          onClose={() => setRefused(null)}
          onShowBrief={() => {
            if (!refusedBy) return;
            leaveDialogTo(refusedBy, null);
            showSession(refusedBy.id);
          }}
          onOpenTerminal={() => {
            if (!refusedBy) return;
            leaveDialogTo(refusedBy, AT_ONE_TO_ONE);
            openTerminal(refusedBy.id);
          }}
          onAnswer={() => {
            if (!refusedBy) return;
            setRefused(null);
            panels.answer(refusedBy.id, true);
          }}
          onSendAnyway={() => {
            setRefused(null);
            if (refusedBy) void start(refusal.issue, refusedBy.id, false, refusal.replace);
          }}
          onShowWorker={() => {
            if (!worker) return;
            leaveDialogTo(worker, null);
            const onCanvas = fullRef.current === null && !gridRef.current;
            // Also if a terminal was in use: this is where the user goes now.
            if (onCanvas) setSelected(worker.id);
            showSession(worker.id);
            if (onCanvas) canvasRef.current?.show(worker.id);
          }}
          onNewChild={() => {
            setRefused(null);
            // The other one that has the issue was named: it's meant.
            if (refusal.on) startChild(refusal.issue, refusal.on, refusal.why.reason === "already_on");
          }}
          onSwitch={() => {
            setRefused(null);
            if (refusedBy && refusal.why.reason === "has_issue") {
              void start(refusal.issue, refusedBy.id, hasUnsent(refusedBy.id), refusal.why.issue.key);
            }
          }}
        />
      )}
      {picking && (
        <SubIssueDialog
          issue={picking.issue}
          list={picking.list}
          lead={pickedLead}
          workerOn={(key) => workerOn(key, picking.ws, sessions, briefs)}
          onLead={(lead) => startOneOf(picking.ws, picking.issue.key, picking.position, { lead })}
          onChild={async (issue, lead) => {
            await startOneOf(picking.ws, issue.key, childPosition(picking.ws, lead.id), { parent: lead.id, anyway: false });
          }}
          onDone={(lead) => {
            stopPicking(picking.ws);
            showNew(lead, picking.onto !== null);
          }}
          onLateError={(failed) =>
            onLateSession(failed.map((f) => f.key).join(", "), failed.length === 1 ? failed[0]!.why : failed.map((f) => `${f.key}: ${f.why}`).join(" "))
          }
          onOneSession={() => {
            stopPicking(picking.ws);
            startWhole(picking);
          }}
          onClose={() => stopPicking(picking.ws)}
        />
      )}
      {drag.ghost}
    </div>
    </RenameContext>
    </TitlesContext>
    </PanelContext>
    </AppleContext>
  );
}
