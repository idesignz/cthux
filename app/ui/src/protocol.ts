// TypeScript mirror of crates/cthux-proto/src/control.rs. Same snake_case
// values as the serde encoding; keep the two in step.

export type Agent = "claude" | "shell";

export type SessionState = "working" | "needs_you" | "idle" | "unknown";

export type ErrorCode = "name_taken" | "name_invalid" | "cwd_missing" | "spawn_failed" | "bad_request";

/** Canvas position in rounded pixels. */
export interface Pos {
  x: number;
  y: number;
}

export interface WorkspaceInfo {
  id: string;
  name: string;
  folder: string;
  /** Arranged: the app computes the positions of its cards. */
  tidy: boolean;
  /** Absent: GitHub, by the folder's repository. */
  issues?: IssueSource;
}

export interface LinearTeam {
  id: string;
  /** What the keys of its issues begin with, like `SHOP`. */
  key: string;
  name: string;
}

/** Where a workspace's issues come from. */
export type IssueSource = { tracker: "github" } | { tracker: "linear"; team: LinearTeam };

/** Whether cthux can read from Linear. */
export type LinearStatus =
  | { state: "not_connected" }
  | { state: "connected"; name: string; organisation: string }
  | { state: "key_refused" }
  | { state: "key_denied" }
  | { state: "failed" };

export interface LinearTeams {
  teams: LinearTeam[];
  problem?: IssueProblem | null;
}

/** Fills `tidy` for an rlyehd that doesn't know it yet. */
export function normalizeWorkspace(w: Omit<WorkspaceInfo, "tidy"> & { tidy?: boolean }): WorkspaceInfo {
  return { ...w, tidy: w.tidy ?? false };
}

export const DEFAULT_WORKSPACE_ID = "default";

/** A question the agent asked in the text that ended its turn. */
export interface OpenQuestion {
  /** The sentence that asks. */
  line: string;
  /** The paragraph it is in, word for word. */
  text: string;
  /** The whole message; null from an older service. */
  context: string | null;
}

export type PullState = "open" | "draft" | "merged" | "closed";

/** A pull request of a session's work. */
export interface PullRequest {
  /** `owner/repo`. */
  repo: string;
  number: number;
  url: string;
  /** Empty until it was read. */
  title: string;
  state: PullState;
}

/** The work of another session, in another worktree of the same repository, would conflict with this one's. */
export interface Clash {
  /** The id of the other session. */
  with: string;
  /** The first files in which they conflict, from the top of the repository. */
  files: string[];
  /** How many there are. */
  count: number;
}

/** `writing`: its turn goes on. `replied`: the user has sent a prompt since, and the agent hasn't said what that settled. */
export type AskedStage = "writing" | "open" | "replied";

/** A question a session registered for the user. */
export interface AskedQuestion {
  /** Unique across cthux, never used again. */
  number: number;
  text: string;
  /** What to try, one by one: `text` is finished work that waits for the user's signoff. Empty: a question. */
  steps: string[];
  /** The session it is about, if not the one that asks: its id, and its name then. */
  about: string | null;
  about_name: string | null;
  /** Milliseconds since the epoch. */
  at: number;
  stage: AskedStage;
  /** The message that ended the turn it was asked in; null while that isn't written, or not known. */
  context: string | null;
}

/** What the tool that wants a permission would do. */
export type PermissionDetail =
  | { kind: "command"; command: string }
  | { kind: "write"; file: string; content: string }
  /** `all`: wherever `old` is found. */
  | { kind: "edit"; file: string; old: string; new: string; all: boolean }
  /** The tool's input, as indented JSON. */
  | { kind: "other"; input: string };

export interface ChoiceQuestion {
  text: string;
  header: string | null;
  multiple: boolean;
  options: { label: string; description: string | null }[];
}

export type DialogAsk =
  /** `note`: what the agent says it is for. `warnings`: what cthux says about how it would run. */
  | { kind: "permission"; tool: string; note: string | null; warnings: string[]; detail: PermissionDetail }
  | { kind: "choice"; questions: ChoiceQuestion[] };

