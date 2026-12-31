//! The control API: JSON lines on `control_socket()`. Each request line gets
//! one response line, in order. After `Subscribe`, `Event` lines are
//! interleaved too (their `type` values never collide with responses').

use crate::agent::{adapter_for, initial_state, LaunchCtx};
use crate::authority::{self, Node};
use crate::registry::{now_ms, Dropped, Reservation, Service, NOT_CLAUDE};
use crate::{shell_integration, spawn};
use cthux_proto::*;
use serde::Serialize;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast::{self, error::RecvError};

/// Longest request line (`cthux-hook` cuts strings to 16 KiB and nulls fields over 256 KiB).
const MAX_LINE: usize = 4 * 1024 * 1024;

pub async fn serve(listener: UnixListener, svc: Arc<Service>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(connection(stream, svc.clone()));
            }
            // E.g. out of fds: back off instead of spinning.
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn connection(stream: UnixStream, svc: Arc<Service>) {
    let mut events = None;
    converse(stream, &svc, &mut events).await;
    if events.take().is_some() {
        svc.app_left();
    }
}

async fn converse(stream: UnixStream, svc: &Arc<Service>, events: &mut Option<broadcast::Receiver<Event>>) {
    let (rd, mut wr) = stream.into_split();
    let mut lines = LineReader { rd, buf: vec![], scanned: 0 };
    loop {
        tokio::select! {
            line = lines.next() => {
                let line = match line {
                    Ok(Some(l)) => l,
                    Ok(None) => return,
                    Err(e) => {
                        let _ = write_line(&mut wr, &bad_request(e.to_string())).await;
                        return;
                    }
                };
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                let (resp, shutdown) = match serde_json::from_slice::<Request>(&line) {
                    Ok(Request::Shutdown) => (Response::Ok, true),
                    Ok(Request::HoldDialog { id, payload, agent }) => match svc.hold_dialog(&id, agent, payload) {
                        Ok(Some((number, output))) => tokio::select! {
                            output = output => (Response::DialogOutput { output: output.ok().flatten() }, false),
                            // The hook says nothing more: it is gone.
                            _ = lines.next() => return svc.drop_dialog(&id, number),
                        },
                        Ok(None) => (Response::DialogOutput { output: None }, false),
                        Err(e) => (bad_request(e), false),
                    },
                    Ok(req) => (handle(svc, req, events).await, false),
                    Err(e) => (bad_request(format!("bad request: {e}")), false),
                };
                let written = write_line(&mut wr, &resp).await;
                if shutdown {
                    // Holders run in their own sessions: they keep running.
                    eprintln!("rlyehd: shutting down on request");
                    std::process::exit(0);
                }
                if written.is_err() {
                    return;
                }
            }
            ev = next_event(events) => match ev {
                Ok(ev) => {
                    if write_line(&mut wr, &ev).await.is_err() {
                        return;
                    }
                }
                // A subscriber that fell behind has missed events: closing
                // tells it to reconnect and List again.
                Err(RecvError::Lagged(_) | RecvError::Closed) => return,
            },
        }
    }
}

