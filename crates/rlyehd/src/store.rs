//! `store.json`: what rlyehd knows about each session beyond its holder's
//! meta (state, the agent's own session id), and the workspaces. Rewritten
//! atomically on every change that is not ephemeral.

use cthux_proto::{Agent, AskedQuestion, Layout, OpenQuestion, Pos, PullRequest, SessionInfo, SessionState, Told, WorkspaceInfo};
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSession {
    pub id: String,
    pub name: String,
    pub agent: Agent,
    pub cwd: PathBuf,
    pub state: SessionState,
    pub agent_session_id: Option<String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub position: Option<Pos>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub agent_cwd: Option<PathBuf>,
    #[serde(default)]
    pub activity: Option<String>,
    #[serde(default)]
    pub running: Option<Agent>,
    #[serde(default)]
    pub agent_session_cwd: Option<PathBuf>,
    #[serde(default)]
    pub created_at: Option<u64>,
    #[serde(default)]
    pub question: Option<OpenQuestion>,
    #[serde(default)]
    pub orchestrator: bool,
    /// Before there was a choice, every orchestrator decided.
    #[serde(default = "yes")]
    pub answers: bool,
    #[serde(default)]
    pub told: Option<Told>,
    #[serde(default)]
    pub prompted: Option<bool>,
    #[serde(default)]
    pub run: u32,
    #[serde(default)]
    pub instructions: Option<String>,
    /// `Registry::named`.
    #[serde(default)]
    pub named: Vec<String>,
    /// It was being restarted: it comes back, however its holder ended.
    #[serde(default)]
    pub restarting: bool,
    /// What ran in it before that restart: may still have to be ended.
    #[serde(default)]
    pub old_run: Option<Removing>,
    #[serde(default)]
    pub asked: Vec<AskedQuestion>,
    #[serde(default)]
    pub pulls: Vec<PullRequest>,
    #[serde(default)]
    pub waiting_since: Option<u64>,
    /// How many dialogs were open, here or in the terminal: after a restart
    /// of rlyehd they are all in the terminal.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub open_dialogs: u32,
    /// Milliseconds since the epoch; set only on entries pending removal.
    #[serde(default)]
    pub ended_at: Option<u64>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn yes() -> bool {
    true
}

impl From<&SessionInfo> for StoredSession {
    fn from(s: &SessionInfo) -> Self {
        StoredSession {
            id: s.id.clone(),
            name: s.name.clone(),
            agent: s.agent,
            cwd: s.cwd.clone(),
            state: s.state,
            agent_session_id: s.agent_session_id.clone(),
            workspace: s.workspace.clone(),
            parent: s.parent.clone(),
            position: s.position,
            done: s.done,
            title: s.title.clone(),
            agent_cwd: s.agent_cwd.clone(),
            activity: s.activity.clone(),
            running: s.running,
            agent_session_cwd: s.agent_session_cwd.clone(),
            created_at: s.created_at,
            question: s.question.clone(),
            orchestrator: s.orchestrator,
            answers: s.answers,
            told: s.told.clone(),
            prompted: s.prompted,
            run: s.run,
            instructions: s.instructions.clone(),
            named: vec![],
            restarting: false,
            old_run: None,
            asked: s.asked.clone(),
            pulls: s.pulls.clone(),
            waiting_since: s.waiting_since,
            open_dialogs: s.dialogs + s.dialogs_in_terminal,
            ended_at: None,
        }
    }
}

/// What runs of a session that is to be ended (see `end`): one of a removed
/// workspace, or one that is being restarted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removing {
    pub id: String,
    /// The session's own process, which leads its terminal session. 0: none
    /// yet, as it is just being created.
    #[serde(default)]
    pub child_pid: u32,
    /// Its holder. 0: none yet, or noted by an older cthux.
    #[serde(default)]
    pub holder_pid: u32,
    /// The process groups seen in the terminal's foreground.
    #[serde(default)]
    pub groups: Vec<i32>,
    /// When its own process was last seen, or else when it was noted, in
    /// seconds since the epoch.
    #[serde(default)]
    pub at: u64,
    /// It was just being created: its holder may come up yet.
    #[serde(default)]
    pub starting: bool,
}