/** A dialog of an agent that can be answered here. */
export interface DialogInfo {
  id: number;
  /** Milliseconds since the epoch. */
  at: number;
  /** From an agent in the background: the terminal doesn't show it while it waits here. */
  background: boolean;
  /** What the agent wrote before it. */
  said: string | null;
  /** `ask` isn't all of it: only the terminal can answer it. */
  cut: boolean;
  ask: DialogAsk;
}

export type DialogDecision =
  | { decision: "allow" }
  | { decision: "deny"; reason?: string }
  /** One answer for each question, in their order. */
  | { decision: "choose"; answers: string[] }
  /** None from here: the agent's own dialog is to be answered. */
  | { decision: "terminal" };

/** What a running Claude was started with, as to who decides for whom. */
export interface Told {
  /** That it is an orchestrator itself. */
  orchestrator: boolean;
  /** As one, that it decides for the sessions below it. */
  answers: boolean;
  /** The session id of the orchestrator above it, and its name. */
  by: string | null;
  by_name: string | null;
  /** That `by` decides for it. */
  by_decides: boolean;
  /** The `instructions_hash` it was started with; null: the prefilled ones. */
  instructions: string | null;
}

export interface SessionInfo {
  id: string;
  name: string;
  agent: Agent;
  cwd: string;
  state: SessionState;
  socket: string;
  agent_session_id: string | null;
  workspace: string | null;
  parent: string | null;
  position: Pos | null;
  done: boolean;
  agent_cwd: string | null;
  activity: string | null;
  /** The user's own words for what it is about; null: none (see `titleOf`). */
  title: string | null;
  /** The agent running now where it differs from `agent`; null if rlyehd leaves it out. */
  running: Agent | null;
  /** The folder the agent session started in: it resumes there; null if unknown. */
  agent_session_cwd: string | null;
  /** Milliseconds since the epoch; null in sessions saved before it existed. */
  created_at: number | null;
  /** Asked in plain text and still open: the session needs you, whatever `state` says (see `shownState`). */
  question: OpenQuestion | null;
  /** It leads the sessions below it. */
  orchestrator: boolean;
  /** As an orchestrator, it also decides for them; else they ask the user. */
  answers: boolean;
  /** What its running Claude was started with; null: nothing. */
  told: Told | null;
  /** Whether its agent session was ever prompted; null (older sessions): taken as true. */
  prompted: boolean | null;
  /** How often it was restarted. */
  run: number;
  /** An orchestrator's, as the user edited them; null: the prefilled ones. */
  instructions: string | null;
  /** Changes with `instructions`; compare it with `Told.instructions`. */
  instructions_hash: string | null;
  /** The questions it asked that are open, oldest first. */
  asked: AskedQuestion[];
  /** The newest last. */
  pulls: PullRequest[];
  /** Since when a dialog or a plain-text question waits, in milliseconds since the epoch. */
  waiting_since: number | null;
  /** How many questions the open dialog has; 0 if that isn't known. */
  dialog: number;
  clashes: Clash[];
  /** As an orchestrator, there is something to tell it (`send_notice`). */
  notice: boolean;
  /** How many of its dialogs wait for an answer here: it needs you then, whatever `state` says. */
  dialogs: number;
  /** How many of those are from agents in the background: its terminal doesn't show them, and takes prompts meanwhile. */
  dialogs_background: number;
  /** How many may be open that only its terminal can answer. */
  dialogs_in_terminal: number;
}

/** What an orchestrator is told: cthux's own part, and the instructions after it unless the user edits them. */
export interface OrchestratorText {
  fixed: string;
  prefilled: string;
}

/** A message one session sent another, as cthux saw it. */
export interface MessageInfo {
  id: number;
  from: string | null;
  from_name: string;
  to: string | null;
  to_name: string;
  text: string;
  summary: string | null;
  at: number;
  read: boolean;
}

