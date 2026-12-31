// Typed wrappers for the Tauri commands in app/src-tauri/src/lib.rs.

import { Channel, invoke } from "@tauri-apps/api/core";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { open } from "@tauri-apps/plugin-dialog";
import {
  normalizeWorkspace,
  type Agent,
  type Blocked,
  type BriefSettings,
  type BriefWriter,
  DialogDecision,
  type CreateError,
  type Event,
  type IssueList,
  type IssueSource,
  type LinearStatus,
  type LinearTeams,
  type OrchestratorText,
  type Pos,
  type SubIssueList,
  type SessionInfo,
  type TermStyle,
  type UpdateState,
  type WorkspaceInfo,
} from "./protocol";
import { isReplayEnd, isStreamEnd, type StreamEnd } from "./stream";

/** Whether this copy of the app has to be moved to Applications before it may start anything. */
export const mustMove = () => invoke<boolean>("must_move");

/** That page of System Settings. */
export const openAppleIntelligence = () => invoke<void>("open_apple_intelligence");

export const quit = () => invoke<void>("quit");

export const listSessions = () => invoke<SessionInfo[]>("list_sessions");

/** Rejects with a `CreateError`. */
export const createSession = (
  name: string,
  agent: Agent,
  cwd: string,
  opts: { workspace?: string; parent?: string; x?: number; y?: number; orchestrator?: boolean; answers?: boolean; instructions?: string | null } = {},
) => invoke<SessionInfo>("create_session", { name, agent, cwd, ...opts });

/** Mirror of the Rust `PathCompletion`. */
export interface PathCompletion {
  completions: string[];
  common_prefix: string;
}

export const listWorkspaces = () =>
  invoke<WorkspaceInfo[]>("list_workspaces").then((ws) => ws.map(normalizeWorkspace));

/** Rejects with a `CreateError`. */
export const createWorkspace = (name: string, folder: string) =>
  invoke<WorkspaceInfo>("create_workspace", { name, folder }).then(normalizeWorkspace);

export const setPosition = (id: string, x: number, y: number) => invoke<void>("set_position", { id, x, y });

/** Whether the session's prompt holds text that isn't sent. */
export const setUnsent = (id: string, unsent: boolean) => invoke<void>("set_unsent", { id, unsent });
/** The user's words for what the session is about; null: none any more. Rejects with a `CreateError`. */
export const setTitle = (id: string, title: string | null) => invoke<void>("set_title", { id, title });
export const setDone = (id: string, done: boolean) => invoke<void>("set_done", { id, done });

/** Ticks off registered question `number` of session `id`, or, with null, its plain-text question. */
export const dismissQuestion = (id: string, number: number | null) => invoke<void>("dismiss_question", { id, number });

/** The user's decision on dialog `dialog` of session `id`. Rejects with a `CreateError` if it is over, or that is no answer to it. */
export const answerDialog = (id: string, dialog: number, decision: DialogDecision) => invoke<void>("answer_dialog", { id, dialog, decision });

/**
 * Types the user's answer to the questions `numbers` of session `id`, or,
 * without numbers, to its plain-text question `asked`, and sends it, which
 * closes them; else says why not. `unsent`: its prompt holds text that isn't
 * sent. Rejects with a `CreateError`.
 */
export const sendAnswer = (id: string, numbers: number[], asked: string | null, text: string, unsent: boolean) =>
  invoke<Blocked | null>("send_answer", { id, numbers, asked, text, unsent });

/**
 * Types the user's verdict on finished work `number` into session `id` and
 * sends it, which closes the work; else says why not. `unsent`: its prompt
 * holds text that isn't sent. Rejects with a `CreateError`.
 */
export const sendVerdict = (id: string, number: number, text: string, unsent: boolean) =>
  invoke<Blocked | null>("send_verdict", { id, number, text, unsent });

/**
 * Has rlyehd type into orchestrator `id` which of its sessions would conflict;
 * else says why not. `unsent`: its prompt holds text that isn't sent.
 */
export const sendNotice = (id: string, unsent: boolean) => invoke<Blocked | null>("send_notice", { id, unsent });

/** Puts session `id` below `parent`, or below nobody. Rejects with a `CreateError` that says why not. */
export const setParent = (id: string, parent: string | null) => invoke<void>("set_parent", { id, parent });

/**
 * Makes a Claude session an orchestrator, or stops it being one. `answers`: it
 * decides for the sessions below it, too. `instructions` replace its own;
 * without them, the prefilled ones apply.
 */