async fn handle(svc: &Arc<Service>, req: Request, events: &mut Option<broadcast::Receiver<Event>>) -> Response {
    match req {
        Request::List => Response::Sessions { sessions: svc.list() },
        Request::Create { name, agent, cwd, workspace, parent, position, orchestrator, answers, instructions } => {
            create(svc, name, agent, cwd, workspace, parent, position, orchestrator, answers, instructions).await
        }
        Request::ListWorkspaces => Response::Workspaces { workspaces: svc.workspaces() },
        Request::CreateWorkspace { name, folder } => match svc.create_workspace(&name, folder) {
            Ok(workspace) => Response::WorkspaceCreated { workspace },
            Err((code, message)) => error(code, message, None),
        },
        Request::RemoveWorkspace { id } => match svc.remove_workspace(&id) {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::SetPosition { id, position } => found(svc.set_position(&id, position), &id),
        Request::SetDone { id, done } => found(svc.set_done(&id, done), &id),
        Request::SetTitle { id, title } => found(svc.set_title(&id, title.as_deref()), &id),
        Request::SetParent { id, parent } => match svc.set_parent(&id, parent.as_deref()) {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::SetOrchestrator { id, on, answers, instructions } => match svc.set_orchestrator(&id, on, answers, instructions.as_deref()).await {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::Restart { id } => svc.restart(&id).await,
        Request::OrchestratorText { parent, id, answers } => {
            match svc.with(|reg| reg.orchestrator_text(parent.as_deref(), id.as_deref(), answers)) {
                Ok((fixed, prefilled)) => Response::OrchestratorText { fixed, prefilled },
                Err(e) => bad_request(e),
            }
        }
        Request::SetTidy { workspace, tidy } => found(svc.set_tidy(&workspace, tidy), &workspace),
        Request::Subscribe => {
            *events = Some(svc.subscribe());
            Response::Ok
        }
        Request::Hook { id, payload, agent } => found(svc.apply_hook(&id, agent, &payload), &id),
        Request::AgentStarted { id, agent } => found(svc.agent_started(&id, agent), &id),
        Request::ListMessages => Response::Messages { messages: svc.messages() },
        // The user typed into a session: whatever it was waiting for is handled.
        Request::InputSeen { id } => found(svc.input_seen(&id), &id),
        Request::Version => Response::Version {
            version: env!("CARGO_PKG_VERSION").into(),
            build: svc.build.clone(),
            proto: CONTROL_PROTO_VERSION,
            pid: std::process::id(),
        },
        Request::Status => Response::Status { warnings: svc.warnings() },
        Request::RepoAddress { id } => Response::RepoAddress { url: svc.repo_address(&id).await },
        Request::ListIssues { workspace, asked } => {
            if asked {
                svc.work.access.keys.ask_again();
            }
            Response::Issues { list: svc.list_issues(&workspace).await }
        }
        Request::StartIssue { id, key, unsent, replace } => svc.start_issue(&id, &key, unsent, replace.as_deref()).await,
        Request::CreateForIssue { workspace, key, position, parent, anyway, lead } => {
            svc.create_for_issue(&workspace, &key, position, parent.as_deref(), anyway, &lead).await
        }
        Request::ListSubIssues { workspace, key } => svc.list_sub_issues(&workspace, &key).await,
        Request::DropSubBriefs { workspace } => {
            svc.drop_sub_briefs(&workspace);
            Response::Ok
        }
        Request::UnlinkIssue { id } => found(svc.unlink_issue(&id), &id),
        Request::AcceptSuggestion { id } => found(svc.accept_suggestion(&id).await, &id),
        Request::DismissSuggestion { id } => found(svc.dismiss_suggestion(&id), &id),
        Request::RefreshBrief { id } => found(svc.refresh_brief(&id), &id),
        Request::ListBriefs => Response::Briefs { briefs: svc.briefs() },
        Request::SetBriefWriter { writer } => {
            svc.set_brief_writer(writer);
            Response::Ok
        }
        Request::ConnectLinear { key } => match svc.connect_linear(&key).await {
            Ok(status) => Response::Linear { status },
            Err(e) => bad_request(format!("The key can't be kept: {e}.")),
        },
        Request::GetLinear => Response::Linear { status: svc.linear_status().await },
        Request::DisconnectLinear => match svc.disconnect_linear().await {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(format!("The key can't be removed: {e}.")),
        },
        Request::ListLinearTeams => match svc.linear_teams().await {
            Ok(teams) => Response::LinearTeams { teams, problem: None },
            Err(problem) => Response::LinearTeams { teams: vec![], problem: Some(problem) },
        },
        Request::SetIssueSource { workspace, source } => found(svc.set_issue_source(&workspace, source), &workspace),
        Request::GetBriefSettings => Response::BriefSettings { settings: svc.brief_settings() },
        Request::MarkChild { by, name, done } => match svc.mark_child(&by, &name, done) {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::CloseChild { by, name } => match svc.close_child(&by, &name).await {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::SetUnsent { id, unsent } => found(svc.set_unsent(&id, unsent), &id),
        Request::AskUser { by, text, about, anyway, steps } => {
            asked(svc.ask_user(&by, &text, about.as_deref(), anyway, &steps).map(|(number, open)| (Some(number), open)))
        }
        Request::SendAnswer { id, numbers, asked, text, unsent } => svc.send_answer(&id, &numbers, asked.as_deref(), &text, unsent).await,
        Request::SendVerdict { id, number, text, unsent } => svc.send_verdict(&id, number, &text, unsent).await,
        Request::SendNotice { id, unsent } => svc.send_notice(&id, unsent).await,
        Request::CloseAsked { by, numbers } => asked(svc.close_asked(&by, &numbers).map(|open| (None, open))),
        Request::ListAsked { by } => asked(svc.list_asked(&by).map(|open| (None, open))),
        Request::DismissQuestion { id, number } => found(svc.dismiss_question(&id, number), &id),
        // Answered by `connection`, which waits.
        Request::HoldDialog { .. } => Response::DialogOutput { output: None },
        Request::AnswerDialog { id, dialog, decision } => match svc.answer_dialog(&id, dialog, &decision) {
            Ok(()) => Response::Ok,
            Err(e) => bad_request(e),
        },
        Request::ListDialogs => Response::AllDialogs { sessions: svc.dialogs() },
        // Answered by `connection`, which then exits.
        Request::Shutdown => Response::Ok,
    }
}

fn asked(result: Result<(Option<u64>, Vec<AskedQuestion>), String>) -> Response {
    match result {
        Ok((number, open)) => Response::Asked { number, open },
        Err(e) => bad_request(e),
    }
}

/// `Ok` for a request about a live session; `bad_request` if there is none.
fn found(live: bool, id: &str) -> Response {
    match live {
        true => Response::Ok,
        false => bad_request(format!("no session {id:?}")),
    }
}

async fn create(
    svc: &Arc<Service>,
    name: String,
    agent: Agent,
    cwd: PathBuf,
    workspace: Option<String>,
    parent: Option<String>,
    position: Option<Pos>,
    orchestrator: bool,
    answers: bool,
    instructions: Option<String>,
) -> Response {
    if let Err(e) = validate_name(&name) {
        return error(ErrorCode::NameInvalid, e.to_string(), None);
    }
    if orchestrator && agent != Agent::Claude {
        return bad_request(NOT_CLAUDE.into());
    }
    // `add` checks the parent again: it may end while this one starts.
    let (workspace, parent) = match svc.placement(workspace.as_deref(), parent.as_deref()) {
        Ok(p) => p,
        Err(e) => return bad_request(e),
    };
    let instructions = match instructions.filter(|_| orchestrator) {
        Some(i) => match svc.with(|reg| reg.instructions(parent.as_deref(), None, answers, Some(&i))) {
            Ok(i) => i,
            Err(e) => return bad_request(e),
        },
        None => None,
    };
    let res = match svc.reserve(&name) {
        Ok(r) => r,
        Err(free) => return error(ErrorCode::NameTaken, format!("name {name:?} is taken"), Some(free)),
    };
    if !cwd.is_absolute() {
        return error(ErrorCode::CwdMissing, format!("cwd {} is not an absolute path", cwd.display()), None);
    }
    if !cwd.is_dir() {
        return error(ErrorCode::CwdMissing, format!("cwd {} is not a directory", cwd.display()), None);
    }
    let new = NewSession { name, agent, cwd, workspace, parent, position, orchestrator, answers: orchestrator && answers, instructions, prompt: None, issue: None };
    start_session(svc, res, new).await
}

/// What a session is created with, checked already.
pub(crate) struct NewSession {
    pub name: String,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub workspace: String,
    pub parent: Option<String>,
    pub position: Option<Pos>,
    pub orchestrator: bool,
    pub answers: bool,
    /// As `Registry::instructions` returns them.
    pub instructions: Option<String>,
    /// What its agent is told first.
    pub prompt: Option<String>,
    /// What it starts on.
    pub issue: Option<Dropped>,
}

/// Starts the reserved session's holder and makes it live: `Created`, or an
/// error, and then nothing is left of it.
pub(crate) async fn start_session(svc: &Arc<Service>, res: Reservation, new: NewSession) -> Response {
    let NewSession { name, agent, cwd, workspace, parent, position, orchestrator, answers, instructions, prompt, issue } = new;
    let instructions_hash = instructions.as_deref().map(authority::hash);
    if let Err(e) = svc.place(&res, &workspace) {
        return bad_request(e);
    }
    let id = res.id.clone();
    let mut ctx = LaunchCtx {
        id: id.clone(),
        name,
        cwd,
        session_dir: svc.layout.session_dir(&id),
        bin_dir: svc.layout.bin_dir(),
        shell: svc.shell.clone(),
        prompt,
    };
    let started = async {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&ctx.session_dir)
            .map_err(|e| format!("create {}: {e}", ctx.session_dir.display()))?;
        // Before the holder starts: its agent reads it at once.
        let me = Node {
            id: &id,
            name: &ctx.name,
            parent: parent.as_deref(),
            orchestrator,
            answers,
            instructions: instructions.as_deref(),
            instructions_hash: instructions_hash.as_deref(),
        };
        let told = svc.with(|reg| reg.told_at_start(agent, me));
        svc.write_authority(&id, &told)?;
        let adapter = adapter_for(agent);
        let connect = told.above.as_ref().and_then(|(_, name)| adapter.connect_text(name));
        if let (Some(prompt), Some(connect)) = (&mut ctx.prompt, connect) {
            *prompt = format!("{}. {connect}", prompt.trim_end_matches('.'));
        }
        let mut spec = adapter.launch(&ctx).map_err(|e| format!("{e:#}"))?;
        // Every zsh session gets the shell integration, whatever runs in it.
        spec.env.extend(shell_integration::session_env(&ctx.shell, std::env::var_os("ZDOTDIR").as_deref(), &ctx.bin_dir));
        spawn::start_holder(&svc.layout, &svc.holder_bin, &svc.holder_env, adapter.kind(), &ctx, &spec).await
    };
    let conn = match started.await {
        Ok(c) => c,
        Err(e) => {
            spawn::remove_files(&svc.layout, &id);
            return error(ErrorCode::SpawnFailed, e, None);
        }
    };
    let session = SessionInfo {
        socket: svc.layout.holder_socket(&id),
        state: initial_state(agent),
        agent_session_id: None,
        id,
        name: ctx.name,
        agent,
        cwd: ctx.cwd,
        workspace: Some(workspace),
        parent,
        position,
        done: false,
        title: None,
        agent_cwd: None,
        activity: None,
        running: Some(agent),
        agent_session_cwd: None,
        created_at: Some(now_ms()),
        question: None,
        orchestrator,
        answers,
        told: None,
        prompted: None,
        run: 0,
        instructions,
        instructions_hash,
        asked: vec![],
        pulls: vec![],
        waiting_since: None,
        dialog: 0,
        clashes: vec![],
        notice: false,
        dialogs: 0,
        dialogs_background: 0,
        dialogs_in_terminal: 0,
    };
    match svc.add(res, session, conn, issue) {
        Ok(session) => Response::Created { session },
        Err(e) => bad_request(e),
    }
}

fn error(code: ErrorCode, message: String, suggestion: Option<String>) -> Response {
    Response::Error { code, message, suggestion }
}

pub(crate) fn bad_request(message: String) -> Response {
    error(ErrorCode::BadRequest, message, None)
}

async fn next_event(rx: &mut Option<broadcast::Receiver<Event>>) -> Result<Event, RecvError> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn write_line(wr: &mut OwnedWriteHalf, v: &impl Serialize) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(v).expect("serializes");
    bytes.push(b'\n');
    wr.write_all(&bytes).await
}

/// Splits a stream into lines of at most `MAX_LINE` bytes. `next` is
/// cancel-safe (its only await is a `read`), so it can sit in `select!`.
struct LineReader<R> {
    rd: R,
    buf: Vec<u8>,
    /// `buf[..scanned]` holds no newline.
    scanned: usize,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    /// The next line without its `\n`; a final unterminated line counts.
    async fn next(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(i) = self.buf[self.scanned..].iter().position(|&b| b == b'\n') {
                let end = self.scanned + i;
                let mut line: Vec<u8> = self.buf.drain(..=end).collect();
                line.pop();
                self.scanned = 0;
                return Ok(Some(line));
            }
            self.scanned = self.buf.len();
            if self.buf.len() > MAX_LINE {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "request line too long"));
            }
            let n = self.rd.read(&mut chunk).await?;
            if n == 0 {
                self.scanned = 0;
                return Ok((!self.buf.is_empty()).then(|| std::mem::take(&mut self.buf)));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_reader_splits_and_keeps_partial_lines() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async {
            let (a, mut b) = tokio::io::duplex(64);
            let mut r = LineReader { rd: a, buf: vec![], scanned: 0 };
            b.write_all(b"one\ntw").await.unwrap();
            assert_eq!(r.next().await.unwrap().as_deref(), Some(&b"one"[..]));
            b.write_all(b"o\nlast").await.unwrap();
            assert_eq!(r.next().await.unwrap().as_deref(), Some(&b"two"[..]));
            drop(b);
            assert_eq!(r.next().await.unwrap().as_deref(), Some(&b"last"[..]));
            assert_eq!(r.next().await.unwrap(), None);
        });
    }
}