/** What runs in the session now: `running`, else `agent`. */
export function runningAgent(s: SessionInfo): Agent {
  return s.running ?? s.agent;
}

/** Fills the fields an older rlyehd leaves out. */
export function normalizeSession(s: Partial<SessionInfo> & Pick<SessionInfo, "id" | "name" | "agent" | "cwd" | "state" | "socket">): SessionInfo {
  return {
    ...s,
    agent_session_id: s.agent_session_id ?? null,
    workspace: s.workspace ?? null,
    parent: s.parent ?? null,
    position: s.position ?? null,
    done: s.done ?? false,
    agent_cwd: s.agent_cwd ?? null,
    activity: s.activity ?? null,
    title: s.title ?? null,
    running: s.running ?? null,
    agent_session_cwd: s.agent_session_cwd ?? null,
    created_at: s.created_at ?? null,
    question: s.question ? { ...s.question, context: s.question.context ?? null } : null,
    orchestrator: s.orchestrator ?? false,
    // Before there was a choice, every orchestrator decided.
    answers: s.answers ?? true,
    told: s.told
      ? { ...s.told, answers: s.told.answers ?? true, by_decides: s.told.by_decides ?? true, instructions: s.told.instructions ?? null }
      : null,
    prompted: s.prompted ?? null,
    run: s.run ?? 0,
    instructions: s.instructions ?? null,
    instructions_hash: s.instructions_hash ?? null,
    asked: (s.asked ?? []).map((q) => ({ ...q, steps: q.steps ?? [], about: q.about ?? null, about_name: q.about_name ?? null, context: q.context ?? null })),
    pulls: s.pulls ?? [],
    waiting_since: s.waiting_since ?? null,
    dialog: s.dialog ?? 0,
    clashes: s.clashes ?? [],
    notice: s.notice ?? false,
    dialogs: s.dialogs ?? 0,
    dialogs_background: s.dialogs_background ?? 0,
    dialogs_in_terminal: s.dialogs_in_terminal ?? 0,
  };
}

/** Sub-issues of an issue: how many are done out of how many. */
export interface SubIssues {
  done: number;
  total: number;
}

/** An issue as a session links to it. */
export interface IssueRef {
  /** `#799` on GitHub, `SHOP-754` in Linear. */
  key: string;
  title: string;
  url: string;
  open: boolean;
  subs?: SubIssues | null;
}

/** An issue in the sidebar list. */
export interface IssueInfo {
  key: string;
  title: string;
  url: string;
  /** The key of the parent issue, if it is a sub-issue. */
  parent?: string | null;
  subs?: SubIssues | null;
  /** RFC 3339, UTC. */
  updated_at: string;
  /** Assigned to you. Only Linear says so. */
  mine?: boolean;
  /** Where it is in the team's workflow, in the team's words. Only Linear says so. */
  status?: string | null;
}

/** An open sub-issue to choose from. */
export interface SubIssueInfo {
  issue: IssueInfo;
  /** The first sentence of its text, for as long as there is no brief. */
  start?: string | null;
  /** What it is about. */
  about?: string | null;
  /** That is on its way: a `sub_brief` event follows. */
  writing: boolean;
}

/** The open sub-issues of an issue, in the tracker's order. */
export interface SubIssueList {
  issues: SubIssueInfo[];
  /** How many more are in another repository or team. */
  elsewhere: number;
}

/** Why a workspace has no issue list. */
export type IssueProblem = "no_project" | "no_tool" | "signed_out" | "failed" | "key_refused" | "key_denied" | "team_gone";

/** A workspace's open issues, newest change first. */
export interface IssueList {
  workspace: string;
  issues?: IssueInfo[];
  /** There are more open issues than `issues` holds. */
  more?: boolean;
  problem?: IssueProblem | null;
}

/** An open question the agent put to the user. */
export interface Question {
  text: string;
  choices?: string[];
}

/** The agent's last message; `at` in milliseconds since the epoch. */
export interface Report {
  text: string;
  at: number;
}