export const setOrchestrator = (id: string, on: boolean, answers: boolean, instructions?: string | null) =>
  invoke<void>("set_orchestrator", { id, on, answers, instructions });

/** What an orchestrator is told: a new one below `parent`, or session `id` where it is now; `answers`: one that decides. */
export const orchestratorText = (of: { parent?: string; id?: string; answers: boolean }) => invoke<OrchestratorText>("orchestrator_text", of);

/**
 * Restarts an idle Claude session in place: its conversation and card stay.
 * Resolves to null once it runs again, else to why it can't be; rejects with
 * a `CreateError`. Takes seconds, as its Claude ends first.
 */
export const restartSession = (id: string) => invoke<Blocked | null>("restart_session", { id });

/** Removes a workspace and ends every session in it. */
export const removeWorkspace = (id: string) => invoke<void>("remove_workspace", { id });

export const setTidy = (workspace: string, tidy: boolean) => invoke<void>("set_tidy", { workspace, tidy });

/** Where the repository a session works in is on the web; null if it has none. */
export const repoAddress = (id: string) => invoke<string | null>("repo_address", { id });

/** The open issues of a workspace. Takes as long as `gh` or Linear does (up to a minute or more). `asked`: by the user, so macOS may ask for the Linear key again after a no. */
export const listIssues = (workspace: string, asked: boolean) => invoke<IssueList>("list_issues", { workspace, asked });

/**
 * Types the issue's phrase into session `id`. Resolves to null once it is
 * started, else to why it can't be; rejects with a `CreateError`. It reads the
 * issue through `gh` first, which takes seconds, and has no time limit here.
 * `unsent`: the prompt holds text that isn't sent yet. `replace`: the key of
 * the session's open issue, as the user saw it, whose place it takes; that one
 * stays if this one isn't started.
 */
export const startIssue = (id: string, key: string, unsent: boolean, replace?: string) =>
  invoke<Blocked | null>("start_issue", { id, key, unsent, replace: replace ?? null });

/**
 * Creates a Claude session in the workspace that starts on the issue: named
 * for it, and linked. Else says why it can't be; then there is no session.
 * Rejects with a `CreateError`. As slow as `startIssue`. `position`: null in
 * an arranged workspace. `parent`: the session it goes below; `anyway`: also
 * if one that this orchestrator decides for has the issue already. `lead`: the
 * keys of the sub-issues that start below it next, which makes it an orchestrator.
 */
export const createForIssue = (workspace: string, key: string, position: Pos | null, opts: { parent?: string; anyway?: boolean; lead?: string[] } = {}) =>
  invoke<{ session: SessionInfo } | { blocked: Blocked }>("create_for_issue", {
    workspace,
    key,
    position: position && { x: Math.round(position.x), y: Math.round(position.y) },
    parent: opts.parent ?? null,
    anyway: opts.anyway ?? false,
    lead: opts.lead ?? [],
  });

/**
 * The open sub-issues of an issue. Rejects with a `CreateError` that says why
 * they can't be read. As slow as `startIssue`. Their briefs come as
 * `sub_brief` events, also before this resolves.
 */
export const listSubIssues = (workspace: string, key: string) => invoke<SubIssueList>("list_sub_issues", { workspace, key });

/** The briefs of sub-issues that nobody has begun aren't written. */
export const dropSubBriefs = (workspace: string) => invoke<void>("drop_sub_briefs", { workspace });

export const unlinkIssue = (id: string) => invoke<void>("unlink_issue", { id });

/** Links the issue suggested for session `id`. It's read again first: if it's closed by then, only the suggestion goes. */
export const acceptSuggestion = (id: string) => invoke<void>("accept_suggestion", { id });

/** The issue suggested for session `id` isn't what it works on: it won't be suggested there again. */
export const dismissSuggestion = (id: string) => invoke<void>("dismiss_suggestion", { id });

export const refreshBrief = (id: string) => invoke<void>("refresh_brief", { id });

export const setBriefWriter = (writer: BriefWriter) => invoke<void>("set_brief_writer", { writer });

/** Which model writes the briefs, and why Apple's can't be used, if so. */
export const getBriefSettings = () => invoke<BriefSettings>("get_brief_settings");

/** Keeps the key if Linear accepts it, and says whose it is or why not. Rejects with a `CreateError` if it can't be kept. */
export const connectLinear = (key: string) => invoke<LinearStatus>("connect_linear", { key });
export const getLinear = () => invoke<LinearStatus>("get_linear");
export const disconnectLinear = () => invoke<void>("disconnect_linear");
export const listLinearTeams = () => invoke<LinearTeams>("list_linear_teams");

