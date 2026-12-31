//! The app's side of rlyehd's control socket (JSON lines): one connection
//! per request, plus one long-lived subscription that forwards events. If
//! nothing answers on `control_socket()`, rlyehd is started, detached, so
//! quitting the app never takes it down.
//!
//! The first time a client finds an rlyehd running, it asks which build it
//! is. One that is not the build this client would start (an older app's,
//! still running after a reinstall) is stopped and replaced; the sessions
//! keep running in their holders, and the new rlyehd finds them again.

use cthux_proto::{
    file_build_id, Agent, Blocked, BriefInfo, BriefSettings, BriefWriter, DialogDecision, ErrorCode, Event, IssueList, IssueProblem, IssueSource, Layout,
    LinearStatus, LinearTeam, Pos, Request, Response, SessionDialogs, SessionInfo, SubIssueList, WorkspaceInfo,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::Mutex;

/// The teams that the user's Linear key shows, or why there are none.
#[derive(Debug, Serialize)]
pub struct LinearTeams {
    pub teams: Vec<LinearTeam>,
    pub problem: Option<IssueProblem>,
}

/// How long a freshly started rlyehd has to open its socket.
const START_TIMEOUT: Duration = Duration::from_secs(3);
const START_POLL: Duration = Duration::from_millis(25);
/// Wait between subscription reconnects, doubling up to the max.
const RESUBSCRIBE_DELAY: Duration = Duration::from_millis(250);
const RESUBSCRIBE_MAX: Duration = Duration::from_secs(5);
/// How long a replaced rlyehd has to exit, per step (asked, SIGTERM, SIGKILL).
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a running rlyehd has to say which build it is. It answers only
/// after its startup: up to 2 s to ask the holders, then up to 10 s for the
/// sessions it restores, all at once.
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);

/// What to do about the rlyehd answering on the socket, from its answer to
/// `version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The build this client would start: use it.
    Current,
    /// Another build, which knows `shutdown`.
    Other { pid: u32 },
    /// Older than `version` (it answered an error): it knows no `shutdown`.
    Older,
}

pub fn verdict(answer: &Response, ours: &str) -> Verdict {
    match answer {
        Response::Version { build, .. } if build == ours => Verdict::Current,
        Response::Version { pid, .. } => Verdict::Other { pid: *pid },
        _ => Verdict::Older,
    }
}

/// What a failed command rejects with in the page: rlyehd's error, or
/// `spawn_failed` for a failure to reach it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    pub suggestion: Option<String>,
}

impl ApiError {
    fn local(message: String) -> Self {
        ApiError { code: ErrorCode::SpawnFailed, message, suggestion: None }
    }
}

pub struct RlyehClient {
    pub layout: Layout,
    /// The rlyehd to start if none answers; `None`: [`rlyehd_bin`].
    pub rlyehd: Option<PathBuf>,
    /// Extra environment for an rlyehd this client starts.
    pub env: Vec<(String, String)>,
    /// Serializes start attempts, so two commands never start two rlyehds;
    /// holds the pid of the last one started.
    started: Mutex<Option<u32>>,
    /// The running rlyehd is known to be ours (checked, or started by us).
    checked: AtomicBool,
}

impl RlyehClient {
    pub fn new(layout: Layout) -> Self {
        RlyehClient { layout, rlyehd: None, env: vec![], started: Mutex::new(None), checked: AtomicBool::new(false) }
    }

    fn bin(&self) -> Result<PathBuf, String> {
        match &self.rlyehd {
            Some(b) => Ok(b.clone()),
            None => rlyehd_bin(),
        }
    }

    /// The pid of the rlyehd this client started, if it started one.
    pub async fn started_pid(&self) -> Option<u32> {
        *self.started.lock().await
    }