/** An issue cthux thinks the session works on. */
export interface Suggestion {
  issue: IssueRef;
  /** It would replace an open linked issue. */
  switch: boolean;
}

/** Which model writes the briefs. */
export type BriefWriter = "apple" | "claude";

/** What a card shows about its session; `session` is the only field always present. */
export interface BriefInfo {
  session: string;
  issue?: IssueRef | null;
  suggestion?: Suggestion | null;
  /** The short name (at most 40 characters). */
  name?: string | null;
  about?: string | null;
  /** What is finished. From Claude only: Apple's model leaves it out. */
  done?: string[];
  /** The next steps. From Claude only. */
  next?: string[];
  report?: Report | null;
  /** Headlines of what the agent reported so far, newest first, at most 6. */
  so_far?: Report[];
  questions?: Question[];
  /** A summary is being written. */
  writing?: boolean;
  /** The last attempt to write one failed. */
  failed?: boolean;
  /** A prompt sent to the agent got no reaction for 10 seconds. */
  not_picked_up?: boolean;
  /** Milliseconds since the epoch. */
  written_at?: number | null;
  written_by?: BriefWriter | null;
}

/** A brief with every field present. */
export type Brief = Required<BriefInfo>;

/** Fills the fields the service leaves out (an older one may). */
export function normalizeBrief(b: BriefInfo): Brief {
  return {
    session: b.session,
    issue: b.issue ?? null,
    suggestion: b.suggestion ?? null,
    name: b.name ?? null,
    about: b.about ?? null,
    done: b.done ?? [],
    next: b.next ?? [],
    report: b.report ?? null,
    so_far: b.so_far ?? [],
    questions: b.questions ?? [],
    writing: b.writing ?? false,
    failed: b.failed ?? false,
    not_picked_up: b.not_picked_up ?? false,
    written_at: b.written_at ?? null,
    written_by: b.written_by ?? null,
  };
}

export interface BriefSettings {
  writer: BriefWriter;
  /** Why Apple's model can't be used; null: it can. */
  apple_problem?: string | null;
}

/** Why an issue isn't started in a session, or in a new one. */
export type Blocked =
  | { reason: "has_issue"; issue: IssueRef }
  | { reason: "no_agent" }
  | { reason: "needs_you" }
  | { reason: "starting" }
  | { reason: "working" }
  | { reason: "unsent_text" }
  | { reason: "not_open" }
  /** The orchestrator it is for decides for `session`, which has the issue open already. */
  | { reason: "already_on"; session: string; name: string; issue: IssueRef };

export type Request =
  | { op: "list" }
  | {
      op: "create";
      name: string;
      agent: Agent;
      cwd: string;
      workspace?: string | null;
      parent?: string | null;
      position?: Pos | null;
      orchestrator?: boolean;
      answers?: boolean;
      instructions?: string | null;
    }
  | { op: "list_workspaces" }
  | { op: "create_workspace"; name: string; folder: string }
  | { op: "remove_workspace"; id: string }
  | { op: "set_position"; id: string; position: Pos }
  | { op: "set_done"; id: string; done: boolean }
  | { op: "set_title"; id: string; title?: string | null }
  | { op: "set_unsent"; id: string; unsent: boolean }
  | { op: "set_parent"; id: string; parent?: string | null }
  | { op: "set_orchestrator"; id: string; on: boolean; answers?: boolean; instructions?: string | null }
  | { op: "orchestrator_text"; parent?: string | null; id?: string | null; answers?: boolean }
  | { op: "set_tidy"; workspace: string; tidy: boolean }
  | { op: "subscribe" }
  | { op: "input_seen"; id: string }
  | { op: "hook"; id: string; payload: unknown; agent?: Agent | null }
  | { op: "agent_started"; id: string; agent: Agent }
  | { op: "list_messages" }
  | { op: "version" }
  | { op: "status" }
  | { op: "list_issues"; workspace: string }
  | { op: "start_issue"; id: string; key: string; unsent?: boolean; replace?: string | null }
  | { op: "create_for_issue"; workspace: string; key: string; position?: Pos | null; parent?: string | null; anyway?: boolean; lead?: string[] }
  | { op: "list_sub_issues"; workspace: string; key: string }
  | { op: "drop_sub_briefs"; workspace: string }
  | { op: "unlink_issue"; id: string }
  | { op: "accept_suggestion"; id: string }
  | { op: "dismiss_suggestion"; id: string }
  | { op: "refresh_brief"; id: string }
  | { op: "list_briefs" }
  | { op: "set_brief_writer"; writer: BriefWriter }
  | { op: "get_brief_settings" }
  | { op: "ask_user"; by: string; text: string; about?: string | null; anyway?: boolean; steps?: string[] }
  | { op: "send_answer"; id: string; numbers: number[]; asked?: string; text: string; unsent?: boolean }
  | { op: "send_verdict"; id: string; number: number; text: string; unsent?: boolean }
  | { op: "send_notice"; id: string; unsent?: boolean }
  | { op: "close_asked"; by: string; numbers: number[] }
  | { op: "list_asked"; by: string }
  | { op: "answer_dialog"; id: string; dialog: number; decision: DialogDecision }
  | { op: "list_dialogs" }
  | { op: "dismiss_question"; id: string; number?: number | null }
  | { op: "shutdown" };