impl StoredSession {
    /// The session as it is listed while no holder of it runs yet.
    pub fn info(&self, layout: &Layout) -> SessionInfo {
        let mut s = SessionInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            agent: self.agent,
            cwd: self.cwd.clone(),
            state: SessionState::Unknown,
            socket: layout.holder_socket(&self.id),
            agent_session_id: self.agent_session_id.clone(),
            workspace: self.workspace.clone(),
            parent: self.parent.clone(),
            position: self.position,
            done: self.done,
            title: self.title.clone(),
            agent_cwd: self.agent_cwd.clone(),
            activity: self.activity.clone(),
            running: self.running,
            agent_session_cwd: self.agent_session_cwd.clone(),
            created_at: self.created_at,
            question: self.question.clone(),
            orchestrator: self.orchestrator,
            answers: self.answers,
            told: self.told.clone(),
            prompted: self.prompted,
            run: self.run,
            instructions: self.instructions.clone(),
            instructions_hash: self.instructions.as_deref().map(crate::authority::hash),
            asked: self.asked.clone(),
            pulls: self.pulls.clone(),
            waiting_since: self.waiting_since,
            dialog: 0,
            clashes: vec![],
            notice: false,
            dialogs: 0,
            dialogs_background: 0,
            dialogs_in_terminal: 0,
        };
        crate::asked::put_right(&mut s);
        s
    }
}

pub const STORE_VERSION: u32 = 4;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Store {
    pub sessions: Vec<StoredSession>,
    pub workspaces: Vec<WorkspaceInfo>,
    /// Entries this build can't read: written back as they are, after the others.
    pub kept_sessions: Vec<serde_json::Value>,
    pub kept_workspaces: Vec<serde_json::Value>,
    /// Sessions of removed workspaces whose processes may still run: to be
    /// ended, never listed or restored.
    pub removing: Vec<Removing>,
    /// The highest question number given out.
    pub last_question: u64,
    /// The conflicts that orchestrators were told of.
    pub told_clashes: Vec<ToldClash>,
}

/// Orchestrator `lead` was told that the work of sessions `a` and `b` would
/// conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldClash {
    pub a: String,
    pub b: String,
    pub lead: String,
}

/// What `load` found: the store, whether it may be written, and warnings as
/// `(key, text)` for the app to show.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub store: Store,
    pub writable: bool,
    /// The file was unreadable and renamed aside: the store is empty.
    pub set_aside: bool,
    pub warnings: Vec<(String, String)>,
}

const READ_TRIES: usize = 4;
const READ_RETRY_PAUSE: Duration = Duration::from_millis(50);

/// The saved store, read at startup; empty if there is none.
///
/// It is the only record of workspaces, parents, positions and done marks,
/// so a file that cannot be read or is no store at all is never written
/// over: it is renamed aside to `store.json.unreadable-<unix seconds>` and
/// the store starts empty (`writable: false` if even that fails). An entry
/// that does not parse goes to `kept_*` and is written back as it is. A
/// store from a newer cthux is not writable. A Plan-1 store (no
/// `workspaces`) is first copied to `store.json.plan1`, unless that exists
/// already, as saving its migration rewrites it.
pub fn load(path: &Path) -> Loaded {
    load_with(path, || std::fs::read(path))
}