    /// A connection to rlyehd, starting it first if nothing answers (or
    /// replacing it, the first time, if it is another build).
    pub async fn connect(&self) -> Result<UnixStream, String> {
        let sock = self.layout.control_socket();
        if self.checked.load(Ordering::Acquire) {
            if let Ok(s) = UnixStream::connect(&sock).await {
                return Ok(s);
            }
        }
        let mut started = self.started.lock().await;
        // Someone else may have started or checked it while we waited.
        if let Ok(s) = UnixStream::connect(&sock).await {
            if self.checked.load(Ordering::Acquire) || !self.stop_if_stale(s).await {
                self.checked.store(true, Ordering::Release);
                if let Ok(s) = UnixStream::connect(&sock).await {
                    return Ok(s);
                }
            }
        }
        let bin = self.bin()?;
        *started = Some(spawn_rlyehd(&bin, &self.layout, &self.env)?);
        self.checked.store(true, Ordering::Release);
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            match UnixStream::connect(&sock).await {
                Ok(s) => return Ok(s),
                Err(e) if Instant::now() >= deadline => {
                    return Err(format!(
                        "rlyehd did not answer on {} within {}s ({e}); see {}",
                        sock.display(),
                        START_TIMEOUT.as_secs(),
                        log_path(&self.layout).display()
                    ))
                }
                Err(_) => tokio::time::sleep(START_POLL).await,
            }
        }
    }

    /// Asks the rlyehd on `s` for its build. If it isn't the one this
    /// client would start, stops it and returns true. False also when that
    /// can't be told (no build of ours to compare with, no answer).
    async fn stop_if_stale(&self, s: UnixStream) -> bool {
        let Some(ours) = self.bin().ok().and_then(|b| file_build_id(&b).ok()) else {
            return false;
        };
        let peer = s.peer_cred().ok().and_then(|c| c.pid()).and_then(|p| u32::try_from(p).ok());
        let mut conn = Conn::new(s);
        let answer = tokio::time::timeout(VERSION_TIMEOUT, async {
            conn.send(&Request::Version).await?;
            conn.read::<Response>().await
        })
        .await;
        let Ok(Ok(Some(answer))) = answer else { return false };
        let asked = match verdict(&answer, &ours) {
            Verdict::Current => return false,
            Verdict::Other { pid } => {
                eprintln!("cthux: rlyehd (pid {pid}) is another build than {ours}: replacing it");
                // A wedged rlyehd must not hang the app: it gets SIGTERM below.
                let _ = tokio::time::timeout(STOP_TIMEOUT, async {
                    conn.send(&Request::Shutdown).await?;
                    conn.read::<Response>().await
                })
                .await;
                true
            }
            Verdict::Older => {
                eprintln!("cthux: rlyehd (pid {peer:?}) predates `version`: replacing it");
                false
            }
        };
        drop(conn);
        // The socket's peer is the process serving it, whatever it says.
        let pid = peer.or(match answer {
            Response::Version { pid, .. } => Some(pid),
            _ => None,
        });
        match pid.and_then(signal_pid) {
            Some(pid) => stop_process(pid, asked).await,
            None => eprintln!("cthux: can't tell the old rlyehd's pid; starting ours anyway"),
        }
        true
    }

    /// Sends one request and reads its response.
    pub async fn request(&self, req: &Request) -> Result<Response, String> {
        let stream = self.connect().await?;
        let mut conn = Conn::new(stream);
        conn.send(req).await?;
        conn.read::<Response>().await?.ok_or_else(|| "rlyehd closed the connection".to_string())
    }

    pub async fn list(&self) -> Result<Vec<SessionInfo>, String> {
        match self.request(&Request::List).await? {
            Response::Sessions { sessions } => Ok(sessions),
            other => Err(format!("unexpected response to list: {other:?}")),
        }
    }

    /// Sends `req`; rlyehd's error answers and transport failures become `ApiError`s.
    async fn call(&self, req: &Request) -> Result<Response, ApiError> {
        match self.request(req).await.map_err(ApiError::local)? {
            Response::Error { code, message, suggestion } => Err(ApiError { code, message, suggestion }),
            other => Ok(other),
        }
    }

    pub async fn list_workspaces(&self) -> Result<Vec<WorkspaceInfo>, ApiError> {
        match self.call(&Request::ListWorkspaces).await? {
            Response::Workspaces { workspaces } => Ok(workspaces),
            other => Err(ApiError::local(format!("unexpected response to list_workspaces: {other:?}"))),
        }
    }

    pub async fn create_workspace(&self, name: &str, folder: &Path) -> Result<WorkspaceInfo, ApiError> {
        match self.call(&Request::CreateWorkspace { name: name.into(), folder: folder.to_path_buf() }).await? {
            Response::WorkspaceCreated { workspace } => Ok(workspace),
            other => Err(ApiError::local(format!("unexpected response to create_workspace: {other:?}"))),
        }
    }

    pub async fn remove_workspace(&self, id: &str) -> Result<(), ApiError> {
        self.ok(&Request::RemoveWorkspace { id: id.into() }).await
    }

    pub async fn create_session(
        &self,
        name: String,
        agent: Agent,
        cwd: PathBuf,
        workspace: Option<String>,
        parent: Option<String>,
        position: Option<Pos>,
        orchestrator: bool,
        answers: bool,
        instructions: Option<String>,
    ) -> Result<SessionInfo, ApiError> {
        match self.call(&Request::Create { name, agent, cwd, workspace, parent, position, orchestrator, answers, instructions }).await? {
            Response::Created { session } => Ok(session),
            other => Err(ApiError::local(format!("unexpected response to create: {other:?}"))),
        }
    }

    pub async fn set_position(&self, id: &str, position: Pos) -> Result<(), ApiError> {
        self.ok(&Request::SetPosition { id: id.into(), position }).await
    }

    pub async fn set_done(&self, id: &str, done: bool) -> Result<(), ApiError> {
        self.ok(&Request::SetDone { id: id.into(), done }).await
    }

    pub async fn set_title(&self, id: &str, title: Option<String>) -> Result<(), ApiError> {
        self.ok(&Request::SetTitle { id: id.into(), title }).await
    }

    /// `number: None`: the plain-text question.
    pub async fn dismiss_question(&self, id: &str, number: Option<u64>) -> Result<(), ApiError> {
        self.ok(&Request::DismissQuestion { id: id.into(), number }).await
    }

    pub async fn answer_dialog(&self, id: &str, dialog: u64, decision: DialogDecision) -> Result<(), ApiError> {
        self.ok(&Request::AnswerDialog { id: id.into(), dialog, decision }).await
    }

    /// `None`: typed and sent.
    pub async fn send_answer(&self, id: &str, numbers: &[u64], asked: Option<&str>, text: &str, unsent: bool) -> Result<Option<Blocked>, ApiError> {
        let req = Request::SendAnswer { id: id.into(), numbers: numbers.to_vec(), asked: asked.map(Into::into), text: text.into(), unsent };
        self.unless_blocked(&req).await
    }

    /// `None`: typed and sent.
    pub async fn send_verdict(&self, id: &str, number: u64, text: &str, unsent: bool) -> Result<Option<Blocked>, ApiError> {
        self.unless_blocked(&Request::SendVerdict { id: id.into(), number, text: text.into(), unsent }).await
    }

    /// `None`: typed and sent, or there was nothing to tell any more.
    pub async fn send_notice(&self, id: &str, unsent: bool) -> Result<Option<Blocked>, ApiError> {
        self.unless_blocked(&Request::SendNotice { id: id.into(), unsent }).await
    }

    pub async fn set_unsent(&self, id: &str, unsent: bool) -> Result<(), ApiError> {
        self.ok(&Request::SetUnsent { id: id.into(), unsent }).await
    }

    /// `None`: below nobody.
    pub async fn set_parent(&self, id: &str, parent: Option<String>) -> Result<(), ApiError> {
        self.ok(&Request::SetParent { id: id.into(), parent }).await
    }

    pub async fn set_orchestrator(&self, id: &str, on: bool, answers: bool, instructions: Option<String>) -> Result<(), ApiError> {
        self.ok(&Request::SetOrchestrator { id: id.into(), on, answers, instructions }).await
    }

    /// What an orchestrator is told: a new one below `parent`, or session `id`.
    pub async fn orchestrator_text(&self, parent: Option<String>, id: Option<String>, answers: bool) -> Result<OrchestratorText, ApiError> {
        match self.call(&Request::OrchestratorText { parent, id, answers }).await? {
            Response::OrchestratorText { fixed, prefilled } => Ok(OrchestratorText { fixed, prefilled }),
            other => Err(ApiError::local(format!("unexpected response to orchestrator_text: {other:?}"))),
        }
    }

    pub async fn set_tidy(&self, workspace: &str, tidy: bool) -> Result<(), ApiError> {
        self.ok(&Request::SetTidy { workspace: workspace.into(), tidy }).await
    }

    pub async fn repo_address(&self, id: &str) -> Result<Option<String>, ApiError> {
        match self.call(&Request::RepoAddress { id: id.into() }).await? {
            Response::RepoAddress { url } => Ok(url),
            other => Err(ApiError::local(format!("unexpected response to repo_address: {other:?}"))),
        }
    }

    /// The open issues of a workspace. Takes as long as `gh` does.
    pub async fn list_issues(&self, workspace: &str, asked: bool) -> Result<IssueList, ApiError> {
        match self.call(&Request::ListIssues { workspace: workspace.into(), asked }).await? {
            Response::Issues { list } => Ok(list),
            other => Err(ApiError::local(format!("unexpected response to list_issues: {other:?}"))),
        }
    }

    /// `None`: started. No time limit: rlyehd reads the issue through `gh`
    /// (twice at worst) before it answers.
    pub async fn start_issue(&self, id: &str, key: &str, unsent: bool, replace: Option<&str>) -> Result<Option<Blocked>, ApiError> {
        let replace = replace.map(Into::into);
        self.unless_blocked(&Request::StartIssue { id: id.into(), key: key.into(), unsent, replace }).await
    }

    /// `None`: it runs again. No time limit: its Claude ends first.
    pub async fn restart_session(&self, id: &str) -> Result<Option<Blocked>, ApiError> {
        self.unless_blocked(&Request::Restart { id: id.into() }).await
    }

    /// A new session that starts on an issue. No time limit, as for
    /// `start_issue`.
    pub async fn create_for_issue(
        &self,
        workspace: &str,
        key: &str,
        position: Option<Pos>,
        parent: Option<&str>,
        anyway: bool,
        lead: Vec<String>,
    ) -> Result<IssueSession, ApiError> {
        let parent = parent.map(Into::into);
        issue_session(self.call(&Request::CreateForIssue { workspace: workspace.into(), key: key.into(), position, parent, anyway, lead }).await?)
    }

    /// No time limit, as for `start_issue`.
    pub async fn list_sub_issues(&self, workspace: &str, key: &str) -> Result<SubIssueList, ApiError> {
        match self.call(&Request::ListSubIssues { workspace: workspace.into(), key: key.into() }).await? {
            Response::SubIssues { list } => Ok(list),
            other => Err(ApiError::local(format!("unexpected response to list_sub_issues: {other:?}"))),
        }
    }

    pub async fn drop_sub_briefs(&self, workspace: &str) -> Result<(), ApiError> {
        self.ok(&Request::DropSubBriefs { workspace: workspace.into() }).await
    }

    pub async fn unlink_issue(&self, id: &str) -> Result<(), ApiError> {
        self.ok(&Request::UnlinkIssue { id: id.into() }).await
    }

    pub async fn accept_suggestion(&self, id: &str) -> Result<(), ApiError> {
        self.ok(&Request::AcceptSuggestion { id: id.into() }).await
    }

    pub async fn dismiss_suggestion(&self, id: &str) -> Result<(), ApiError> {
        self.ok(&Request::DismissSuggestion { id: id.into() }).await
    }

    pub async fn refresh_brief(&self, id: &str) -> Result<(), ApiError> {
        self.ok(&Request::RefreshBrief { id: id.into() }).await
    }

    pub async fn set_brief_writer(&self, writer: BriefWriter) -> Result<(), ApiError> {
        self.ok(&Request::SetBriefWriter { writer }).await
    }

    pub async fn brief_settings(&self) -> Result<BriefSettings, ApiError> {
        match self.call(&Request::GetBriefSettings).await? {
            Response::BriefSettings { settings } => Ok(settings),
            other => Err(ApiError::local(format!("unexpected response to get_brief_settings: {other:?}"))),
        }
    }

    /// For the requests that are answered with whether Linear can be read.
    pub async fn linear(&self, req: &Request) -> Result<LinearStatus, ApiError> {
        match self.call(req).await? {
            Response::Linear { status } => Ok(status),
            other => Err(ApiError::local(format!("unexpected response to {req:?}: {other:?}"))),
        }
    }

    pub async fn disconnect_linear(&self) -> Result<(), ApiError> {
        self.ok(&Request::DisconnectLinear).await
    }

    pub async fn linear_teams(&self) -> Result<LinearTeams, ApiError> {
        match self.call(&Request::ListLinearTeams).await? {
            Response::LinearTeams { teams, problem } => Ok(LinearTeams { teams, problem }),
            other => Err(ApiError::local(format!("unexpected response to list_linear_teams: {other:?}"))),
        }
    }

    pub async fn set_issue_source(&self, workspace: &str, source: IssueSource) -> Result<(), ApiError> {
        self.ok(&Request::SetIssueSource { workspace: workspace.into(), source }).await
    }

    /// `None`: done; else what is in the way.
    async fn unless_blocked(&self, req: &Request) -> Result<Option<Blocked>, ApiError> {
        match self.call(req).await? {
            Response::Ok => Ok(None),
            Response::Blocked { blocked } => Ok(Some(blocked)),
            other => Err(ApiError::local(format!("unexpected response to {req:?}: {other:?}"))),
        }
    }

    async fn ok(&self, req: &Request) -> Result<(), ApiError> {
        match self.call(req).await? {
            Response::Ok => Ok(()),
            other => Err(ApiError::local(format!("unexpected response to {req:?}: {other:?}"))),
        }
    }

    /// Forwards rlyehd's events to `emit` until `emit` returns false.
    ///
    /// After every (re)connect it lists the sessions and reports the
    /// difference to what it reported before (`SessionAdded` for every live
    /// session, `SessionRemoved` for vanished ones), so a receiver that
    /// applies events in order always ends up with rlyehd's list, even across
    /// an rlyehd restart or a lagged subscription.
    pub async fn subscribe(&self, mut emit: impl FnMut(Event) -> bool) {
        let mut known = Known::default();
        let mut delay = RESUBSCRIBE_DELAY;
        loop {
            let began = Instant::now();
            if let Err(e) = self.subscribe_once(&mut known, &mut emit).await {
                if e == STOPPED {
                    return;
                }
                eprintln!("cthux: subscription: {e}");
            }
            // Back off while rlyehd keeps failing; a long-lived subscription
            // that ends reconnects quickly.
            delay = if began.elapsed() > RESUBSCRIBE_MAX { RESUBSCRIBE_DELAY } else { (delay * 2).min(RESUBSCRIBE_MAX) };
            tokio::time::sleep(delay).await;
        }
    }

    async fn subscribe_once(
        &self,
        known: &mut Known,
        emit: &mut impl FnMut(Event) -> bool,
    ) -> Result<(), String> {
        let mut conn = Conn::new(self.connect().await?);
        conn.send(&Request::Subscribe).await?;
        match conn.read::<Response>().await? {
            Some(Response::Ok) => {}
            other => return Err(format!("unexpected response to subscribe: {other:?}")),
        }
        // Subscribed first, listed second: nothing that happens in between
        // is lost, and anything seen twice is applied twice harmlessly.
        let live = self.list().await?;
        let live_ids: Vec<String> = live.iter().map(|s| s.id.clone()).collect();
        let mut sync: Vec<Event> = known
            .sessions
            .keys()
            .filter(|id| !live.iter().any(|s| &s.id == *id))
            .map(|id| Event::SessionRemoved { id: id.clone() })
            .collect();
        sync.extend(live.into_iter().map(|session| Event::SessionAdded { session }));
        for ev in sync {
            track(known, &ev);
            if !emit(ev) {
                return Err(STOPPED.into());
            }
        }
        // Workspaces made or removed while disconnected are never announced again.
        // (An rlyehd without workspaces answers an error: nothing to add.)
        if let Ok(workspaces) = self.list_workspaces().await {
            let gone: Vec<String> = known.workspaces.iter().filter(|id| !workspaces.iter().any(|w| &w.id == *id)).cloned().collect();
            let gone = gone.into_iter().map(|id| Event::WorkspaceRemoved { id });
            for ev in gone.chain(workspaces.into_iter().map(|workspace| Event::WorkspaceAdded { workspace })) {
                track(known, &ev);
                if !emit(ev) {
                    return Err(STOPPED.into());
                }
            }
        }
        // The message log, replayed the same way. (An older rlyehd answers
        // an error: no messages.)
        if let Ok(Response::Messages { messages }) = self.request(&Request::ListMessages).await {
            for message in messages {
                if !emit(Event::Message { message }) {
                    return Err(STOPPED.into());
                }
            }
        }
        // The warnings, the same way. (An older rlyehd answers an error.)
        if let Ok(Response::Status { warnings }) = self.request(&Request::Status).await {
            if !emit(Event::Warnings { warnings }) {
                return Err(STOPPED.into());
            }
        }
        // The briefs and the writer's settings, the same way. A failure of
        // one is logged: the sessions must arrive anyway.
        match self.request(&Request::ListBriefs).await {
            Ok(Response::Briefs { briefs }) => {
                // A brief that went away while the app was away: an empty one
                // (only its session) for every live session that has none.
                let gone = live_ids.iter().filter(|id| !briefs.iter().any(|b| &b.session == *id));
                let gone: Vec<BriefInfo> = gone.map(|id| BriefInfo { session: id.clone(), ..Default::default() }).collect();
                for brief in gone.into_iter().chain(briefs) {
                    if !emit(Event::Brief { brief }) {
                        return Err(STOPPED.into());
                    }
                }
            }
            other => eprintln!("cthux: briefs not replayed: {other:?}"),
        }
        // The dialogs, the same way. (An older rlyehd answers an error.)
        if let Ok(Response::AllDialogs { sessions }) = self.request(&Request::ListDialogs).await {
            for SessionDialogs { session, dialogs } in sessions {
                if !emit(Event::Dialogs { session, dialogs }) {
                    return Err(STOPPED.into());
                }
            }
        }
        match self.request(&Request::GetBriefSettings).await {
            Ok(Response::BriefSettings { settings }) => {
                if !emit(Event::BriefSettingsChanged { settings }) {
                    return Err(STOPPED.into());
                }
            }
            other => eprintln!("cthux: brief settings not replayed: {other:?}"),
        }
        loop {
            match conn.read::<Event>().await? {
                // From a newer rlyehd: nothing the page could use.
                Some(Event::Unknown) => {}
                Some(ev) => {
                    track(known, &ev);
                    if !emit(ev) {
                        return Err(STOPPED.into());
                    }
                }
                None => return Err("rlyehd closed the subscription".into()),
            }
        }
    }
}

