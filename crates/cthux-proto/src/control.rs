use serde::{Deserialize, Serialize};
use crate::dialogs::*;
use crate::issues::*;
use std::path::PathBuf;

/// The control API's version (`Response::Version::proto`). Changes to it
/// stay additive: new requests, responses and events; old ones keep their
/// shape.
pub const CONTROL_PROTO_VERSION: u16 = 21;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Shell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Working,
    NeedsYou,
    Idle,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NameTaken,
    NameInvalid,
    CwdMissing,
    SpawnFailed,
    BadRequest,
}

/// A canvas position in rounded pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    /// Arranged: the app computes the positions of its cards.
    #[serde(default)]
    pub tidy: bool,
    #[serde(default, skip_serializing_if = "IssueSource::is_default")]
    pub issues: IssueSource,
}

/// The workspace sessions without one belong to.
pub const DEFAULT_WORKSPACE_ID: &str = "default";

/// A message one session sent another, as cthux saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageInfo {
    /// Assigned by rlyehd, increasing.
    pub id: u64,
    /// Sender session id; None: not a cthux session.
    pub from: Option<String>,
    pub from_name: String,
    /// Receiver session id; None: not a cthux session.
    pub to: Option<String>,
    pub to_name: String,
    pub text: String,
    /// The sender's one-line summary.
    pub summary: Option<String>,
    /// Milliseconds since the Unix epoch, first seen.
    pub at: u64,
    /// Seen arriving at the receiver.
    pub read: bool,
}

/// A question the agent asked in the text that ended its turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestion {
    /// The sentence that asks, as plain text.
    pub line: String,
    /// The paragraph it is in, word for word.
    pub text: String,
    /// The whole message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// Before there was a choice, every orchestrator decided.
fn yes() -> bool {
    true
}

/// What a running Claude was started with, as to who decides for whom. It is
/// only its launch that tells it: a change since then needs a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    /// That it is an orchestrator itself.
    pub orchestrator: bool,
    /// As one, that it decides for the sessions below it.
    #[serde(default = "yes")]
    pub answers: bool,
    /// The session id of the orchestrator above it.
    pub by: Option<String>,
    /// The name it was told `by` has.
    pub by_name: Option<String>,
    /// That `by` decides for it.
    #[serde(default = "yes")]
    pub by_decides: bool,
    /// The `instructions_hash` it was started with. `None`: the prefilled ones.
    #[serde(default)]
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Draft,
    Merged,
    /// Without a merge.
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// `owner/repo`.
    pub repo: String,
    pub number: u64,
    pub url: String,
    /// Empty until it was read.
    pub title: String,
    pub state: PullState,
}

/// The work of another session, in another worktree of the same repository,
/// would conflict with this one's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clash {
    /// The id of the other session.
    pub with: String,
    /// The first files in which they conflict, from the top of the repository.
    pub files: Vec<String>,
    /// How many there are.
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedStage {
    /// The turn it was asked in goes on: its context isn't written yet.
    Writing,
    Open,
    /// The user has sent a prompt since; the agent hasn't said what that settled.
    Replied,
}

