//! The agent-agnostic seam. Everything rlyehd knows about a kind of agent
//! goes through an `AgentAdapter`; nothing else may know about Claude.

pub mod claude;
mod claude_dialog;
pub mod text;
mod shell;

use crate::authority::Authority;
use crate::issues::PullId;
use crate::messages::Seen;
use cthux_proto::{Agent, DialogAsk, DialogDecision, OpenQuestion, Question, SessionState, Told};
use std::path::PathBuf;
use std::time::Duration;

/// What an adapter gets to build a session's command.
#[derive(Debug, Clone)]
pub struct LaunchCtx {
    pub id: String,
    pub name: String,
    pub cwd: PathBuf,
    /// `sessions/<id>`, already created; removed when the session ends.
    pub session_dir: PathBuf,
    pub bin_dir: PathBuf,
    /// `$CTHUX_SHELL`, else `$SHELL`, else `/bin/zsh`.
    pub shell: PathBuf,
    /// What the agent is to start with. Only `launch` uses it: a session that
    /// comes back must not get it again.
    pub prompt: Option<String>,
}

/// The program the holder runs, and env added on top of the service's own
/// (which the holder passes through to the child).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// What a hook report means for the questions the session registered
/// (`SessionInfo::asked`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedChange {
    /// The user sent something.
    Replied,
    /// Another conversation.
    Forgotten,
}

/// What a hook report changes; `None` leaves the value as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookOutcome {
    pub state: Option<SessionState>,
    pub agent_session_id: Option<String>,
    /// The folder the agent session started in (`SessionInfo::agent_session_cwd`).
    pub agent_session_cwd: Option<PathBuf>,
    /// The folder the agent works in now (`SessionInfo::agent_cwd`).
    pub cwd: Option<PathBuf>,
    /// One line on what the agent is doing (`SessionInfo::activity`).
    pub activity: Option<String>,
    /// Set by the registry when a hook comes from another agent than the
    /// one running (`SessionInfo::running`); adapters leave it `None`.
    pub running: Option<Agent>,
    /// Messages this report shows the session sent or received.
    pub messages: Vec<Seen>,
    /// What the user sent; `None` for messages from sessions and the agent's
    /// own notices.
    pub prompt: Option<String>,
    /// The full text at the end of a turn.
    pub report: Option<String>,
    /// `Some` when this report puts the session into "needs you" with
    /// something to ask; `None` otherwise.
    pub questions: Option<Vec<Question>>,
    /// `Some(Some(…))`: the turn ended with a question in its text.
    /// `Some(None)`: the one asked before is dealt with. `None`: it stays.
    pub question: Option<Option<OpenQuestion>>,
    pub asked: Option<AskedChange>,
    /// `Some(true)`: a dialog opened in which the user has to choose.
    /// `Some(false)`: none can be open now. `None`: this report doesn't tell,
    /// and one may still be open whatever `state` says.
    pub asking: Option<bool>,
    /// It has just created this pull request.
    pub pull: Option<PullId>,
    /// The report of an agent's start. It has read its file, and the one
    /// before it is over.
    pub begins: bool,
    /// What the agent was started with (`SessionInfo::told`); `Some(None)`:
    /// nothing. Any report may say so, as the one of the start can be lost.
    pub told: Option<Option<Told>>,
    /// Whether its agent session has a conversation to resume
    /// (`SessionInfo::prompted`).
    pub prompted: Option<bool>,
    /// The agent session of a report that shows it was prompted: the one to
    /// resume, also when the report of its start was lost.
    pub conversation: Option<String>,
    /// A warning to show, by key, or with `None` to clear
    /// (`Service::set_warning`).
    pub warning: Option<(&'static str, Option<&'static str>)>,
    /// Of a start: why this agent couldn't be told who decides, if so, for a
    /// warning about its session (`Service::warn_untold`).
    pub untold: Option<Option<&'static str>>,
}

/// A dialog that may be answered from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    pub ask: DialogAsk,
    /// `ask` isn't all of it.
    pub cut: bool,
    pub call: Call,
}

/// What a dialog is about: tells it from others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// The background agent it is from; `None`: the main one.
    pub agent: Option<String>,
    pub tool: String,
    /// Tells inputs of one tool apart.
    pub input: Option<String>,
}

/// Which dialogs a report says are over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ends {
    /// The one about this: its tool ran.
    One(Call),
    /// Those of the main agent.
    Main,
    /// All: no agent works any more.
    All,
}

/// A command that answers one request: the material goes to stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneShot {
    pub program: String,
    pub args: Vec<String>,
}