const STOPPED: &str = "stopped";

/// `pid` as a target for `kill`: never 0, 1 or negative.
fn signal_pid(pid: u32) -> Option<i32> {
    i32::try_from(pid).ok().filter(|&p| p > 1)
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

async fn wait_gone(pid: i32, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(START_POLL).await;
    }
    true
}

/// Waits for `pid` to exit (if it was `asked` to), then SIGTERMs it, then
/// SIGKILLs it, each with `STOP_TIMEOUT` to go. Its lock on the state
/// folder goes with it, so a new rlyehd can start.
async fn stop_process(pid: i32, asked: bool) {
    if asked && wait_gone(pid, STOP_TIMEOUT).await {
        return;
    }
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        unsafe { libc::kill(pid, sig) };
        if wait_gone(pid, STOP_TIMEOUT).await {
            return;
        }
    }
    eprintln!("cthux: rlyehd (pid {pid}) did not exit");
}

/// What a subscription has reported so far.
#[derive(Default)]
struct Known {
    sessions: HashMap<String, SessionInfo>,
    /// Ids.
    workspaces: HashSet<String>,
}

fn track(known: &mut Known, ev: &Event) {
    match ev {
        Event::SessionAdded { session } | Event::SessionUpdated { session } => {
            known.sessions.insert(session.id.clone(), session.clone());
        }
        Event::SessionRemoved { id } => {
            known.sessions.remove(id);
        }
        Event::StateChanged { id, state } => {
            if let Some(s) = known.sessions.get_mut(id) {
                s.state = *state;
            }
        }
        Event::WorkspaceAdded { workspace } | Event::WorkspaceUpdated { workspace } => {
            known.workspaces.insert(workspace.id.clone());
        }
        Event::WorkspaceRemoved { id } => {
            known.workspaces.remove(id);
        }
        Event::Message { .. }
        | Event::Warnings { .. }
        | Event::Brief { .. }
        | Event::SubBrief { .. }
        | Event::BriefSettingsChanged { .. }
        | Event::Dialogs { .. }
        | Event::Unknown => {}
    }
}