/// A question a session registered for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedQuestion {
    /// Unique across cthux, never used again.
    pub number: u64,
    pub text: String,
    /// What to try, one by one: `text` is finished work that waits for the
    /// user's signoff. Empty: a question.
    #[serde(default)]
    pub steps: Vec<String>,
    /// The session it is about, if not the one that asks: its id, and its name then.
    pub about: Option<String>,
    pub about_name: Option<String>,
    /// Milliseconds since the epoch.
    pub at: u64,
    pub stage: AskedStage,
    /// The message that ended the turn it was asked in: it says what one needs to decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub state: SessionState,
    pub socket: PathBuf,
    pub agent_session_id: Option<String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub position: Option<Pos>,
    #[serde(default)]
    pub done: bool,
    /// The user's own words for what it is about. `None`: they gave none.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub agent_cwd: Option<PathBuf>,
    #[serde(default)]
    pub activity: Option<String>,
    /// The agent running in the session right now (`agent` until, say, a
    /// `claude` is typed by hand in a shell session). `None` only in
    /// sessions saved before it existed, where it means `agent`.
    #[serde(default)]
    pub running: Option<Agent>,
    /// The folder the agent session `agent_session_id` started in: it resumes there.
    #[serde(default)]
    pub agent_session_cwd: Option<PathBuf>,
    /// Milliseconds since the epoch, when it was created; gives siblings a
    /// lasting order. `None` in sessions saved before it existed.
    #[serde(default)]
    pub created_at: Option<u64>,
    /// Asked in plain text, until the user deals with it. The session needs
    /// you then, whatever `state` says; only `state` tells what may be typed.
    #[serde(default)]
    pub question: Option<OpenQuestion>,
    /// It leads the sessions below it. Set only by the user.
    #[serde(default)]
    pub orchestrator: bool,
    /// As an orchestrator, it also decides for them; else they ask the user.
    /// Set only by the user.
    #[serde(default = "yes")]
    pub answers: bool,
    /// What its running Claude was started with. `None`: nothing.
    #[serde(default)]
    pub told: Option<Told>,
    /// Whether its agent session was ever prompted (only then can it be
    /// resumed). `None` in sessions from before this: taken as true.
    #[serde(default)]
    pub prompted: Option<bool>,
    /// How often it was restarted.
    #[serde(default)]
    pub run: u32,
    /// What the user wants it to do as an orchestrator, where they edited
    /// that. `None`: the prefilled instructions.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Changes with `instructions`: comparing it with `Told::instructions`
    /// tells whether its running Claude knows them.
    #[serde(default)]
    pub instructions_hash: Option<String>,
    /// The questions it asked that are open, oldest first.
    #[serde(default)]
    pub asked: Vec<AskedQuestion>,
    /// Since when a dialog or a plain-text question waits, in milliseconds
    /// since the epoch.
    #[serde(default)]
    pub waiting_since: Option<u64>,
    /// The pull requests of its work, the newest last.
    #[serde(default)]
    pub pulls: Vec<PullRequest>,
    /// How many questions the open dialog has; 0 if that isn't known.
    #[serde(default)]
    pub dialog: u32,
    /// The sessions whose work would conflict with this one's.
    #[serde(default)]
    pub clashes: Vec<Clash>,
    /// As an orchestrator, there is something to tell it (see
    /// `Request::SendNotice`).
    #[serde(default)]
    pub notice: bool,
    /// How many of its dialogs wait for the app's answer: it needs you then,
    /// whatever `state` says.
    #[serde(default)]
    pub dialogs: u32,
    /// How many of those are from agents in the background: its terminal
    /// doesn't show them, and takes prompts meanwhile.
    #[serde(default)]
    pub dialogs_background: u32,
    /// How many may be open that only its terminal can answer. It needs you
    /// then, too, and nothing may be typed into it.
    #[serde(default)]
    pub dialogs_in_terminal: u32,
}