export type Response =
  | { type: "sessions"; sessions: SessionInfo[] }
  | { type: "created"; session: SessionInfo }
  | { type: "workspaces"; workspaces: WorkspaceInfo[] }
  | { type: "workspace_created"; workspace: WorkspaceInfo }
  | { type: "messages"; messages: MessageInfo[] }
  | { type: "ok" }
  | { type: "error"; code: ErrorCode; message: string; suggestion: string | null }
  | { type: "version"; version: string; build: string; proto: number; pid: number }
  | { type: "status"; warnings: string[] }
  | { type: "issues"; list: IssueList }
  | { type: "sub_issues"; list: SubIssueList }
  | { type: "blocked"; blocked: Blocked }
  | { type: "briefs"; briefs: BriefInfo[] }
  | { type: "brief_settings"; settings: BriefSettings }
  | ({ type: "orchestrator_text" } & OrchestratorText)
  | { type: "asked"; number: number | null; open: AskedQuestion[] };

/**
 * rlyehd's events. A newer rlyehd may send types not listed here (Rust's
 * `Event::Unknown`, which the app drops); code reading events ignores them.
 */
export type Event =
  | { type: "session_added"; session: SessionInfo }
  | { type: "session_removed"; id: string }
  | { type: "state_changed"; id: string; state: SessionState }
  | { type: "workspace_added"; workspace: WorkspaceInfo }
  | { type: "workspace_updated"; workspace: WorkspaceInfo }
  | { type: "workspace_removed"; id: string }
  | { type: "session_updated"; session: SessionInfo }
  | { type: "message"; message: MessageInfo }
  | { type: "warnings"; warnings: string[] }
  | { type: "brief"; brief: BriefInfo }
  | { type: "sub_brief"; workspace: string; key: string; about: string | null }
  | { type: "brief_settings_changed"; settings: BriefSettings }
  | { type: "dialogs"; session: string; dialogs: DialogInfo[] };

/** What `create_session` rejects with (the Rust `CreateError`). */
export interface CreateError {
  code: ErrorCode;
  message: string;
  suggestion: string | null;
}

/** What `term_style` returns: the user's Ghostty look, where set. */
export interface TermStyle {
  font_family: string | null;
  font_size: number | null;
  background: string | null;
  foreground: string | null;
}

/** The app updating itself; mirror of `UpdateState` in app/src-tauri/src/update.rs. */
export interface UpdateState {
  current: string;
  /** False: this build doesn't update itself. */
  supported: boolean;
  available: { version: string; notes: string } | null;
  check: { state: "idle" | "checking" | "done" } | { state: "failed"; why: string };
  install: { state: "idle" | "installing" } | { state: "loading"; percent: number | null } | { state: "failed"; why: string };
}