struct Conn {
    rd: BufReader<tokio::net::unix::OwnedReadHalf>,
    wr: tokio::net::unix::OwnedWriteHalf,
    line: String,
}

impl Conn {
    fn new(s: UnixStream) -> Self {
        let (rd, wr) = s.into_split();
        Conn { rd: BufReader::new(rd), wr, line: String::new() }
    }

    async fn send(&mut self, req: &Request) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(req).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        self.wr.write_all(&bytes).await.map_err(|e| format!("write to rlyehd: {e}"))
    }

    /// The next line as `T`; `None` on EOF.
    async fn read<T: serde::de::DeserializeOwned>(&mut self) -> Result<Option<T>, String> {
        loop {
            self.line.clear();
            let n = self.rd.read_line(&mut self.line).await.map_err(|e| format!("read from rlyehd: {e}"))?;
            if n == 0 {
                return Ok(None);
            }
            if self.line.trim().is_empty() {
                continue;
            }
            return serde_json::from_str(&self.line)
                .map(Some)
                .map_err(|e| format!("bad line from rlyehd: {e}: {}", self.line.trim_end()));
        }
    }
}

pub fn log_path(layout: &Layout) -> PathBuf {
    layout.home.join("rlyehd.log")
}

/// `$CTHUX_RLYEHD_BIN`, else `rlyehd` next to the app executable (the bundled
/// sidecar; in dev that is the workspace's `target/debug/rlyehd`).
pub fn rlyehd_bin() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("CTHUX_RLYEHD_BIN").filter(|p| !p.is_empty()) {
        return Ok(p.into());
    }
    std::env::current_exe().map(|exe| exe.with_file_name("rlyehd")).map_err(|e| format!("current_exe: {e}"))
}

