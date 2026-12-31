//! Workspaces: named canvases, each with the folder new sessions start in.
//! Every session belongs to one; the default workspace ("Home", the user's
//! home folder) always exists and takes every session that has none.

use cthux_proto::{SessionInfo, WorkspaceInfo, DEFAULT_WORKSPACE_ID};
use std::path::Path;

/// Longest workspace name, in characters (not bytes).
pub const MAX_WORKSPACE_NAME_CHARS: usize = 40;

/// The name to store: `name` trimmed, 1..=40 characters of any Unicode but
/// no control characters.
pub fn validate_workspace_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let n = name.chars().count();
    if n == 0 {
        return Err("a workspace needs a name".into());
    }
    if n > MAX_WORKSPACE_NAME_CHARS {
        return Err(format!("workspace name {name:?} is longer than {MAX_WORKSPACE_NAME_CHARS} characters"));
    }
    if name.chars().any(char::is_control) {
        return Err(format!("workspace name {name:?} has control characters"));
    }
    Ok(name.to_string())
}

/// The workspace that always exists: "Home", in the user's home folder.
pub fn default_workspace(home: &Path) -> WorkspaceInfo {
    WorkspaceInfo { id: DEFAULT_WORKSPACE_ID.into(), name: "Home".into(), folder: home.to_path_buf(), tidy: false, issues: Default::default() }
}

/// Whether a workspace has this name, ignoring case.
pub fn name_taken(workspaces: &[WorkspaceInfo], name: &str) -> bool {
    let name = name.to_lowercase();
    workspaces.iter().any(|w| w.name.to_lowercase() == name)
}

/// Startup: puts the default workspace first (adding it if missing) and
/// every session whose workspace is missing or unknown into it. True if
/// anything changed.
pub fn migrate(workspaces: &mut Vec<WorkspaceInfo>, sessions: &mut [SessionInfo], home: &Path) -> bool {
    let mut changed = false;
    match workspaces.iter().position(|w| w.id == DEFAULT_WORKSPACE_ID) {
        Some(0) => {}
        Some(i) => {
            let d = workspaces.remove(i);
            workspaces.insert(0, d);
            changed = true;
        }
        None => {
            workspaces.insert(0, default_workspace(home));
            changed = true;
        }
    }
    for s in sessions {
        if !s.workspace.as_ref().is_some_and(|id| workspaces.iter().any(|w| &w.id == id)) {
            s.workspace = Some(DEFAULT_WORKSPACE_ID.into());
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use cthux_proto::{Agent, SessionState};

    fn session(id: &str, workspace: Option<&str>) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            name: id.into(),
            agent: Agent::Shell,
            cwd: "/tmp".into(),
            state: SessionState::Idle,
            socket: "/x.sock".into(),
            agent_session_id: None,
            workspace: workspace.map(Into::into),
            parent: None,
            position: None,
            done: false,
            title: None,
            agent_cwd: None,
            activity: None,
            running: None,
            agent_session_cwd: None,
            created_at: None,
            question: None,
            orchestrator: false,
            answers: false,
            told: None,
            prompted: None,
            run: 0,
            instructions: None,
            instructions_hash: None,
            asked: vec![],
            pulls: vec![],
            waiting_since: None,
            dialog: 0,
            clashes: vec![],
            notice: false,
            dialogs: 0,
            dialogs_background: 0,
            dialogs_in_terminal: 0,
        }
    }

    fn ws(id: &str, name: &str) -> WorkspaceInfo {
        WorkspaceInfo { id: id.into(), name: name.into(), folder: "/tmp".into(), tidy: false, issues: Default::default() }
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(validate_workspace_name("  Shop \t").as_deref(), Ok("Shop"));
        assert_eq!(validate_workspace_name("R'lyeh 🐙 / ünïcødé").as_deref(), Ok("R'lyeh 🐙 / ünïcødé"));
        let forty = "ö".repeat(MAX_WORKSPACE_NAME_CHARS);
        assert_eq!(validate_workspace_name(&forty), Ok(forty.clone()), "40 characters, 80 bytes");
        assert_eq!(validate_workspace_name(&format!(" {forty} ")), Ok(forty.clone()), "counted after trimming");
        for bad in ["", "   ", "\n", "a\tb", "a\u{7f}b", "a\u{0}b", "a\u{9b}b"] {
            assert!(validate_workspace_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_workspace_name(&format!("{forty}x")).is_err(), "41 characters");
    }

    #[test]
    fn default_workspace_is_home() {
        let d = default_workspace(Path::new("/Users/someone"));
        assert_eq!(d, WorkspaceInfo { id: DEFAULT_WORKSPACE_ID.into(), name: "Home".into(), folder: "/Users/someone".into(), tidy: false, issues: Default::default() });
    }

    #[test]
    fn names_are_taken_ignoring_case() {
        let all = [default_workspace(Path::new("/h")), ws("ab12cd34", "Shop")];
        assert!(name_taken(&all, "shop") && name_taken(&all, "SHOP") && name_taken(&all, "home"));
        assert!(name_taken(&[ws("ab12cd34", "Ärger")], "ärger"));
        assert!(!name_taken(&all, "Shops"));
    }

    #[test]
    fn migrate_adds_default_first_and_homes_strays() {
        let home = Path::new("/h");
        // A Plan-1 store: no workspaces, sessions without one.
        let (mut wss, mut ss) = (vec![], vec![session("a", None), session("b", None)]);
        assert!(migrate(&mut wss, &mut ss, home));
        assert_eq!(wss, [default_workspace(home)]);
        assert!(ss.iter().all(|s| s.workspace.as_deref() == Some(DEFAULT_WORKSPACE_ID)));
        assert!(!migrate(&mut wss, &mut ss, home), "a second run changes nothing");

        // Known workspaces stay; an unknown one counts as none. A stored
        // default keeps its folder, and moves to the front.
        let shop = ws("ab12cd34", "Shop");
        let old_home = WorkspaceInfo { folder: "/old".into(), ..default_workspace(home) };
        let mut wss = vec![shop.clone(), old_home.clone()];
        let mut ss = vec![session("a", Some("ab12cd34")), session("b", Some("0badc0de")), session("c", Some("default"))];
        assert!(migrate(&mut wss, &mut ss, home));
        assert_eq!(wss, [old_home, shop]);
        let homes: Vec<_> = ss.iter().map(|s| s.workspace.as_deref().unwrap()).collect();
        assert_eq!(homes, ["ab12cd34", "default", "default"]);
    }
}
