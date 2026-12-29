//! Plain shell sessions: a login, interactive `$SHELL`. Its zsh hooks
//! (`precmd`, `preexec`) tell working from idle and report the folder.

use super::{AgentAdapter, HookOutcome, LaunchCtx, LaunchSpec};
use cthux_proto::{Agent, SessionState};

pub struct ShellAdapter;

impl AgentAdapter for ShellAdapter {
    fn kind(&self) -> Agent {
        Agent::Shell
    }

    fn label(&self) -> &'static str {
        "shell"
    }

    fn launch(&self, ctx: &LaunchCtx) -> anyhow::Result<LaunchSpec> {
        Ok(LaunchSpec { program: ctx.shell.clone(), args: vec!["-l".into(), "-i".into()], env: vec![] })
    }

    fn on_hook(&self, _: SessionState, payload: &serde_json::Value) -> HookOutcome {
        match payload.get("hook_event_name").and_then(|v| v.as_str()) {
            Some("preexec") => HookOutcome { state: Some(SessionState::Working), ..HookOutcome::default() },
            Some("precmd") => HookOutcome {
                state: Some(SessionState::Idle),
                cwd: payload.get("cwd").and_then(|v| v.as_str()).filter(|c| !c.is_empty()).map(Into::into),
                ..HookOutcome::default()
            },
            _ => HookOutcome::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_login_interactive_shell() {
        let ctx = LaunchCtx {
            id: "ab12cd34".into(),
            name: "s1".into(),
            cwd: "/tmp".into(),
            session_dir: "/h/sessions/ab12cd34".into(),
            bin_dir: "/h/bin".into(),
            shell: "/bin/bash".into(),
            prompt: None,
        };
        let spec = ShellAdapter.launch(&ctx).unwrap();
        assert_eq!(spec, LaunchSpec { program: "/bin/bash".into(), args: vec!["-l".into(), "-i".into()], env: vec![] });
        assert_eq!(ShellAdapter.on_hook(SessionState::Idle, &serde_json::json!({"a": 1})), HookOutcome::default());
    }

    #[test]
    fn precmd_and_preexec() {
        let on = |p: serde_json::Value| ShellAdapter.on_hook(SessionState::Idle, &p);
        let st = |s| HookOutcome { state: Some(s), ..HookOutcome::default() };
        assert_eq!(on(serde_json::json!({"hook_event_name": "preexec"})), st(SessionState::Working));
        assert_eq!(on(serde_json::json!({"hook_event_name": "precmd"})), st(SessionState::Idle));
        let out = on(serde_json::json!({"hook_event_name": "precmd", "cwd": "/src"}));
        assert_eq!((out.state, out.cwd), (Some(SessionState::Idle), Some("/src".into())));
        assert_eq!(on(serde_json::json!({"hook_event_name": "precmd", "cwd": ""})).cwd, None);
        assert_eq!(on(serde_json::json!({"hook_event_name": "other"})), HookOutcome::default());
    }
}