pub(crate) fn load_with(path: &Path, mut read: impl FnMut() -> std::io::Result<Vec<u8>>) -> Loaded {
    let mut tries = 0;
    let bytes = loop {
        tries += 1;
        match read() {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Loaded { writable: true, ..Loaded::default() },
            Err(e) if e.kind() != ErrorKind::PermissionDenied && tries < READ_TRIES => std::thread::sleep(READ_RETRY_PAUSE),
            Err(e) => return unusable(path, &e.to_string()),
        }
    };
    let v: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return unusable(path, &e.to_string()),
    };
    let Some(sessions) = v.get("sessions").and_then(|s| s.as_array()) else {
        return unusable(path, "it has no list of sessions");
    };
    let workspaces = match v.get("workspaces") {
        None | Some(serde_json::Value::Null) => &Vec::new(),
        Some(serde_json::Value::Array(w)) => w,
        Some(_) => return unusable(path, "its workspaces are no list"),
    };
    let mut store = Store::default();
    split(sessions, &mut store.sessions, &mut store.kept_sessions);
    split(workspaces, &mut store.workspaces, &mut store.kept_workspaces);
    if let Some(ids) = v.get("removing").and_then(|r| r.as_array()) {
        store.removing = ids.iter().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
    }
    store.last_question = v.get("last_question").and_then(|n| n.as_u64()).unwrap_or(0);
    if let Some(told) = v.get("told_clashes").and_then(|t| t.as_array()) {
        store.told_clashes = told.iter().filter_map(|t| serde_json::from_value(t.clone()).ok()).collect();
    }
    let mut warnings = vec![];
    let mut writable = true;
    if v.get("version").and_then(|n| n.as_u64()).is_some_and(|n| n > u64::from(STORE_VERSION)) {
        writable = false;
        warnings.push(("store".into(), "The saved canvas is from a newer cthux. This one doesn't save over it.".into()));
    }
    let kept = store.kept_sessions.len() + store.kept_workspaces.len();
    if kept > 0 {
        warnings.push(("store-kept".into(), format!("{kept} saved entries couldn't be read by this cthux. They are kept as they are.")));
    }
    if v.get("workspaces").is_none() && writable {
        back_up(path, &sibling(path, ".plan1"), &bytes);
    }
    Loaded { store, writable, set_aside: false, warnings }
}

/// Parses each of `entries` on its own: into `good`, or as they are into `kept`.
fn split<T: serde::de::DeserializeOwned>(entries: &[serde_json::Value], good: &mut Vec<T>, kept: &mut Vec<serde_json::Value>) {
    for entry in entries {
        match serde_json::from_value(entry.clone()) {
            Ok(t) => good.push(t),
            Err(e) => {
                eprintln!("rlyehd: keeping a saved entry this build can't read ({e}): {entry}");
                kept.push(entry.clone());
            }
        }
    }
}

/// An empty store, after setting the file aside; not writable if that fails.
fn unusable(path: &Path, why: &str) -> Loaded {
    match set_aside(path) {
        Ok(aside) => {
            eprintln!("rlyehd: {} is unreadable ({why}); moved it to {}, starting empty", path.display(), aside.display());
            let name = aside.file_name().unwrap_or_default().to_string_lossy();
            let text = format!("The saved canvas couldn't be read ({why}). It was moved to {name}, and the canvas started empty.");
            Loaded { writable: true, set_aside: true, warnings: vec![("store".into(), text)], ..Loaded::default() }
        }
        Err(e) => {
            eprintln!("rlyehd: {} is unreadable ({why}) and could not be moved aside ({e}); saving nothing until restarted", path.display());
            let text = format!("The saved canvas couldn't be read ({why}) and was left as it is. Nothing is saved until cthux restarts.");
            Loaded { writable: false, warnings: vec![("store".into(), text)], ..Loaded::default() }
        }
    }
}