/// What the dev tooling (npm, cargo, the Tauri CLI) adds to the app's
/// environment, so it never reaches rlyehd and its sessions: the variables
/// to remove, and PATH without `node_modules` entries (if it had any).
pub fn scrub_env(vars: impl IntoIterator<Item = (OsString, OsString)>) -> (Vec<OsString>, Option<OsString>) {
    let mut remove = vec![];
    let mut path = None;
    for (k, v) in vars {
        let name = k.to_string_lossy();
        let tooling = name.starts_with("npm_")
            || name.starts_with("TAURI_")
            || name.starts_with("CARGO_PKG_")
            || name.starts_with("CARGO_MANIFEST_")
            || name == "CARGO"
            || name == "INIT_CWD";
        if tooling {
            remove.push(k);
        } else if name == "PATH" {
            let kept: Vec<PathBuf> =
                std::env::split_paths(&v).filter(|p| !p.to_string_lossy().contains("/node_modules/")).collect();
            if kept.len() != std::env::split_paths(&v).count() {
                path = std::env::join_paths(kept).ok();
            }
        }
    }
    (remove, path)
}

/// Starts rlyehd in its own session (`setsid`) on `layout.home`, stdin from
/// /dev/null and stdout/stderr appended to `home/rlyehd.log`. A thread reaps
/// it, so it never lingers as a zombie while the app runs. Returns its pid.
fn spawn_rlyehd(bin: &Path, layout: &Layout, env: &[(String, String)]) -> Result<u32, String> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&layout.home)
        .map_err(|e| format!("create {}: {e}", layout.home.display()))?;
    let log_file = log_path(layout);
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .map_err(|e| format!("open {}: {e}", log_file.display()))?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(bin);
    let (remove, path) = scrub_env(std::env::vars_os());
    for k in remove {
        cmd.env_remove(k);
    }
    if let Some(p) = path {
        cmd.env("PATH", p);
    }
    cmd.env("CTHUX_HOME", &layout.home).envs(env.iter().cloned()).stdin(Stdio::null()).stdout(log).stderr(log2);
    // SAFETY: only async-signal-safe calls (setsid, getdtablesize, fcntl)
    // run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            // Descriptors the app's frameworks opened without CLOEXEC must
            // not live on in rlyehd and every session it starts.
            for fd in 3..libc::getdtablesize().min(65536) {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                    libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                }
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("start {}: {e}", bin.display()))?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// cthux's part of what an orchestrator is told, and the instructions the
/// user can edit.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct OrchestratorText {
    pub fixed: String,
    pub prefilled: String,
}