pub trait AgentAdapter: Send + Sync {
    fn kind(&self) -> Agent;
    fn launch(&self, ctx: &LaunchCtx) -> anyhow::Result<LaunchSpec>;
    /// How notes name it: "Claude", "shell".
    fn label(&self) -> &'static str;
    /// A restored session created as this agent. `resume`: its agent session
    /// to continue (None: start afresh). Default: `launch`.
    fn relaunch(&self, ctx: &LaunchCtx, _resume: Option<&str>) -> anyhow::Result<LaunchSpec> {
        self.launch(ctx)
    }
    /// A command line that continues agent session `id` when typed in a shell
    /// session. Default None.
    fn resume_command(&self, _id: &str) -> Option<String> {
        None
    }
    /// A new session's state before its agent reports anything.
    fn initial_state(&self) -> SessionState {
        SessionState::Idle
    }
    fn on_hook(&self, current: SessionState, payload: &serde_json::Value) -> HookOutcome;
    /// What the dialog is about that this report opens, wherever it can be
    /// answered. Default None.
    fn opens_dialog(&self, _payload: &serde_json::Value) -> Option<Call> {
        None
    }
    /// The dialog this report opens, if it may be answered from here. Default None.
    fn dialog(&self, _payload: &serde_json::Value) -> Option<Dialog> {
        None
    }
    /// What the hook that reported `dialog` with `payload` prints for
    /// `decision`; `None`: nothing. Err: why that is no answer to it.
    fn dialog_output(&self, _payload: &serde_json::Value, _dialog: &Dialog, _decision: &DialogDecision) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn ends_dialog(&self, _payload: &serde_json::Value) -> Option<Ends> {
        None
    }
    /// What the agent wrote before the dialog, if it can be read by now.
    /// Reads files.
    fn said_before(&self, _payload: &serde_json::Value) -> Option<String> {
        None
    }
    /// `Some((after, state))`: a new session still `Unknown` `after` its
    /// start (its agent never reported) goes to `state`.
    fn startup_deadline(&self) -> Option<(Duration, SessionState)> {
        None
    }
    /// Whether text typed into it starts work (default false).
    fn takes_prompts(&self) -> bool {
        false
    }
    /// A command that answers one request with no tools and no saved
    /// session (default None).
    fn one_shot(&self, _instructions: &str, _schema: &serde_json::Value) -> Option<OneShot> {
        None
    }
    /// The answer in its output (default None).
    fn read_one_shot(&self, _stdout: &[u8]) -> Option<serde_json::Value> {
        None
    }
    /// What an orchestrator is told: cthux's part, and the instructions after
    /// it unless the user edited them. Default None: it can't be one.
    fn orchestrator_text(&self, _a: &Authority) -> Option<(String, String)> {
        None
    }
    /// What a session is told about who decides; `None` (the default) when
    /// that is only the user.
    fn authority_text(&self, _a: &Authority) -> Option<String> {
        None
    }
    /// What a session started for an issue is told in its first prompt, to
    /// connect it with the orchestrator of that name. Default None.
    fn connect_text(&self, _orchestrator: &str) -> Option<String> {
        None
    }
    /// `(command, script)`: commands this agent wraps in every zsh session,
    /// installed as `bin/shim/<command>` (see `shell_integration`).
    fn shims(&self) -> Vec<(&'static str, &'static str)> {
        vec![]
    }
}

pub fn adapter_for(agent: Agent) -> &'static dyn AgentAdapter {
    match agent {
        Agent::Shell => &shell::ShellAdapter,
        Agent::Claude => &claude::ClaudeAdapter,
    }
}

/// The user typed into a session: `NeedsYou` becomes `Working`.
pub fn input_seen_outcome(current: SessionState) -> HookOutcome {
    HookOutcome { state: (current == SessionState::NeedsYou).then_some(SessionState::Working), ..HookOutcome::default() }
}

/// A new session's state before its agent reports anything.
pub fn initial_state(agent: Agent) -> SessionState {
    adapter_for(agent).initial_state()
}

/// Installs what sessions and generated files point at into `bin_dir`:
/// the Claude adapter's files, the zsh integration with every adapter's
/// shims, and the restore script. One failing does not stop the others;
/// the first error is returned.
pub fn install_support_files(bin_dir: &std::path::Path) -> anyhow::Result<()> {
    let claude = claude::install(bin_dir);
    let shims: Vec<_> = [Agent::Shell, Agent::Claude].into_iter().flat_map(|a| adapter_for(a).shims()).collect();
    let shell = crate::shell_integration::install(bin_dir, &shims);
    let restore = crate::restore::install(bin_dir);
    claude.and(shell).and(restore)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_report_their_kind() {
        for a in [Agent::Shell, Agent::Claude] {
            assert_eq!(adapter_for(a).kind(), a);
        }
    }

    #[test]
    fn no_startup_deadline_until_an_adapter_sets_one() {
        assert_eq!(adapter_for(Agent::Shell).startup_deadline(), None);
    }
}