/** Another source makes the workspace's sessions forget their issues. */
export const setIssueSource = (workspace: string, source: IssueSource) => invoke<void>("set_issue_source", { workspace, source });

/** Folder completions for `input`; a relative `input` starts at `base`. */
export const completePath = (input: string, base: string) => invoke<PathCompletion>("complete_path", { input, base });

/** The native folder picker, opened at `defaultPath` (absolute); resolves to the chosen folder, or null if cancelled. */
export async function pickFolder(defaultPath?: string): Promise<string | null> {
  const dir = await open({ directory: true, multiple: false, defaultPath });
  return typeof dir === "string" ? dir : null;
}

let notifyAllowed: Promise<boolean> | undefined;

/** A macOS notification; asks for permission the first time only. */
export async function notify(title: string, body: string): Promise<void> {
  notifyAllowed ??= isPermissionGranted()
    .then(async (ok) => ok || (await requestPermission()) === "granted")
    .catch(() => false);
  if (await notifyAllowed) sendNotification({ title, body });
}

export function isCreateError(e: unknown): e is CreateError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

/** rlyehd's events, starting with every live session as `session_added`. */
export function subscribe(onEvent: (ev: Event) => void): Promise<void> {
  const ch = new Channel<Event>();
  ch.onmessage = (ev) =>
    onEvent(
      ev.type === "workspace_added" || ev.type === "workspace_updated"
        ? { ...ev, workspace: normalizeWorkspace(ev.workspace) }
        : ev,
    );
  return invoke<void>("subscribe", { onEvent: ch });
}

/** The state of the app's own update: at once, then on each change. */
export function watchUpdate(on: (state: UpdateState) => void): Promise<void> {
  const ch = new Channel<UpdateState>();
  ch.onmessage = on;
  return invoke<void>("watch_update", { onState: ch });
}

export const checkForUpdate = () => void invoke("check_for_update").catch(logErr("check_for_update"));

/** Loads the offered version and restarts into it. */
export const installUpdate = () => void invoke("install_update").catch(logErr("install_update"));

/** Stops a load; an install goes on. */
export const cancelUpdate = () => void invoke("cancel_update").catch(logErr("cancel_update"));

export const inputSeen = (id: string) => invoke<void>("input_seen", { id });

/**
 * Attaches to session `id`: its terminal bytes arrive on `onBytes` (ack them
 * with `termAck` once parsed), `onReplayEnd` right after the replay's bytes,
 * then one `onEnd`. Resolves to the handle.
 */
export function attach(
  id: string,
  cols: number,
  rows: number,
  onBytes: (b: Uint8Array) => void,
  onEnd: (e: StreamEnd) => void,
  onReplayEnd?: () => void,
): Promise<number> {
  const ch = new Channel<ArrayBuffer | StreamEnd | { replay: "end" }>();
  ch.onmessage = (m) => {
    if (isStreamEnd(m)) onEnd(m);
    else if (isReplayEnd(m)) onReplayEnd?.();
    else onBytes(new Uint8Array(m as ArrayBuffer));
  };
  return invoke<number>("attach", { id, cols, rows, onBytes: ch });
}

const logErr = (what: string) => (e: unknown) => console.warn(`cthux: ${what}:`, e);

export const termInput = (handle: number, data: string) =>
  void invoke("term_input", { handle, data }).catch(logErr("term_input"));

export const termResize = (handle: number, cols: number, rows: number) =>
  void invoke("term_resize", { handle, cols, rows }).catch(logErr("term_resize"));

export const termAck = (handle: number, bytes: number) =>
  void invoke("term_ack", { handle, bytes }).catch(logErr("term_ack"));

export const detach = (handle: number) => void invoke("detach", { handle }).catch(logErr("detach"));

export const termStyle = () => invoke<TermStyle>("term_style");

export const homeDir = () => invoke<string>("home_dir");

export const clipboardWrite = (text: string) => void invoke("clipboard_write", { text }).catch(logErr("clipboard_write"));

/** Opens a web address in the default browser. */
export const openLink = (url: string) => void invoke("open_link", { url }).catch(logErr("open_link"));

/** Saves the stress view's results to `<CTHUX_HOME>/stress-results.json`; resolves to that path. */
export const saveStressResults = (json: string) => invoke<string>("save_stress_results", { json });