/// What became of an issue dropped on the empty canvas.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSession {
    Session(SessionInfo),
    /// There is no new session.
    Blocked(Blocked),
}

fn issue_session(r: Response) -> Result<IssueSession, ApiError> {
    match r {
        Response::Created { session } => Ok(IssueSession::Session(session)),
        Response::Blocked { blocked } => Ok(IssueSession::Blocked(blocked)),
        other => Err(ApiError::local(format!("unexpected response to create_for_issue: {other:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    #[test]
    fn scrub_env_drops_dev_tooling_only() {
        let (remove, path) = scrub_env(os(&[
            ("npm_config_prefix", "/x/app"),
            ("npm_lifecycle_event", "tauri"),
            ("INIT_CWD", "/x"),
            ("TAURI_ENV_DEBUG", "true"),
            ("CARGO", "/c/cargo"),
            ("CARGO_PKG_NAME", "cthux-app"),
            ("CARGO_HOME", "/h/.cargo"),
            ("HOME", "/h"),
            ("PATH", "/x/app/node_modules/.bin:/x/node_modules/.bin:/usr/bin:/bin"),
        ]));
        let remove: Vec<String> = remove.iter().map(|k| k.to_string_lossy().into_owned()).collect();
        assert_eq!(
            remove,
            ["npm_config_prefix", "npm_lifecycle_event", "INIT_CWD", "TAURI_ENV_DEBUG", "CARGO", "CARGO_PKG_NAME"]
        );
        assert_eq!(path, Some(OsString::from("/usr/bin:/bin")));
    }

    #[test]
    fn answers_to_create_for_issue() {
        let json = r#"{"id":"ab12cd34","name":"web-858","agent":"claude","cwd":"/w","state":"unknown","socket":"/s","agent_session_id":null}"#;
        let session: SessionInfo = serde_json::from_str(json).unwrap();
        let sent = |r: Response| serde_json::to_value(issue_session(r).unwrap()).unwrap();
        let v = sent(Response::Created { session: session.clone() });
        assert_eq!(v, serde_json::json!({ "session": session }));
        let v = sent(Response::Blocked { blocked: Blocked::NotOpen });
        assert_eq!(v, serde_json::json!({ "blocked": { "reason": "not_open" } }));
        assert!(issue_session(Response::Ok).is_err());
    }

    #[test]
    fn verdict_on_the_running_rlyehd() {
        let v = |build: &str| Response::Version { version: "0.1.0".into(), build: build.into(), proto: 1, pid: 7 };
        assert_eq!(verdict(&v("aa"), "aa"), Verdict::Current);
        assert_eq!(verdict(&v("bb"), "aa"), Verdict::Other { pid: 7 });
        let bad = Response::Error {
            code: cthux_proto::ErrorCode::BadRequest,
            message: "bad request: unknown variant `version`".into(),
            suggestion: None,
        };
        assert_eq!(verdict(&bad, "aa"), Verdict::Older);
    }

    #[test]
    fn scrub_env_leaves_a_clean_path_alone() {
        let (remove, path) = scrub_env(os(&[("PATH", "/usr/bin:/bin"), ("SHELL", "/bin/zsh")]));
        assert!(remove.is_empty());
        assert_eq!(path, None);
    }
}