/// Reads the JSON file at `path`; a missing one gives an empty `T`. One that
/// can't be read or parsed is renamed aside (never overwritten), and the
/// warning is `moved(why, new name)`. If it can't be moved, it stays in place
/// with the warning `stuck(why)`, and the caller must not save over it.
/// `what` it starts without goes to the log.
pub(crate) fn load_or_set_aside<T: Default + serde::de::DeserializeOwned>(
    path: &Path,
    what: &str,
    moved: impl FnOnce(&str, &str) -> String,
    stuck: impl FnOnce(&str) -> String,
) -> (T, Option<String>) {
    let why = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(t) => return (t, None),
            Err(e) => e.to_string(),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => return (T::default(), None),
        Err(e) => e.to_string(),
    };
    let text = match set_aside(path) {
        Ok(aside) => {
            eprintln!("rlyehd: {} is unreadable ({why}); moved it to {}, starting with no {what}", path.display(), aside.display());
            moved(&why, &aside.file_name().unwrap_or_default().to_string_lossy())
        }
        Err(e) => {
            eprintln!("rlyehd: {} is unreadable ({why}) and could not be moved aside ({e}); starting with no {what}", path.display());
            stuck(&why)
        }
    };
    (T::default(), Some(text))
}

/// Renames `path` aside to `<name>.unreadable-<unix secs>[-n]`, a name not
/// taken yet; the new path.
pub(crate) fn set_aside(path: &Path) -> Result<PathBuf, String> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let base = format!(".unreadable-{secs}");
    let free = (0..100)
        .map(|n| sibling(path, &if n == 0 { base.clone() } else { format!("{base}-{n}") }))
        .find(|p| matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == ErrorKind::NotFound));
    match free {
        Some(aside) => std::fs::rename(path, &aside).map(|()| aside).map_err(|e| e.to_string()),
        None => Err("no free name to move it to".into()),
    }
}

/// Writes `bytes` to `backup` unless that exists.
fn back_up(path: &Path, backup: &Path, bytes: &[u8]) {
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(backup) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return,
        Err(e) => return eprintln!("rlyehd: back up {} to {}: {e}", path.display(), backup.display()),
    };
    match f.write_all(bytes) {
        Ok(()) => eprintln!("rlyehd: migrating {}; the original is kept as {}", path.display(), backup.display()),
        Err(e) => {
            eprintln!("rlyehd: back up {} to {}: {e}", path.display(), backup.display());
            let _ = std::fs::remove_file(backup);
        }
    }
}

pub fn save(path: &Path, store: &Store) -> std::io::Result<()> {
    let sessions: Vec<serde_json::Value> = store
        .sessions
        .iter()
        .map(|s| serde_json::to_value(s).expect("session serializes"))
        .chain(store.kept_sessions.iter().cloned())
        .collect();
    let workspaces: Vec<serde_json::Value> = store
        .workspaces
        .iter()
        .map(|w| serde_json::to_value(w).expect("workspace serializes"))
        .chain(store.kept_workspaces.iter().cloned())
        .collect();
    let mut v = serde_json::json!({"version": STORE_VERSION, "sessions": sessions, "workspaces": workspaces});
    if !store.removing.is_empty() {
        v["removing"] = serde_json::to_value(&store.removing).expect("notes serialize");
    }
    if store.last_question > 0 {
        v["last_question"] = store.last_question.into();
    }
    if !store.told_clashes.is_empty() {
        v["told_clashes"] = serde_json::to_value(&store.told_clashes).expect("notes serialize");
    }
    write_durable(path, &serde_json::to_vec_pretty(&v).expect("store serializes"))
}

/// `path` with `suffix` appended to its file name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    p.into()
}

/// Temp file, fsync it, rename, fsync the folder: readers see the old file
/// or the new one, and a crash loses neither.
///
/// Plain `fsync(2)`, not `sync_all`: on macOS that is `F_FULLFSYNC`, which
/// also flushes the drive's own cache and can take tens of milliseconds.
/// This runs on every saved change, twice, under the registry lock, on the
/// runtime's only thread. A power cut may then lose the latest saves, but
/// leaves a whole file.
pub(crate) fn write_durable(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_durable_as(path, bytes, 0o666)
}