impl SessionInfo {
    /// What runs in the session now: `running`, else `agent`.
    pub fn running_agent(&self) -> Agent {
        self.running.unwrap_or(self.agent)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    List,
    Create {
        name: String,
        agent: Agent,
        cwd: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<Pos>,
        /// Only a Claude session can be one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        orchestrator: bool,
        /// It decides for the sessions below it, too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        answers: bool,
        /// An orchestrator's, if not the prefilled ones.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instructions: Option<String>,
    },
    ListWorkspaces,
    CreateWorkspace { name: String, folder: PathBuf },
    /// Removes a workspace (not the default one) and ends every session in
    /// it. Answered once that is saved; the processes end within seconds.
    RemoveWorkspace { id: String },
    SetPosition { id: String, position: Pos },
    SetDone { id: String, done: bool },
    /// The user's words for what session `id` is about, beside its name,
    /// which stays; none, or blank: they have none any more.
    SetTitle {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// Put session `id` below `parent`, a session of the same workspace that
    /// isn't below it, instead of where it is; none: below nobody.
    SetParent {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// Make session `id` an orchestrator, or stop it being one.
    /// `instructions` replace its own; none, or switching it off: the
    /// prefilled ones again.
    SetOrchestrator {
        id: String,
        on: bool,
        /// It decides for the sessions below it, too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        answers: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instructions: Option<String>,
    },
    /// End the idle Claude session `id` and start it again in place, with its
    /// conversation: answered `Ok` once it runs again (this takes seconds),
    /// or `Response::Blocked`.
    Restart { id: String },
    /// What an orchestrator is told: a new one below `parent`, or session
    /// `id` where it is now. Answered with `Response::OrchestratorText`.
    OrchestratorText {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// The text for one that decides for the sessions below it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        answers: bool,
    },
    SetTidy { workspace: String, tidy: bool },
    Subscribe,
    /// The user typed into the session. Sent while it needs the user, and for
    /// any key while a `StartIssue` for it is being answered.
    InputSeen { id: String },
    Hook {
        id: String,
        payload: serde_json::Value,
        /// Which agent's hook this is; absent from a bare `cthux-hook`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<Agent>,
    },
    /// An agent started (or stopped being `shell`) in the session.
    AgentStarted { id: String, agent: Agent },
    ListMessages,
    /// Which rlyehd this is (answered with `Response::Version`). An rlyehd
    /// older than this request answers `bad_request`.
    Version,
    /// Answered with `Response::Status`.
    Status,
    /// Where the repository that session `id` works in is on the web:
    /// answered with `Response::RepoAddress`.
    RepoAddress { id: String },
    /// Answered with `Response::Issues`. `asked`: by the user, so that macOS
    /// may ask them for the Linear key again after a no.
    ListIssues {
        workspace: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        asked: bool,
    },
    /// Start work on an issue in session `id`: answered `Ok`, or
    /// `Response::Blocked`. `unsent`: its prompt holds text that isn't sent
    /// yet, which blocks it; false once the user agreed to send that along.
    /// `replace`: the key of the session's open issue, as the user saw it,
    /// whose place this one takes; any other open one still blocks it. The
    /// old one stays linked if this one isn't started.
    /// Never for an orchestrator.
    StartIssue {
        id: String,
        key: String,
        #[serde(default)]
        unsent: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replace: Option<String>,
    },
    /// A new Claude session in the workspace that starts on the issue:
    /// answered `Created`, or `Blocked` (`NotOpen`, `AlreadyOn`), and then
    /// there is none. `parent`: a session of the workspace to put it below,
    /// whoever has the parent issue. `anyway`: also if a session that this
    /// parent decides for has the issue already. `lead`: the keys of the
    /// sub-issues that start below it next, which makes it an orchestrator.
    CreateForIssue {
        workspace: String,
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<Pos>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lead: Vec<String>,
    },
    /// The open sub-issues of an issue: answered with `Response::SubIssues`,
    /// or an error that says why they can't be read. Briefs that it says are
    /// on their way come as `Event::SubBrief`; those of an earlier request
    /// that nobody has begun are dropped.
    ListSubIssues { workspace: String, key: String },
    /// Nobody waits for the briefs of sub-issues any more.
    DropSubBriefs { workspace: String },
    UnlinkIssue { id: String },
    /// Link the issue suggested for session `id`, if it is still open.
    AcceptSuggestion { id: String },
    /// The issue suggested for session `id` isn't what it works on.
    DismissSuggestion { id: String },
    /// Write the brief of session `id` again.
    RefreshBrief { id: String },
    /// Answered with `Response::Briefs`.
    ListBriefs,
    SetBriefWriter { writer: BriefWriter },
    /// Answered with `Response::BriefSettings`.
    GetBriefSettings,
    /// Keeps the key if Linear accepts it; the one before it stays otherwise.
    /// Answered with `Response::Linear`.
    ConnectLinear { key: Secret },
    /// Answered with `Response::Linear`.
    GetLinear,
    /// Forgets the key. Workspaces keep their team.
    DisconnectLinear,
    /// Answered with `Response::LinearTeams`.
    ListLinearTeams,
    /// Another tracker or team: the workspace's sessions lose their issues.
    SetIssueSource { workspace: String, source: IssueSource },
    /// Orchestrator `by` marks the session called `name`, for which it
    /// decides, as done, or not.
    MarkChild { by: String, name: String, done: bool },
    /// Orchestrator `by` ends the session called `name`, for which it
    /// decides. Answered `Ok` once its processes are gone (this takes
    /// seconds).
    CloseChild { by: String, name: String },
    /// Whether the session's prompt holds text that the user hasn't sent:
    /// only the app sees that.
    SetUnsent { id: String, unsent: bool },
    /// Session `by` registers a question to the user. `about`: the name of a
    /// session it leads. `anyway`: also if that one has an open question
    /// itself. Answered with `Response::Asked`.
    AskUser {
        by: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
        /// See `AskedQuestion::steps`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        steps: Vec<String>,
    },
    /// Types into orchestrator `id` which of its sessions would conflict, if
    /// it wasn't told yet, and sends it. The app asks for it, as only the app
    /// knows whether the user is in that terminal. Answered `Ok`, also if
    /// there is nothing to tell any more, or `Response::Blocked`. `unsent`:
    /// as in `StartIssue`.
    SendNotice {
        id: String,
        #[serde(default)]
        unsent: bool,
    },
    /// The user's verdict on the finished work that session `id` registered
    /// as `number`: types `text` into it and sends it. Answered `Ok`, and the
    /// work is closed then, or `Response::Blocked`. `unsent`: as in
    /// `StartIssue`.
    SendVerdict {
        id: String,
        number: u64,
        text: String,
        #[serde(default)]
        unsent: bool,
    },
    /// The user's answer to the questions `numbers` that session `id`
    /// registered, or, without numbers, to its plain-text question, whose text
    /// is `asked`: types `text` into it and sends it. Answered `Ok`, and they
    /// are closed then, or `Response::Blocked`. `unsent`: as in `StartIssue`.
    SendAnswer {
        id: String,
        #[serde(default)]
        numbers: Vec<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked: Option<String>,
        text: String,
        #[serde(default)]
        unsent: bool,
    },
    /// Session `by` closes questions it asked. Ones closed already are fine.
    /// Answered with `Response::Asked`.
    CloseAsked { by: String, numbers: Vec<u64> },
    /// Answered with `Response::Asked`.
    ListAsked { by: String },
    /// The user ticks off question `number` of session `id`, or, without one,
    /// its plain-text question.
    DismissQuestion {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<u64>,
    },
    /// As `Hook`, for a report of a dialog that the app may answer. Answered
    /// with `Response::DialogOutput` once the user has decided, or the dialog
    /// is over; at once if nobody can answer it here. It is over, too, when
    /// this connection ends.
    HoldDialog {
        id: String,
        payload: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<Agent>,
    },
    /// The user's decision on dialog `dialog` of session `id`. Answered `Ok`,
    /// or with an error if it is over.
    AnswerDialog { id: String, dialog: u64, decision: DialogDecision },
    /// Answered with `Response::AllDialogs`.
    ListDialogs,
    /// Exit after answering `Ok` (sessions keep running in their holders).
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Sessions { sessions: Vec<SessionInfo> },
    Created { session: SessionInfo },
    Workspaces { workspaces: Vec<WorkspaceInfo> },
    WorkspaceCreated { workspace: WorkspaceInfo },
    Messages { messages: Vec<MessageInfo> },
    Ok,
    Error { code: ErrorCode, message: String, suggestion: Option<String> },
    /// `version`: the crate version; `build`: a hash of the rlyehd
    /// executable (tells two builds of one version apart); `proto`:
    /// `CONTROL_PROTO_VERSION`; `pid`: the rlyehd process.
    Version { version: String, build: String, proto: u16, pid: u32 },
    /// `warnings`: the whole current list.
    Status { warnings: Vec<String> },
    Issues { list: IssueList },
    SubIssues { list: SubIssueList },
    /// `https://host/owner/repo`. `None`: it has none, or there is no such
    /// session.
    RepoAddress { url: Option<String> },
    Blocked { blocked: Blocked },
    Briefs { briefs: Vec<BriefInfo> },
    BriefSettings { settings: BriefSettings },
    Linear { status: LinearStatus },
    LinearTeams {
        teams: Vec<LinearTeam>,
        #[serde(default)]
        problem: Option<IssueProblem>,
    },
    /// `fixed`: cthux's own part; `prefilled`: the instructions after it,
    /// unless the user edits them.
    OrchestratorText { fixed: String, prefilled: String },
    /// `number`: the new one. `open`: all that the session still has open,
    /// the new one included.
    Asked { number: Option<u64>, open: Vec<AskedQuestion> },
    /// `output`: what the agent's hook is to print. `None`: nothing was
    /// decided here.
    DialogOutput { output: Option<String> },
    /// The sessions with dialogs. Not named like `Event::Dialogs` (see
    /// `Event::BriefSettingsChanged`).
    AllDialogs { sessions: Vec<SessionDialogs> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    SessionAdded { session: SessionInfo },
    SessionRemoved { id: String },
    WorkspaceAdded { workspace: WorkspaceInfo },
    /// A workspace changed (`tidy`, `issues`); upsert by id.
    WorkspaceUpdated { workspace: WorkspaceInfo },
    /// Comes after the `SessionRemoved` of each of its sessions.
    WorkspaceRemoved { id: String },
    SessionUpdated { session: SessionInfo },
    StateChanged { id: String, state: SessionState },
    /// A message seen; upsert by id.
    Message { message: MessageInfo },
    /// The whole current list of warnings (replaces the last one).
    Warnings { warnings: Vec<String> },
    /// A brief changed; upsert by `session`.
    Brief { brief: BriefInfo },
    /// The brief of a sub-issue (see `Request::ListSubIssues`). `about`:
    /// `None` if it can't be written.
    SubBrief { workspace: String, key: String, about: Option<String> },
    /// Not named like `Response::BriefSettings`: event and response types
    /// share a connection and must not collide.
    BriefSettingsChanged { settings: BriefSettings },
    /// The dialogs of a session that wait for the app (replaces the last list).
    Dialogs { session: String, dialogs: Vec<DialogInfo> },
    /// An event type from a newer rlyehd: ignore it.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolderMeta {
    pub id: String,
    pub name: String,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub holder_pid: u32,
    pub child_pid: u32,
    /// RFC3339
    pub created_at: String,
    pub proto: u16,
}