/// `write_durable`, readable by the user only.
pub(crate) fn write_durable_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_durable_as(path, bytes, 0o600)
}

/// `mode`: of a new file, less the umask.
fn write_durable_as(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    let tmp = sibling(path, ".tmp");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&tmp)?;
    f.write_all(bytes)?;
    fsync(&f)?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    fsync(&std::fs::File::open(dir)?)
}

fn fsync(f: &std::fs::File) -> std::io::Result<()> {
    match unsafe { libc::fsync(f.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_shape() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        let l = load(&path);
        assert!(l.writable && l.warnings.is_empty());
        assert_eq!(l.store, Store::default(), "missing file");
        let store = Store {
            sessions: vec![StoredSession {
                id: "ab12cd34".into(),
                name: "s1".into(),
                agent: Agent::Claude,
                cwd: "/tmp".into(),
                state: SessionState::NeedsYou,
                agent_session_id: Some("uuid".into()),
                workspace: None,
                parent: None,
                position: Some(Pos { x: 1, y: -2 }),
                done: false,
                title: None,
                agent_cwd: None,
                activity: None,
                running: None,
                agent_session_cwd: Some("/w".into()),
                created_at: Some(1699999999000),
                question: Some(OpenQuestion { line: "Which?".into(), text: "Which?\nA or B.".into(), context: None }),
                orchestrator: true,
                answers: false,
                told: Some(Told { orchestrator: false, answers: false, by: Some("cd34".into()), by_name: Some("lead".into()), by_decides: false, instructions: Some("0a1b2c3d".into()) }),
                prompted: Some(false),
                run: 2,
                instructions: Some("Ask me.".into()),
                named: vec!["lead".into()],
                restarting: true,
                old_run: Some(Removing { id: "ab12cd34".into(), child_pid: 42, holder_pid: 41, groups: vec![42], at: 1700000000, starting: false }),
                asked: vec![AskedQuestion { number: 4, text: "Now?".into(), steps: vec![], about: None, about_name: None, at: 5, stage: cthux_proto::AskedStage::Replied, context: None }],
                pulls: vec![PullRequest { repo: "o/r".into(), number: 9, url: "u".into(), title: "T".into(), state: cthux_proto::PullState::Merged }],
                waiting_since: Some(1699999999500),
                open_dialogs: 0,
                ended_at: Some(1700000000000),
            }],
            workspaces: vec![WorkspaceInfo { id: "default".into(), name: "default".into(), folder: "/tmp".into(), tidy: true, issues: Default::default() }],
            last_question: 4,
            told_clashes: vec![ToldClash { a: "ab12cd34".into(), b: "cd34".into(), lead: "ef56".into() }],
            ..Store::default()
        };
        save(&path, &store).unwrap();
        assert_eq!(load(&path).store, store);
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"version": 4, "sessions": [{"id": "ab12cd34", "name": "s1", "agent": "claude", "cwd": "/tmp",
                "state": "needs_you", "agent_session_id": "uuid", "workspace": null, "parent": null,
                "position": {"x": 1, "y": -2}, "done": false, "title": null, "agent_cwd": null, "activity": null, "running": null,
                "agent_session_cwd": "/w", "created_at": 1699999999000u64,
                "question": {"line": "Which?", "text": "Which?\nA or B."}, "orchestrator": true, "answers": false,
                "told": {"orchestrator": false, "answers": false, "by": "cd34", "by_name": "lead", "by_decides": false, "instructions": "0a1b2c3d"}, "prompted": false, "run": 2, "instructions": "Ask me.", "named": ["lead"], "restarting": true,
                "old_run": {"id": "ab12cd34", "child_pid": 42, "holder_pid": 41, "groups": [42], "at": 1700000000, "starting": false},
                "asked": [{"number": 4, "text": "Now?", "steps": [], "about": null, "about_name": null, "at": 5, "stage": "replied"}], "pulls": [{"repo": "o/r", "number": 9, "url": "u", "title": "T", "state": "merged"}], "waiting_since": 1699999999500u64, "ended_at": 1700000000000u64}],
                "last_question": 4,
                "told_clashes": [{"a": "ab12cd34", "b": "cd34", "lead": "ef56"}],
                "workspaces": [{"id": "default", "name": "default", "folder": "/tmp", "tidy": true}]})
        );
        assert!(!dir.join("store.json.tmp").exists());
        assert!(!dir.join("store.json.plan1").exists(), "a store with workspaces is no Plan-1 store");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_orchestrator_saved_before_the_choice_decides() {
        let s: StoredSession = serde_json::from_value(serde_json::json!({
            "id": "a", "name": "s", "agent": "claude", "cwd": "/w", "state": "idle", "agent_session_id": null, "orchestrator": true
        }))
        .unwrap();
        assert!(s.answers);
    }

    #[test]
    fn removing_is_kept_only_while_there_is_some() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-rm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        let store = Store { removing: vec![Removing { id: "ab12cd34".into(), child_pid: 42, holder_pid: 41, groups: vec![42, 77], at: 1700000000, starting: true }], ..Store::default() };
        save(&path, &store).unwrap();
        assert_eq!(load(&path).store, store);
        save(&path, &Store::default()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("removing"));
        assert_eq!(load(&path).store, Store::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn store_plan1_file_loads() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-p1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        std::fs::write(
            &path,
            br#"{"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null}]}"#,
        )
        .unwrap();
        let store = load(&path).store;
        assert_eq!(store.sessions.len(), 1);
        let s = &store.sessions[0];
        assert!(s.workspace.is_none() && s.parent.is_none() && s.position.is_none() && !s.done);
        assert!(s.agent_cwd.is_none() && s.activity.is_none() && store.workspaces.is_empty());
        save(&path, &store).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["sessions"][0]["done"], false);
        assert!(v["sessions"][0].get("position").is_some());
        assert_eq!(v["workspaces"], serde_json::json!([]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn loads_entries_without_orchestrator_fields() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-orch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        std::fs::write(
            &path,
            br#"{"version":4,"sessions":[{"id":"ab12cd34","name":"s1","agent":"claude","cwd":"/tmp","state":"idle","agent_session_id":null}],"workspaces":[]}"#,
        )
        .unwrap();
        let s = &load(&path).store.sessions[0];
        assert_eq!((s.orchestrator, &s.told, s.prompted, s.run, &s.instructions), (false, &None, None, 0, &None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn store_plan2_file_loads() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-p2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        std::fs::write(
            &path,
            br#"{"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null,"workspace":"default","parent":null,"position":null,"done":false,"agent_cwd":null,"activity":null}],"workspaces":[]}"#,
        )
        .unwrap();
        let mut store = load(&path).store;
        assert_eq!(store.sessions[0].running, None);
        store.sessions[0].running = Some(Agent::Claude);
        save(&path, &store).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["sessions"][0]["running"], "claude");
        assert_eq!(load(&path).store.sessions[0].running, Some(Agent::Claude));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn store_plan3_file_loads() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-p3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        std::fs::write(
            &path,
            br#"{"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null,"workspace":"default","parent":null,"position":null,"done":false,"agent_cwd":null,"activity":null,"running":"claude"}],"workspaces":[]}"#,
        )
        .unwrap();
        let store = load(&path).store;
        assert_eq!((store.sessions[0].agent_session_cwd.clone(), store.sessions[0].ended_at), (None, None));
        save(&path, &store).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["sessions"][0]["agent_session_cwd"], serde_json::Value::Null);
        assert_eq!(v["sessions"][0]["ended_at"], serde_json::Value::Null);
        assert_eq!(v["sessions"][0]["running"], "claude");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn store_plan4_file_loads() {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-p4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.json");
        std::fs::write(
            &path,
            br#"{"version":4,"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null,"workspace":"default","parent":null,"position":null,"done":false,"agent_cwd":null,"activity":null,"running":"shell","agent_session_cwd":null,"ended_at":null}],"workspaces":[{"id":"default","name":"Home","folder":"/tmp"}]}"#,
        )
        .unwrap();
        let store = load(&path).store;
        assert_eq!((store.sessions[0].created_at, store.workspaces[0].tidy), (None, false));
        save(&path, &store).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["sessions"][0]["created_at"], serde_json::Value::Null);
        assert_eq!(v["workspaces"][0]["tidy"], false);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn fresh_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rlyehd-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The files `load` set aside in `dir`, by name.
    fn set_aside_files(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("store.json.unreadable-"))
            .collect();
        v.sort();
        v
    }

    fn chmod(p: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn unreadable_store_is_set_aside_never_overwritten() {
        let dir = fresh_dir("bad");
        let path = dir.join("store.json");
        // Not JSON: renamed aside as it is, and loads as empty.
        std::fs::write(&path, b"{not json").unwrap();
        let l = load(&path);
        assert_eq!((l.store, l.writable, l.set_aside), (Store::default(), true, true));
        assert!(!path.exists(), "still in place");
        let aside = set_aside_files(&dir);
        assert_eq!(aside.len(), 1, "{aside:?}");
        let name = aside[0].file_name().unwrap().to_string_lossy().into_owned();
        let secs: u64 = name.strip_prefix("store.json.unreadable-").unwrap().parse().expect("unix seconds");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert!(now.abs_diff(secs) < 60, "{name}");
        assert_eq!(std::fs::read(&aside[0]).unwrap(), b"{not json");
        // JSON, but not a store; and again within the same second: a name of its own.
        std::fs::write(&path, br#"{"sessions": 7}"#).unwrap();
        assert_eq!(load(&path).store, Store::default());
        let aside = set_aside_files(&dir);
        assert_eq!(aside.len(), 2, "{aside:?}");
        let contents: Vec<_> = aside.iter().map(|p| std::fs::read(p).unwrap()).collect();
        assert!(contents.contains(&b"{not json".to_vec()) && contents.contains(&br#"{"sessions": 7}"#.to_vec()));
        // One it may not read: set aside too, its content untouched.
        std::fs::write(&path, b"{\"sessions\": []}").unwrap();
        chmod(&path, 0o000);
        assert_eq!(load(&path).store, Store::default());
        assert!(!path.exists());
        let third: Vec<_> = set_aside_files(&dir).into_iter().filter(|p| !aside.contains(p)).collect();
        assert_eq!(third.len(), 1);
        chmod(&third[0], 0o644);
        assert_eq!(std::fs::read(&third[0]).unwrap(), b"{\"sessions\": []}");
        // Where it cannot even be renamed: an error, and the file stays as it is.
        std::fs::write(&path, b"garbage").unwrap();
        chmod(&dir, 0o555);
        let r = load(&path);
        chmod(&dir, 0o755);
        assert!(!r.writable, "{r:?}");
        assert!(r.warnings[0].1.ends_with("and was left as it is. Nothing is saved until cthux restarts."), "{r:?}");
        assert_eq!(std::fs::read(&path).unwrap(), b"garbage");
        assert_eq!(set_aside_files(&dir).len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn plan1_store_is_backed_up_once() {
        let dir = fresh_dir("p1backup");
        let path = dir.join("store.json");
        let backup = dir.join("store.json.plan1");
        let original = br#"{"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null}]}"#;
        std::fs::write(&path, original).unwrap();
        let store = load(&path).store;
        assert_eq!(store.sessions.len(), 1);
        assert_eq!(std::fs::read(&backup).unwrap(), original, "byte for byte");
        assert_eq!(std::fs::read(&path).unwrap(), original, "load alone writes nothing");
        // Migrated and saved: the new shape is never backed up.
        save(&path, &Store { workspaces: vec![WorkspaceInfo { id: "default".into(), name: "Home".into(), folder: "/h".into(), tidy: false, issues: Default::default() }], ..store }).unwrap();
        std::fs::remove_file(&backup).unwrap();
        load(&path);
        assert!(!backup.exists(), "recreated for a Plan-2 store");
        // A Plan-1 store again (an older rlyehd ran meanwhile): the first backup stays.
        std::fs::write(&backup, original).unwrap();
        std::fs::write(&path, br#"{"sessions":[]}"#).unwrap();
        assert_eq!(load(&path).store, Store::default());
        assert_eq!(std::fs::read(&backup).unwrap(), original, "overwritten");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const GOOD_SESSION: &str = r#"{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null}"#;
    const GOOD_WORKSPACE: &str = r#"{"id":"default","name":"Home","folder":"/h"}"#;

    #[test]
    fn one_bad_entry_is_kept_not_fatal() {
        let dir = fresh_dir("kept");
        let path = dir.join("store.json");
        let bad_session = serde_json::json!({"id": "x1", "agent": "codex", "name": "x"});
        let bad_workspace = serde_json::json!({"id": 7});
        std::fs::write(
            &path,
            format!(r#"{{"sessions":[{GOOD_SESSION},{bad_session}],"workspaces":[{GOOD_WORKSPACE},{bad_workspace}]}}"#),
        )
        .unwrap();
        let l = load(&path);
        assert!(l.writable && !l.set_aside);
        assert_eq!((l.store.sessions.len(), l.store.workspaces.len()), (1, 1));
        assert_eq!((l.store.kept_sessions.clone(), l.store.kept_workspaces.clone()), (vec![bad_session.clone()], vec![bad_workspace.clone()]));
        assert_eq!(
            l.warnings,
            [("store-kept".to_string(), "2 saved entries couldn't be read by this cthux. They are kept as they are.".to_string())]
        );
        assert!(set_aside_files(&dir).is_empty());
        save(&path, &l.store).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["version"], 4);
        assert_eq!(v["sessions"][1], bad_session);
        assert_eq!(v["workspaces"][1], bad_workspace);
        assert_eq!((v["sessions"].as_array().unwrap().len(), v["workspaces"].as_array().unwrap().len()), (2, 2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn newer_store_is_never_written() {
        let dir = fresh_dir("newer");
        let path = dir.join("store.json");
        std::fs::write(&path, format!(r#"{{"version":5,"sessions":[{GOOD_SESSION}],"workspaces":[]}}"#)).unwrap();
        let l = load(&path);
        assert!(!l.writable);
        assert_eq!(l.store.sessions.len(), 1);
        assert_eq!(
            l.warnings,
            [("store".to_string(), "The saved canvas is from a newer cthux. This one doesn't save over it.".to_string())]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn transient_read_error_is_retried() {
        let dir = fresh_dir("retry");
        let path = dir.join("store.json");
        std::fs::write(&path, format!(r#"{{"sessions":[{GOOD_SESSION}],"workspaces":[]}}"#)).unwrap();
        let mut reads = 0;
        let l = load_with(&path, || {
            reads += 1;
            if reads <= 2 { Err(std::io::Error::other("flaky")) } else { std::fs::read(&path) }
        });
        assert_eq!((reads, l.store.sessions.len(), l.writable), (3, 1, true));
        assert!(l.warnings.is_empty() && set_aside_files(&dir).is_empty());
        let mut reads = 0;
        let l = load_with(&path, || {
            reads += 1;
            Err(std::io::Error::other("broken"))
        });
        assert_eq!(reads, 4);
        assert!(l.writable && l.store == Store::default());
        assert_eq!(set_aside_files(&dir).len(), 1);
        assert!(l.warnings[0].1.starts_with("The saved canvas couldn't be read (broken). It was moved to store.json.unreadable-"), "{l:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
