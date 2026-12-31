//! The live sessions and the workspaces, behind one `Mutex`, and the
//! changes to them: every change is broadcast as an `Event`, and persisted
//! to `store.json` unless it is ephemeral (an activity line).
//!
//! Locking: the registry lock is only held briefly (including the small
//! `store.json` write, so writes land in order) and never across an `.await`.

use crate::agent::text::cut;
use crate::agent::{adapter_for, initial_state, input_seen_outcome, AskedChange, HookOutcome, LaunchCtx};
use crate::asked;
use crate::authority::{self, is_below, Authority, Files, Node};
use crate::brief_work::{turn_over, BriefWork, News, Start};
use crate::briefs::{tidy, BriefBook};
use crate::clashes::Radar;
use crate::dialogs::Dialogs;
use crate::end::{self, end_session};
use crate::issues::IssueDetails;
use crate::messages::MessageLog;
use crate::restart::Report;
use crate::restore::{self, RestoreEnv, RESTORE_DEADLINE};
use crate::scrollback::{restore_dump, saved_tail, Scrollback, RESTORE_CAP};
use crate::spawn::{self, HolderConn, HolderEnv, Probe};
use crate::store::{self, Removing, Store, StoredSession, ToldClash};
use crate::workspaces::{self, default_workspace, validate_workspace_name};
use cthux_proto::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

/// How long a rediscovered holder has to answer `Hello` before it counts
/// as slow (still registered: a process serves its socket).
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(2);
/// A watch connection that drops without `Exited` (e.g. the holder dropped
/// it for falling behind) is made again if the holder answers one of these
/// probes.
const REWATCH_TRIES: u32 = 10;
const REWATCH_DELAY: Duration = Duration::from_millis(200);
const EVENT_BACKLOG: usize = 256;
/// How long an ended session stays in the store. A shutdown that killed it
/// kills rlyehd within this time, so the session comes back.
/// `$CTHUX_END_GRACE_MS` overrides (tests).
pub const END_GRACE: Duration = Duration::from_secs(10);
/// Why a session can't be created any more; the app shows it as it is.
pub(crate) const WORKSPACE_GONE: &str = "The workspace was removed.";
/// Why a session can't be an orchestrator; the app shows it as it is.
pub(crate) const NOT_CLAUDE: &str = "Only a Claude session can be an orchestrator.";

const MAX_TITLE_CHARS: usize = 80;

/// How long making a session an orchestrator waits for what is being typed
/// into it: longer than that can take.
const LONGEST_TYPING: Duration = spawn::TYPE_TIMEOUT.saturating_mul(2);

/// A session that ended but is still saved, with its files, until its grace
/// is over.
struct Ending {
    /// With `ended_at` set.
    session: StoredSession,
    /// The ids of its children when it ended; they are saved under it.
    children: Vec<String>,
}

/// A live session's switch of `running` to the shell, not saved yet: until
/// the end grace is over it is saved with what ran before, as a shutdown
/// that kills its agent first kills rlyehd within that time (the agent then
/// comes back). Holds nothing agent-specific: the shell is every node's base.
struct Hold {
    id: String,
    /// Tells it from a later hold of the same session.
    seq: u64,
    running: Option<Agent>,
    agent_session_id: Option<String>,
    agent_session_cwd: Option<PathBuf>,
    question: Option<OpenQuestion>,
    asked: Vec<AskedQuestion>,
    waiting_since: Option<u64>,
}

impl Hold {
    fn apply(&self, saved: &mut StoredSession) {
        saved.running = self.running;
        saved.agent_session_id = self.agent_session_id.clone();
        saved.agent_session_cwd = self.agent_session_cwd.clone();
        saved.question = self.question.clone();
        saved.asked = self.asked.clone();
        saved.waiting_since = self.waiting_since;
    }
}

#[derive(Default)]
struct Holds {
    list: Vec<Hold>,
    last: u64,
}

impl Holds {
    /// `s`'s `running` is about to switch to `to`. To the shell, with a
    /// grace: held (the hold's `seq`, for `end`). Any other switch is saved
    /// at once and ends a hold.
    fn switch(&mut self, s: &SessionInfo, to: Agent, grace: Duration) -> Option<u64> {
        if to != Agent::Shell {
            self.list.retain(|h| h.id != s.id);
            return None;
        }
        if grace.is_zero() || self.list.iter().any(|h| h.id == s.id) {
            return None;
        }
        self.last += 1;
        self.list.push(Hold {
            id: s.id.clone(),
            seq: self.last,
            running: s.running,
            agent_session_id: s.agent_session_id.clone(),
            agent_session_cwd: s.agent_session_cwd.clone(),
            question: s.question.clone(),
            asked: s.asked.clone(),
            waiting_since: s.waiting_since,
        });
        Some(self.last)
    }

    fn of(&self, id: &str) -> Option<&Hold> {
        self.list.iter().find(|h| h.id == id)
    }

    /// Ends hold `seq` of `id`; whether it was still there.
    fn end(&mut self, id: &str, seq: u64) -> bool {
        let before = self.list.len();
        self.list.retain(|h| (h.id.as_str(), h.seq) != (id, seq));
        self.list.len() != before
    }

    fn take(&mut self, id: &str) -> Option<Hold> {
        let i = self.list.iter().position(|h| h.id == id)?;
        Some(self.list.remove(i))
    }
}

/// An issue the user dropped, as it was read from `at` on.
pub(crate) struct Dropped {
    pub details: IssueDetails,
    pub at: u64,
}

#[derive(Default)]
struct Reserved {
    id: String,
    name: String,
    /// Where it goes, once its holder is being started (see `place`).
    workspace: Option<String>,
    /// The orchestrator its agent is told of (see `Registry::named`).
    named: Option<String>,
}

#[derive(Default)]
pub struct Registry {
    /// In creation order.
    pub(crate) sessions: Vec<SessionInfo>,
    /// Creates in flight: taken, but not live yet.
    reserved: Vec<Reserved>,
    /// In creation order, the default first.
    pub(crate) workspaces: Vec<WorkspaceInfo>,
    /// Messages seen between sessions (`messages.json`).
    messages: MessageLog,
    /// What each session works on (`briefs.json`).
    pub(crate) briefs: BriefBook,
    /// By session: when an issue was dropped on it that it hasn't started on.
    pub(crate) pickups: HashMap<String, tokio::time::Instant>,
    /// By session: the issue it was created for, until its agent is ready or
    /// starts on it.
    pub(crate) launches: HashMap<String, String>,
    /// The sessions in which a dialog may be open, whatever their state says
    /// (`HookOutcome::asking`).
    pub(crate) asking: HashSet<String>,
    /// The sessions whose prompt holds text that isn't sent, as the app says.
    pub(crate) unsent: HashSet<String>,
    /// By session: an issue is being started there, as long as the mark lives.
    pub(crate) starting: Vec<(String, Weak<Start>)>,
    /// Saved entries this build can't read, written back as they are.
    kept_sessions: Vec<serde_json::Value>,
    kept_workspaces: Vec<serde_json::Value>,
    /// Ended, not yet committed, in end order.
    ending: Vec<Ending>,
    /// Saved sessions that are not live: their restore or restart failed, or a holder
    /// not ours to replace has their id. Saved as they are, their names
    /// taken, not listed; tried again at the next start.
    pub(crate) unrestored: Vec<StoredSession>,
    /// Closed sessions, and those of removed workspaces, whose processes may still run (see
    /// `Store::removing`).
    pub(crate) removing: Vec<Removing>,
    /// The highest question number given out.
    pub(crate) last_question: u64,
    /// The conflicts that orchestrators were told of.
    pub(crate) told_clashes: Vec<ToldClash>,
    /// Switches to the shell not saved yet.
    holds: Holds,
    /// By session in which an agent runs: the orchestrators its file has
    /// named since that agent last reported its start. It may have read
    /// any of them (Claude reports only once the user trusts the folder), so
    /// a new session can't have their names.
    pub(crate) named: HashMap<String, Vec<String>>,
    /// When each session that `discover` restored was restored.
    restored_at: HashMap<String, tokio::time::Instant>,
    /// The live sessions that are being restarted (see `restart`), with what
    /// ran in them before.
    pub(crate) restarting: HashMap<String, Removing>,
    /// Those whose restart a stop of rlyehd cut short, but whose old holder
    /// still ran at this start. It may have been hung up on: if it ends soon,
    /// that is the restart's doing, which then goes on. Saved as marked, too.
    pub(crate) cut_short: HashMap<String, Removing>,
    /// By session being restarted whose new holder is starting: what its new
    /// agent has reported so far.
    pub(crate) early: HashMap<String, Vec<Report>>,
    /// By live session: the task that watches its holder.
    pub(crate) watches: HashMap<String, JoinHandle<()>>,
    pub(crate) dialogs: Dialogs,
}

impl Registry {
    fn name_taken(&self, name: &str) -> bool {
        self.taken_names().contains(&name)
    }

    fn id_taken(&self, id: &str) -> bool {
        self.sessions.iter().any(|s| s.id == id) || self.reserved.iter().any(|r| r.id == id)
            || self.ending.iter().any(|e| e.session.id == id)
            || self.unrestored.iter().any(|s| s.id == id)
            || self.removing.iter().any(|r| r.id == id)
    }

    /// Also the names running agents were told, or may have been told (see
    /// `named`), decide for them, whoever had them: a new session of that
    /// name would inherit the authority. The holder of an unrestored session
    /// may still run too.
    fn taken_names(&self) -> Vec<&str> {
        let live = self.sessions.iter().map(|s| s.name.as_str());
        let reserved = self.reserved.iter().map(|r| r.name.as_str());
        let unrestored = self.unrestored.iter().map(|s| s.name.as_str());
        let told = self.sessions.iter().map(|s| &s.told).chain(self.unrestored.iter().map(|s| &s.told));
        let told = told.filter_map(|t| t.as_ref()?.by_name.as_deref());
        let starting = self.reserved.iter().filter_map(|r| r.named.as_ref());
        let named = self.named.values().chain(self.unrestored.iter().map(|s| &s.named)).flatten();
        let named = named.chain(starting).map(String::as_str);
        live.chain(reserved).chain(unrestored).chain(told).chain(named).collect()
    }

    /// See `Reserved::named`.
    pub(crate) fn note_start(&mut self, id: &str, named: Option<String>) {
        if let Some(r) = self.reserved.iter_mut().find(|r| r.id == id) {
            r.named = named;
        }
    }

    pub(crate) fn live(&self, id: &str) -> Option<&SessionInfo> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub(crate) fn live_mut(&mut self, id: &str) -> Option<&mut SessionInfo> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    /// Restored so lately that login may still be busy.
    pub(crate) fn restored_lately(&self, id: &str) -> bool {
        self.restored_at.get(id).is_some_and(|t| t.elapsed() < RESTORE_DEADLINE)
    }

    /// Forgets what is only known of a session while it is live, but for the
    /// session itself.
    pub(crate) fn forget_run(&mut self, id: &str) {
        self.restored_at.remove(id);
        self.asking.remove(id);
        self.unsent.remove(id);
        self.restarting.remove(id);
        self.cut_short.remove(id);
        self.early.remove(id);
        self.watches.remove(id);
    }

    /// The same for one that was taken out for good. The mark of a restart
    /// stays: that then ends what it started.
    pub(crate) fn forget_removed(&mut self, id: &str) {
        self.dialogs.forget(id);
        self.holds.take(id);
        self.named.remove(id);
        self.restored_at.remove(id);
        self.asking.remove(id);
        self.unsent.remove(id);
        self.watches.remove(id);
        self.cut_short.remove(id);
    }

    /// Where a new session goes: `(workspace, parent)`. A live parent
    /// decides, and its children share its workspace; otherwise the session
    /// is a root in `workspace`, or the default. Err: an unknown workspace.
    fn placement(&self, workspace: Option<&str>, parent: Option<&str>) -> Result<(String, Option<String>), String> {
        if let Some(p) = parent.and_then(|p| self.live(p)) {
            let ws = p.workspace.clone().unwrap_or_else(|| DEFAULT_WORKSPACE_ID.into());
            return Ok((ws, Some(p.id.clone())));
        }
        let ws = workspace.unwrap_or(DEFAULT_WORKSPACE_ID);
        if !self.workspaces.iter().any(|w| w.id == ws) {
            return Err(format!("no workspace {ws:?}"));
        }
        Ok((ws.to_string(), None))
    }

    /// Makes `parent` the parent of each of `id`'s children; returns them.
    fn adopt_children(&mut self, id: &str, parent: Option<String>) -> Vec<SessionInfo> {
        let children = self.sessions.iter_mut().filter(|s| s.parent.as_deref() == Some(id));
        children
            .map(|s| {
                s.parent = parent.clone();
                s.clone()
            })
            .collect()
    }

    /// Err: why live session `s` can't become a child of `parent`.
    fn may_go_below(&self, s: &SessionInfo, parent: &SessionInfo) -> Result<(), String> {
        let workspace = |s: &SessionInfo| s.workspace.clone().unwrap_or_else(|| DEFAULT_WORKSPACE_ID.into());
        let (name, up) = (&s.name, &parent.name);
        if s.id == parent.id {
            return Err(format!("{name} can't be its own parent."));
        }
        if workspace(s) != workspace(parent) {
            return Err(format!("{name} and {up} are in different workspaces."));
        }
        if is_below(&parent.id, &s.id, &self.nodes()) {
            return Err(format!("{up} is below {name} already, so it can't become its parent."));
        }
        // One that ended just now or couldn't be restored may come back, with
        // its place in the saved tree.
        let saved = self.to_store().sessions;
        let nodes: Vec<Node> = saved.iter().map(|s| Node::of_saved(s, None)).collect();
        if is_below(&parent.id, &s.id, &nodes) {
            return Err(format!(
                "{up} is still below {name}, through a session that isn't shown: it has just ended, or it couldn't be restored. So {up} can't become its parent."
            ));
        }
        Ok(())
    }

    /// A live session as it is saved.
    pub(crate) fn saved(&self, s: &SessionInfo) -> StoredSession {
        let mut saved = StoredSession::from(s);
        if let Some(h) = self.holds.of(&s.id) {
            h.apply(&mut saved);
        }
        saved.named = self.named.get(&s.id).cloned().unwrap_or_default();
        saved.old_run = self.restarting.get(&s.id).or_else(|| self.cut_short.get(&s.id)).cloned();
        saved.restarting = saved.old_run.is_some();
        saved
    }

    pub(crate) fn to_store(&self) -> Store {
        // A session that an ending names as a child (live or itself ended)
        // is saved under the first such ending: the saved tree stays the
        // one from before the end until the end is committed.
        let under = |saved: &mut StoredSession| {
            if let Some(e) = self.ending.iter().find(|e| e.children.contains(&saved.id)) {
                saved.parent = Some(e.session.id.clone());
            }
        };
        let live = self.sessions.iter().map(|s| {
            let mut saved = self.saved(s);
            under(&mut saved);
            saved
        });
        let ended = self.ending.iter().map(|e| {
            let mut saved = e.session.clone();
            under(&mut saved);
            saved
        });
        Store {
            sessions: live.chain(self.unrestored.iter().cloned()).chain(ended).collect(),
            workspaces: self.workspaces.clone(),
            kept_sessions: self.kept_sessions.clone(),
            kept_workspaces: self.kept_workspaces.clone(),
            removing: self.removing.clone(),
            last_question: self.last_question,
            told_clashes: self.told_clashes.clone(),
        }
    }
}

/// The nearest live session up `parent`'s line, by the saved parents: the
/// children of a session that ended while rlyehd was down move up, as they
/// would have on its removal.
fn live_ancestor(mut parent: Option<String>, live: impl Fn(&str) -> bool, saved: &[StoredSession]) -> Option<String> {
    // Each step goes one up: more steps than saved sessions is a cycle.
    for _ in 0..=saved.len() {
        match parent.as_deref() {
            Some(p) if !live(p) => parent = saved.iter().find(|s| s.id == p).and_then(|s| s.parent.clone()),
            _ => return parent,
        }
    }
    None
}

pub struct Service {
    pub layout: Layout,
    pub holder_bin: PathBuf,
    pub holder_env: HolderEnv,
    pub shell: PathBuf,
    /// `build_id` of this rlyehd's executable (`Response::Version`).
    pub build: String,
    /// The user's home folder: the default workspace's.
    pub user_home: PathBuf,
    registry: Mutex<Registry>,
    pub(crate) events: broadcast::Sender<Event>,
    /// Issues and brief writers.
    pub(crate) work: BriefWork,
    pub(crate) radar: Radar,
    /// `store.json` was unreadable and could not be moved aside at startup,
    /// or is from a newer cthux: writing it would replace it, so nothing is
    /// saved until a restart.
    store_stuck: AtomicBool,
    /// `messages.json` was unreadable and could not be moved aside: same.
    messages_stuck: AtomicBool,
    /// `briefs.json` too.
    pub(crate) briefs_stuck: AtomicBool,
    /// The files that tell the sessions who decides.
    pub(crate) authority: Files,
    /// What the app should tell the user, by key (see `set_warning`).
    warnings: Mutex<BTreeMap<String, String>>,
    /// `END_GRACE`, or `$CTHUX_END_GRACE_MS`; read once.
    end_grace: Duration,
    /// When this boot began (unix seconds), if it could be read: saved
    /// sessions whose holders ended before it come back (see `discover`).
    boot: Option<u64>,
}

/// A name (and id) held for a create in flight; released on drop unless
/// the session was added.
pub struct Reservation {
    svc: Arc<Service>,
    pub id: String,
    armed: bool,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.armed {
            let mut reg = self.svc.lock();
            reg.reserved.retain(|r| r.id != self.id);
            // Noted when its workspace was removed, but it never started.
            let noted = reg.removing.len();
            reg.removing.retain(|r| r.id != self.id);
            if reg.removing.len() != noted {
                self.svc.persist(&mut reg);
            }
        }
    }
}

impl Service {
    pub fn new(
        layout: Layout,
        holder_bin: PathBuf,
        holder_env: HolderEnv,
        shell: PathBuf,
        build: String,
        user_home: PathBuf,
        boot: Option<u64>,
    ) -> Arc<Service> {
        // `discover` replaces this with the saved workspaces.
        let registry = Registry { workspaces: vec![default_workspace(&user_home)], ..Registry::default() };
        Arc::new(Service {
            work: BriefWork::new(&layout, &shell),
            radar: Radar::default(),
            layout,
            holder_bin,
            holder_env,
            shell,
            build,
            user_home,
            registry: Mutex::new(registry),
            events: broadcast::channel(EVENT_BACKLOG).0,
            store_stuck: AtomicBool::new(false),
            messages_stuck: AtomicBool::new(false),
            briefs_stuck: AtomicBool::new(false),
            authority: Files::default(),
            warnings: Mutex::new(BTreeMap::new()),
            end_grace: std::env::var("CTHUX_END_GRACE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .map_or(END_GRACE, Duration::from_millis),
            boot,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` under the registry lock: how other modules reach the
    /// registry, so that they can't keep the lock across an `.await`.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&mut Registry) -> R) -> R {
        f(&mut self.lock())
    }

    /// Saves `reg` to `store.json`; whether it was written. Every change to
    /// who decides for whom passes here, so the files follow it.
    pub(crate) fn persist(&self, reg: &mut Registry) -> bool {
        reg.note_named();
        self.sync_authority(reg);
        self.write_store(&reg.to_store())
    }

    pub(crate) fn write_store(&self, store: &Store) -> bool {
        if self.store_stuck.load(Ordering::Relaxed) {
            return false;
        }
        let path = self.layout.store_file();
        match store::save(&path, store) {
            Ok(()) => {
                self.set_warning("store-write", None);
                true
            }
            Err(e) => {
                eprintln!("rlyehd: write {}: {e}", path.display());
                self.set_warning("store-write", Some(format!("Can't save the canvas: {e}.")));
                false
            }
        }
    }

    /// Sets (or with `None` clears) the warning `key`; a change is broadcast
    /// as `Event::Warnings`.
    pub fn set_warning(&self, key: &str, text: Option<String>) {
        let mut warnings = self.warnings.lock().unwrap_or_else(|e| e.into_inner());
        let changed = match text {
            Some(t) => warnings.insert(key.to_string(), t.clone()).as_ref() != Some(&t),
            None => warnings.remove(key).is_some(),
        };
        if changed {
            let _ = self.events.send(Event::Warnings { warnings: warnings.values().cloned().collect() });
        }
    }

    /// The warnings to show, in key order.
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Someone listens who can show things to the user.
    pub(crate) fn app_is_there(&self) -> bool {
        self.events.receiver_count() > 0
    }

    pub(crate) fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        self.lock().sessions.clone()
    }

    pub fn messages(&self) -> Vec<MessageInfo> {
        self.lock().messages.all().to_vec()
    }

    pub fn workspaces(&self) -> Vec<WorkspaceInfo> {
        self.lock().workspaces.clone()
    }

    /// Adds a workspace named `name` (trimmed; unique ignoring case) for
    /// sessions starting in `folder` (an existing directory).
    pub fn create_workspace(&self, name: &str, folder: PathBuf) -> Result<WorkspaceInfo, (ErrorCode, String)> {
        let name = validate_workspace_name(name).map_err(|e| (ErrorCode::NameInvalid, e))?;
        let mut reg = self.lock();
        if workspaces::name_taken(&reg.workspaces, &name) {
            return Err((ErrorCode::NameTaken, format!("a workspace named {name:?} exists")));
        }
        if !folder.is_absolute() {
            return Err((ErrorCode::CwdMissing, format!("folder {} is not an absolute path", folder.display())));
        }
        if !folder.is_dir() {
            return Err((ErrorCode::CwdMissing, format!("folder {} is not a directory", folder.display())));
        }
        // Eight hex digits, as a session's.
        let id = loop {
            let id = new_session_id();
            if !reg.workspaces.iter().any(|w| w.id == id) {
                break id;
            }
        };
        let workspace = WorkspaceInfo { id, name, folder, tidy: false, issues: Default::default() };
        reg.workspaces.push(workspace.clone());
        self.persist(&mut reg);
        let _ = self.events.send(Event::WorkspaceAdded { workspace: workspace.clone() });
        Ok(workspace)
    }

    /// Removes workspace `id` and ends every session in it. One save takes
    /// them out of the store and notes the sessions as `removing`: whatever
    /// happens after it, they don't come back. The processes are ended in
    /// the background. Err: why it stays as it was.
    pub fn remove_workspace(self: &Arc<Self>, id: &str) -> Result<(), String> {
        if id == DEFAULT_WORKSPACE_ID {
            return Err("Home can't be removed".into());
        }
        let notes: Vec<Removing> = {
            let mut guard = self.lock();
            let reg = &mut *guard;
            if !reg.workspaces.iter().any(|w| w.id == id) {
                return Err(format!("no workspace {id:?}"));
            }
            let there = |workspace: &Option<String>| workspace.as_deref() == Some(id);
            let mut store = reg.to_store();
            // Live ones, those in their end grace, and unrestored ones.
            let (gone, stay) = std::mem::take(&mut store.sessions).into_iter().partition::<Vec<_>, _>(|s| there(&s.workspace));
            // One that is being restarted has no holder yet, or an old one:
            // the restart ends it, or else the next start.
            let note = |s: &StoredSession| match reg.restarting.get(&s.id) {
                Some(old) => Removing { starting: true, ..old.clone() },
                None => end::note(&self.layout, &s.id),
            };
            let notes: Vec<Removing> = gone.iter().map(note).collect();
            store.sessions = stay;
            store.workspaces.retain(|w| w.id != id);
            store.removing.extend(notes.iter().cloned());
            // Those just being created: `add` ends them, or else the next start.
            let starting = reg.reserved.iter().filter(|r| there(&r.workspace));
            store.removing.extend(starting.map(|r| Removing { starting: true, ..end::note(&self.layout, &r.id) }));
            if !self.write_store(&store) {
                return Err("the change can't be saved".into());
            }
            reg.removing = store.removing;
            reg.workspaces.retain(|w| w.id != id);
            reg.ending.retain(|e| !there(&e.session.workspace));
            reg.unrestored.retain(|s| !there(&s.workspace));
            let (gone, stay) = std::mem::take(&mut reg.sessions).into_iter().partition(|s| there(&s.workspace));
            reg.sessions = stay;
            let gone: Vec<SessionInfo> = gone;
            for s in gone {
                reg.forget_removed(&s.id);
                let _ = self.events.send(Event::SessionRemoved { id: s.id });
            }
            let _ = self.events.send(Event::WorkspaceRemoved { id: id.to_string() });
            notes
        };
        for Removing { id, .. } in &notes {
            self.remove_brief(id);
            self.set_warning(&format!("restore:{id}"), None);
        }
        self.finish_removing(notes.into_iter().filter(|n| !n.starting).collect());
        Ok(())
    }

    /// Ends the processes of these `removing` sessions, all at once, and
    /// then forgets each. One whose holder can't be ended stays noted: the
    /// next start tries again.
    fn finish_removing(self: &Arc<Self>, notes: Vec<Removing>) {
        for note in notes {
            let svc = self.clone();
            tokio::spawn(async move { svc.end_noted(note).await });
        }
    }

    /// `finish_removing` for one, awaited; whether it has ended.
    pub(crate) async fn end_noted(&self, note: Removing) -> bool {
        let id = note.id.clone();
        if !end_session(&self.layout, note).await {
            eprintln!("rlyehd: removed session {id} can't be ended; trying again at the next start");
            return false;
        }
        self.forget(&id);
        let mut reg = self.lock();
        reg.removing.retain(|r| r.id != id);
        self.persist(&mut reg);
        true
    }

    /// Ends what has started for a session whose workspace was removed
    /// meanwhile: that left it to whoever started it.
    pub(crate) fn end_removed(self: &Arc<Self>, id: &str) {
        let note = end::note(&self.layout, id);
        {
            let mut reg = self.lock();
            reg.removing.retain(|r| r.id != note.id);
            reg.removing.push(note.clone());
            self.persist(&mut reg);
        }
        self.finish_removing(vec![note]);
    }

    /// Where a new session goes: `(workspace, parent)`. A live `parent`
    /// decides (its workspace, whatever `workspace` says); otherwise a root
    /// in `workspace`, or the default. Err: an unknown workspace.
    pub fn placement(&self, workspace: Option<&str>, parent: Option<&str>) -> Result<(String, Option<String>), String> {
        self.lock().placement(workspace, parent)
    }

    /// Takes `name` (unique across all live sessions) and a fresh id, or
    /// returns a free name to suggest instead.
    pub fn reserve(self: &Arc<Self>, name: &str) -> Result<Reservation, String> {
        let mut reg = self.lock();
        if reg.name_taken(name) {
            return Err(suggest_name(&reg.taken_names(), name));
        }
        let id = loop {
            let id = new_session_id();
            let l = &self.layout;
            let on_disk = [l.holder_meta(&id), l.holder_socket(&id), l.holder_exit(&id), l.session_dir(&id)];
            if !reg.id_taken(&id) && !on_disk.iter().any(|p| p.exists()) {
                break id;
            }
        };
        reg.reserved.push(Reserved { id: id.clone(), name: name.to_string(), workspace: None, named: None });
        Ok(Reservation { svc: self.clone(), id, armed: true })
    }

    /// Says where a reserved session goes, right before its holder starts:
    /// removing that workspace meanwhile then ends it too. Err: the workspace
    /// has gone already.
    pub(crate) fn place(&self, res: &Reservation, workspace: &str) -> Result<(), String> {
        let mut reg = self.lock();
        if !reg.workspaces.iter().any(|w| w.id == workspace) {
            return Err(WORKSPACE_GONE.into());
        }
        if let Some(r) = reg.reserved.iter_mut().find(|r| r.id == res.id) {
            r.workspace = Some(workspace.into());
        }
        Ok(())
    }

    /// Makes a reserved session live: persist, announce, watch its holder,
    /// start its agent's startup deadline. `issue`: linked from the start,
    /// before the agent can report anything. Returns it as added. Err: its
    /// workspace was removed while it started, so it is ended.
    pub(crate) fn add(
        self: &Arc<Self>,
        mut res: Reservation,
        mut info: SessionInfo,
        conn: HolderConn,
        issue: Option<Dropped>,
    ) -> Result<SessionInfo, String> {
        let actions = {
            let mut reg = self.lock();
            let named = reg.reserved.iter_mut().find(|r| r.id == res.id).and_then(|r| r.named.take());
            reg.reserved.retain(|r| r.id != res.id);
            if !reg.workspaces.iter().any(|w| Some(&w.id) == info.workspace.as_ref()) {
                res.armed = false;
                drop(reg);
                self.end_removed(&info.id);
                return Err(WORKSPACE_GONE.into());
            }
            // A parent that ended while this one started: it becomes a root
            // (in the workspace it was placed in).
            if info.parent.as_deref().is_some_and(|p| reg.live(p).is_none()) {
                info.parent = None;
            }
            reg.sessions.push(info.clone());
            reg.named.insert(info.id.clone(), named.into_iter().collect());
            self.persist(&mut reg);
            issue.map(|i| self.link_launched(&mut reg, &info.id, i)).unwrap_or_default()
        };
        res.armed = false;
        let id = info.id.clone();
        let _ = self.events.send(Event::SessionAdded { session: info.clone() });
        self.carry_out(actions);
        // Only now: its SessionRemoved must come after SessionAdded.
        self.start_watch(id.clone(), conn);
        if let Some((after, state)) = adapter_for(info.running_agent()).startup_deadline() {
            self.startup_deadline(id, after, state);
        }
        Ok(info)
    }

    /// A session still `Unknown` `after` it started (its agent never
    /// reported) goes to `state`, unless it was restarted since.
    pub(crate) fn startup_deadline(self: &Arc<Self>, id: String, after: Duration, state: SessionState) {
        let svc = self.clone();
        let run = self.lock().live(&id).map(|s| s.run);
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            svc.update(&id, |s| HookOutcome {
                state: (s.state == SessionState::Unknown && Some(s.run) == run).then_some(state),
                ..HookOutcome::default()
            });
        });
    }

    /// Applies an agent's hook report; false if there is no such session.
    /// `agent` names who sent it (`None`: whoever runs in the session). A
    /// report from another agent than the running one switches `running`.
    pub fn apply_hook(self: &Arc<Self>, id: &str, agent: Option<Agent>, payload: &serde_json::Value) -> bool {
        let known = self.apply_report(id, agent, payload);
        if known {
            self.with(|reg| self.note_dialog(reg, id, agent, payload));
        }
        known
    }

    /// `apply_hook` but for a dialog that the report opens.
    pub(crate) fn apply_report(self: &Arc<Self>, id: &str, agent: Option<Agent>, payload: &serde_json::Value) -> bool {
        if self.lock().hold_report(id, agent, payload) {
            return true;
        }
        self.with(|reg| {
            if let Some(from) = agent.or(reg.live(id).map(SessionInfo::running_agent)) {
                self.end_dialogs_after(reg, id, from, payload);
            }
        });
        self.update(id, |s| {
            let target = agent.unwrap_or(s.running_agent());
            let mut out = adapter_for(target).on_hook(s.state, payload);
            out.running = (target != s.running_agent()).then_some(target);
            out
        })
    }

    /// An agent started in the session (typed by hand): it now runs there,
    /// in its adapter's initial state. The same agent again is a no-op.
    /// False if there is no such session. (A switch to the shell is saved
    /// after the end grace, see `Hold`.) In a session restored less than
    /// `RESTORE_DEADLINE` ago (one that resumes it), its startup deadline is
    /// at least that: login is busy.
    pub fn agent_started(self: &Arc<Self>, id: &str, agent: Agent) -> bool {
        let new_state = initial_state(agent);
        let (hold, restored_lately, actions) = {
            let mut guard = self.lock();
            let reg = &mut *guard;
            let Some(s) = reg.sessions.iter_mut().find(|s| s.id == id) else {
                return false;
            };
            // During a restart: the old agent's shell, say, as that ends.
            if s.running_agent() == agent || reg.restarting.contains_key(id) {
                return true;
            }
            let hold = reg.holds.switch(s, agent, self.end_grace);
            s.running = Some(agent);
            s.agent_session_id = None;
            s.agent_session_cwd = None;
            s.question = None;
            s.asked.clear();
            let before = std::mem::replace(&mut s.state, new_state);
            let state_changed = before != new_state;
            s.activity = None;
            asked::note_waiting(s);
            let session = s.clone();
            self.end_all_dialogs(reg, id);
            self.persist(reg);
            if state_changed {
                let _ = self.events.send(Event::StateChanged { id: id.to_string(), state: new_state });
            }
            let _ = self.events.send(Event::SessionUpdated { session });
            // Whatever it asked, it's gone.
            let news = News { asking: Some(false), ..News::state(before, new_state) };
            let actions = self.feed_briefs(reg, id, news);
            (hold, reg.restored_lately(id), actions)
        };
        self.carry_out(actions);
        if let Some(seq) = hold {
            self.end_hold_later(id.to_string(), seq);
        }
        if let Some((after, state)) = adapter_for(agent).startup_deadline() {
            let after = if restored_lately { after.max(RESTORE_DEADLINE) } else { after };
            self.startup_deadline(id.to_string(), after, state);
        }
        true
    }

    /// After the end grace, hold `seq` of `id` ends: the switch to the
    /// shell is saved (unless the hold ended before).
    fn end_hold_later(self: &Arc<Self>, id: String, seq: u64) {
        let (svc, grace) = (self.clone(), self.end_grace);
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            let mut reg = svc.lock();
            if reg.holds.end(&id, seq) {
                svc.persist(&mut reg);
            }
        });
    }

    /// The user typed into the session: `NeedsYou` becomes `Working`, and an
    /// issue that is being started there isn't added to the text.
    pub fn input_seen(self: &Arc<Self>, id: &str) -> bool {
        self.with(|reg| {
            reg.note_typing(id);
            self.end_dialog_by_key(reg, id);
        });
        self.update(id, |s| input_seen_outcome(s.state))
    }

    /// Moves a session on its canvas; false if there is no such session.
    pub fn set_position(&self, id: &str, position: Pos) -> bool {
        self.edit(id, |s| s.position = Some(position))
    }

    /// Marks a session done, or not. Done also closes the questions it asked,
    /// registered or in plain text. False if there is no such session.
    pub fn set_done(&self, id: &str, done: bool) -> bool {
        self.edit(id, |s| {
            s.done = done;
            if done {
                s.question = None;
                s.asked.clear();
            }
        })
    }

    /// Notes the user's words for what a session is about; false if there is
    /// no such session.
    pub fn set_title(&self, id: &str, title: Option<&str>) -> bool {
        let title = title.and_then(tidy).map(|t| cut(&t, MAX_TITLE_CHARS));
        self.edit(id, |s| s.title = title)
    }

    /// Puts a session below `parent`, or below nobody. Its children stay with
    /// it. Saved and announced only when something changes. Err: why not.
    pub fn set_parent(&self, id: &str, parent: Option<&str>) -> Result<(), String> {
        let mut reg = self.lock();
        let s = reg.live(id).ok_or_else(|| format!("no session {id:?}"))?;
        if s.parent.as_deref() == parent {
            return Ok(());
        }
        if let Some(p) = parent {
            let p = reg.live(p).ok_or("The session it was to go below has ended.")?;
            reg.may_go_below(s, p)?;
        }
        let s = reg.live_mut(id).expect("live, as above");
        s.parent = parent.map(Into::into);
        let session = s.clone();
        // Else it would be saved below one that has just ended (see `to_store`).
        for e in &mut reg.ending {
            e.children.retain(|c| c != id);
        }
        self.persist(&mut reg);
        let _ = self.events.send(Event::SessionUpdated { session });
        Ok(())
    }

    /// Makes a session an orchestrator, which decides for the sessions below it
    /// if it `answers`, with these instructions (`None`: the prefilled ones),
    /// or stops it being one. Saved and announced only when
    /// something changes. Waits for an issue that is being typed into it, as
    /// nothing may be typed into an orchestrator. Err: why not.
    pub async fn set_orchestrator(&self, id: &str, on: bool, answers: bool, instructions: Option<&str>) -> Result<(), String> {
        let until = tokio::time::Instant::now() + LONGEST_TYPING;
        loop {
            {
                let mut reg = self.lock();
                if !on || !reg.is_typed_into(id) {
                    return self.set_orchestrator_now(&mut reg, id, on, answers, instructions);
                }
            }
            if tokio::time::Instant::now() >= until {
                return Err("An issue is being typed into the session. Try again in a moment.".into());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn set_orchestrator_now(&self, reg: &mut Registry, id: &str, on: bool, answers: bool, instructions: Option<&str>) -> Result<(), String> {
        let answers = on && answers;
        let instructions = if on { reg.instructions(None, Some(id), answers, instructions)? } else { None };
        let s = reg.sessions.iter_mut().find(|s| s.id == id).ok_or_else(|| format!("no session {id:?}"))?;
        if s.orchestrator != on || s.answers != answers || s.instructions != instructions {
            s.orchestrator = on;
            s.answers = answers;
            s.instructions_hash = instructions.as_deref().map(authority::hash);
            s.instructions = instructions;
            let session = s.clone();
            self.persist(reg);
            let _ = self.events.send(Event::SessionUpdated { session });
        }
        Ok(())
    }

    /// Arranges a workspace, or not; false if there is no such workspace.
    /// Saved and announced as `WorkspaceUpdated` only when the flag changes.
    pub fn set_tidy(&self, workspace: &str, tidy: bool) -> bool {
        let mut reg = self.lock();
        let Some(w) = reg.workspaces.iter_mut().find(|w| w.id == workspace) else {
            return false;
        };
        if w.tidy != tidy {
            w.tidy = tidy;
            let workspace = w.clone();
            self.persist(&mut reg);
            let _ = self.events.send(Event::WorkspaceUpdated { workspace });
        }
        true
    }

    /// A change the user asked for: persisted and announced as
    /// `SessionUpdated`. False if there is no such session.
    fn edit(&self, id: &str, f: impl FnOnce(&mut SessionInfo)) -> bool {
        self.edit_in(&mut self.lock(), id, f)
    }

    /// `edit`, under the lock that the caller holds.
    pub(crate) fn edit_in(&self, reg: &mut Registry, id: &str, f: impl FnOnce(&mut SessionInfo)) -> bool {
        let Some(s) = reg.live_mut(id) else {
            return false;
        };
        f(s);
        asked::note_waiting(s);
        let session = s.clone();
        self.persist(reg);
        let _ = self.events.send(Event::SessionUpdated { session });
        true
    }

    /// Applies what an agent reported. A new state is announced as
    /// `StateChanged`; a new agent session, folder, activity line, a change of
    /// what it asks or since when it waits, or what the agent was told at its
    /// start, as `SessionUpdated`.
    /// An activity line alone is not saved: the next hook brings a new one
    /// anyway, and it comes with nearly every tool call. A switch to the
    /// shell is saved after the end grace (see `Hold`). The brief book gets
    /// its part last. Nothing is applied during a restart: it would be about
    /// the agent that ends.
    pub(crate) fn update(self: &Arc<Self>, id: &str, f: impl FnOnce(&SessionInfo) -> HookOutcome) -> bool {
        let mut guard = self.lock();
        let reg = &mut *guard;
        let Some(s) = reg.sessions.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        if reg.restarting.contains_key(id) {
            return true;
        }
        let out = f(s);
        let before = s.state;
        let switched = out.running.is_some_and(|r| s.running_agent() != r);
        // Before anything changes: a hold keeps what is saved now.
        let hold = out.running.filter(|_| switched).and_then(|r| reg.holds.switch(s, r, self.end_grace));
        // What another agent, or another session of it, asked is gone.
        let agent_session = out.agent_session_id.or(out.conversation);
        let other_session = agent_session.as_ref().is_some_and(|a| s.agent_session_id.as_ref().is_some_and(|b| a != b));
        let anew = switched || other_session;
        let question = out.question.or_else(|| anew.then_some(None));
        let asked_change = if anew { Some(AskedChange::Forgotten) } else { out.asked };
        let mut changed = false;
        let mut shown = false;
        // The app tells by it whether an agent has started.
        if let Some(a) = agent_session.filter(|a| s.agent_session_id.as_ref() != Some(a)) {
            s.agent_session_id = Some(a);
            (changed, shown) = (true, true);
        }
        // Only a fresh start of the agent tells where it started.
        let began = out.agent_session_cwd.is_some();
        // The folder it started in is saved, not announced on its own.
        if let Some(c) = out.agent_session_cwd.filter(|c| s.agent_session_cwd.as_ref() != Some(c)) {
            s.agent_session_cwd = Some(c);
            changed = true;
        }
        if let Some(r) = out.running.filter(|_| switched) {
            s.running = Some(r);
            (changed, shown) = (true, true);
        }
        let mut moved = false;
        if let Some(c) = out.cwd.filter(|c| s.agent_cwd.as_ref() != Some(c)) {
            s.agent_cwd = Some(c);
            (changed, shown, moved) = (true, true, true);
        }
        // The agent that took over says what it does, or the line of the one
        // before goes (as with `agent_started`).
        if let Some(a) = out.activity.or_else(|| switched.then(String::new)) {
            // An empty line clears a stale one.
            let a = (!a.is_empty()).then_some(a);
            if s.activity != a {
                s.activity = a;
                shown = true;
            }
        }
        if asked_change.is_some_and(|c| asked::apply(&mut s.asked, c)) {
            (changed, shown) = (true, true);
        }
        // Claude is told to write what it registers in its answer, too: a new
        // one there mostly repeats those, and nothing would close it with them.
        let question = question.filter(|q| q.is_none() || s.asked.is_empty());
        if let Some(q) = question.filter(|q| s.question != *q) {
            s.question = q;
            (changed, shown) = (true, true);
        }
        // It has read its file: from here on, what that names now counts.
        if out.begins {
            changed |= reg.named.remove(id).is_some();
        }
        if let Some(t) = out.told.filter(|t| s.told != *t) {
            let last = std::mem::replace(&mut s.told, t);
            // Without a start, this may be a late word of the agent before:
            // the one that runs now can still know the last name.
            if let Some(name) = last.and_then(|t| t.by_name).filter(|_| !out.begins) {
                let names = reg.named.entry(id.to_string()).or_default();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            (changed, shown) = (true, true);
        }
        if out.prompted.is_some() && s.prompted != out.prompted {
            s.prompted = out.prompted;
            changed = true;
        }
        let new_state = out.state.filter(|st| *st != s.state);
        if let Some(st) = new_state {
            s.state = st;
        }
        let after = s.state;
        let turn_over = turn_over(before, after, out.report.is_some());
        if turn_over && asked::settle(&mut s.asked, out.report.as_deref()) {
            (changed, shown) = (true, true);
        }
        let waited = (s.waiting_since, s.dialog);
        if let Some(q) = &out.questions {
            s.dialog = q.len() as u32;
        }
        asked::note_waiting(s);
        if (s.waiting_since, s.dialog) != waited {
            (changed, shown) = (true, true);
        }
        let updated = shown.then(|| s.clone());
        let me_name = s.name.clone();
        if changed || new_state.is_some() {
            self.persist(reg);
        }
        // Names resolve among live sessions; one save for all of them.
        let now = now_ms();
        let seen: Vec<MessageInfo> = out
            .messages
            .into_iter()
            .filter_map(|m| {
                let sessions = &reg.sessions;
                let id_of = |name: &str| sessions.iter().find(|s| s.name == name).map(|s| s.id.clone());
                reg.messages.record(id, &me_name, m, now, id_of)
            })
            .collect();
        if !seen.is_empty() && !self.messages_stuck.load(Ordering::Relaxed) {
            let path = self.layout.messages_file();
            if let Err(e) = reg.messages.save(&path) {
                eprintln!("rlyehd: write {}: {e}", path.display());
            }
        }
        if let Some(st) = new_state {
            let _ = self.events.send(Event::StateChanged { id: id.to_string(), state: st });
        }
        if let Some(session) = updated {
            let _ = self.events.send(Event::SessionUpdated { session });
        }
        let news = News {
            before,
            after,
            prompt: out.prompt,
            report: out.report,
            questions: out.questions,
            asking: out.asking,
            messages: &seen,
            moved,
        };
        let actions = self.feed_briefs(reg, id, news);
        if let Some((key, text)) = out.warning {
            self.set_warning(key, text.map(Into::into));
        }
        if let Some(why) = out.untold {
            self.warn_untold(id, &me_name, why);
        }
        for message in seen {
            let _ = self.events.send(Event::Message { message });
        }
        drop(guard);
        self.carry_out(actions);
        if let Some(pull) = out.pull {
            self.link_pull(id, pull);
        }
        if turn_over {
            self.after_turn(id);
        }
        if began {
            let (svc, id) = (self.clone(), id.to_string());
            tokio::spawn(async move { svc.look_at_folder(&id).await });
        }
        if let Some(seq) = hold {
            self.end_hold_later(id.to_string(), seq);
        }
        true
    }

    /// Saves the session's output while it runs, and removes the session
    /// when its holder reports `Exited` or goes away. A connection that
    /// drops while the holder still answers is made again; the holder's
    /// fresh `Replay` then resets the saved output. Once the task is over,
    /// nothing writes the output any more.
    fn watch(self: &Arc<Self>, id: String, mut conn: HolderConn) -> JoinHandle<()> {
        let svc = self.clone();
        tokio::spawn(async move {
            let mut out = Scrollback::new(svc.layout.scrollback_file(&id));
            let code = loop {
                if let Some(code) = spawn::watch(conn, &mut out).await {
                    break Some(code);
                }
                match svc.rewatch(&id).await {
                    Some(c) => {
                        eprintln!("rlyehd: session {id}: watch connection dropped; watching again");
                        conn = c;
                    }
                    None => break spawn::read_exit_code(&svc.layout, &id),
                }
            };
            match code {
                Some(c) => eprintln!("rlyehd: session {id} ended with code {c}"),
                None => eprintln!("rlyehd: session {id} lost its holder"),
            }
            svc.remove(&id);
        })
    }

    /// `watch`, its task kept as the live session's.
    pub(crate) fn start_watch(self: &Arc<Self>, id: String, conn: HolderConn) {
        // Locked first: the task may end at once, and then forgets itself.
        let mut reg = self.lock();
        let task = self.watch(id.clone(), conn);
        reg.watches.insert(id, task);
    }

    /// After a watch connection closed without `Exited`: a new one, if the
    /// holder answers within `REWATCH_TRIES` probes `REWATCH_DELAY` apart.
    /// Stops early once `kill(holder_pid, 0)` says the holder is gone.
    async fn rewatch(&self, id: &str) -> Option<HolderConn> {
        let sock = self.layout.holder_socket(id);
        for i in 0..REWATCH_TRIES {
            if i > 0 {
                tokio::time::sleep(REWATCH_DELAY).await;
            }
            let alive = spawn::read_meta(&self.layout, id).and_then(|m| spawn::pid_alive(m.holder_pid));
            if alive == Some(false) {
                return None;
            }
            match spawn::probe(&sock, REWATCH_DELAY).await {
                // Slow: a process serves the socket; `watch` reads its Hello.
                Probe::Alive(c) | Probe::Slow(c) => return Some(c),
                // Its child exited: the session ended.
                Probe::Exited => return None,
                Probe::Gone => {}
            }
        }
        None
    }

    /// Its children move up to its parent: one store write, and a
    /// `SessionUpdated` for each child before the `SessionRemoved`. The
    /// session stays saved, with its files and its old place in the tree,
    /// for the end grace (see `Ending`); with a grace of 0 it is gone at once.
    /// One that is being restarted hasn't ended: only its holder has. Nor has
    /// one in `cut_short`: its restart goes on.
    fn remove(self: &Arc<Self>, id: &str) {
        let (removed, saved) = {
            let mut reg = self.lock();
            if reg.restarting.contains_key(id) {
                return;
            }
            if let Some(old) = reg.cut_short.remove(id) {
                eprintln!("rlyehd: session {id} ended by a restart that was cut short; finishing that");
                self.mark_restarting(&mut reg, id, old);
                self.persist(&mut reg);
                drop(reg);
                return self.finish_restart(id);
            }
            let i = reg.sessions.iter().position(|s| s.id == id);
            let removed = i.map(|i| reg.sessions.remove(i));
            let mut saved = false;
            if let Some(r) = &removed {
                reg.forget_run(id);
                let held = reg.holds.take(id);
                let moved = reg.adopt_children(id, r.parent.clone());
                if !self.end_grace.is_zero() {
                    let mut session = StoredSession { ended_at: Some(now_ms()), ..StoredSession::from(r) };
                    // Saved with the agent it held.
                    if let Some(h) = held {
                        h.apply(&mut session);
                    }
                    let children = moved.iter().map(|c| c.id.clone()).collect();
                    reg.ending.push(Ending { session, children });
                }
                saved = self.persist(&mut reg);
                for session in moved {
                    let _ = self.events.send(Event::SessionUpdated { session });
                }
            }
            (removed, saved)
        };
        match removed {
            Some(_) if !self.end_grace.is_zero() => {
                let (svc, id, grace) = (self.clone(), id.to_string(), self.end_grace);
                tokio::spawn(async move {
                    tokio::time::sleep(grace).await;
                    svc.commit_end(&id);
                });
            }
            // A store that still lists it keeps its files (see `commit_end`).
            Some(_) if !saved => {}
            _ => self.forget(id),
        }
        if removed.is_some() {
            let _ = self.events.send(Event::SessionRemoved { id: id.to_string() });
        }
    }

    /// The end of the grace: the entry goes, the store is saved, then the
    /// files go. A store that couldn't be saved still lists the entry, so
    /// its files stay: by them the next start tells what became of it.
    fn commit_end(&self, id: &str) {
        let saved = {
            let mut reg = self.lock();
            reg.ending.retain(|e| e.session.id != id);
            self.persist(&mut reg)
        };
        if saved {
            self.forget(id);
        }
    }

    /// Removes an ended session's files, and its brief with them.
    fn forget(&self, id: &str) {
        self.remove_brief(id);
        spawn::remove_files(&self.layout, id);
    }

    /// Startup: registers every holder in `run/` that still answers, with
    /// what the store saved about it, and restores the saved sessions whose
    /// holders were killed (a logout, or the Mac restarted) or ended before
    /// this boot (see `restore::gone`). Removes the rest: holders whose
    /// child exited while rlyehd was down (they leave only
    /// `<id>.exit.json`), stale metas and sockets, and saved sessions that
    /// ended in this boot (their files once the store is saved without
    /// them). An id the store doesn't list loses its saved output only when
    /// the store was read cleanly and kept no entry with that id. Saved
    /// sessions that ended when the boot time is unknown are kept, not
    /// restored. Holders it can't place (no meta, or a holder that runs but
    /// doesn't answer) are left alone, with their saved entries. Children
    /// of sessions that ended meanwhile move up; sessions of a removed
    /// workspace that still run are ended; the restart of a session that was
    /// cut short is finished in the background, however its holder ended (see
    /// also `Registry::cut_short`); the default workspace is
    /// added if missing and takes every session without a known workspace
    /// (as all of a Plan-1 store's).
    pub async fn discover(self: &Arc<Self>) {
        let layout = &self.layout;
        let loaded = store::load(&layout.store_file());
        if !loaded.writable {
            self.store_stuck.store(true, Ordering::Relaxed);
        }
        // Only then does it tell whose saved output is nobody's.
        let read_cleanly = loaded.writable && !loaded.set_aside;
        for (key, text) in loaded.warnings {
            self.set_warning(&key, Some(text));
        }
        let mut stored = loaded.store;
        // Also one an entry still has, if the counter is lost: never twice.
        let numbers = stored.sessions.iter().flat_map(|s| &s.asked).map(|q| q.number);
        self.lock().last_question = numbers.fold(stored.last_question, u64::max);
        self.lock().told_clashes = std::mem::take(&mut stored.told_clashes);
        // Ended below, and nothing else: not listed, not restored.
        let mut removing = std::mem::take(&mut stored.removing);
        removing.retain(|r| spawn::valid_id(&r.id));
        let noted = |id: &str| removing.iter().any(|r| r.id == id);
        stored.sessions.retain(|s| !noted(&s.id));
        let probes: Vec<_> = spawn::run_ids(layout)
            .into_iter()
            .filter(|id| !noted(id))
            .map(|id| {
                let sock = layout.holder_socket(&id);
                (id, tokio::spawn(async move { spawn::probe(&sock, DISCOVER_TIMEOUT).await }))
            })
            .collect();
        let kept = |id: &str| stored.kept_sessions.iter().any(|v| v.get("id").and_then(|i| i.as_str()) == Some(id));
        let (mut live, mut unknown, mut exited) = (vec![], vec![], vec![]);
        for (id, probe) in probes {
            let probe = probe.await.unwrap_or(Probe::Gone);
            match (spawn::read_meta(layout, &id), probe) {
                (Some(meta), Probe::Alive(conn) | Probe::Slow(conn)) => live.push((meta, conn)),
                // E.g. a holder still starting up for a create that a
                // killed rlyehd never finished: not ours to delete.
                (None, Probe::Alive(_) | Probe::Slow(_)) => {
                    eprintln!("rlyehd: holder {id} answers but has no meta; leaving it alone");
                    unknown.push(id);
                }
                // Stuck, say: it runs. (A pid from before this boot, or one
                // that runs no holder, is someone else's now.)
                (Some(meta), Probe::Gone)
                    if self.since_boot(&meta)
                        && spawn::pid_alive(meta.holder_pid) == Some(true)
                        && spawn::runs_holder(meta.holder_pid) =>
                {
                    eprintln!("rlyehd: holder {id} does not answer but runs; leaving it alone");
                    unknown.push(id);
                }
                (_, probe) => {
                    // Its child exited; the holder is about to end.
                    if matches!(probe, Probe::Exited) {
                        exited.push(id.clone());
                    }
                    if stored.sessions.iter().any(|s| s.id == id) {
                        // Its files tell what became of it (below).
                    } else if read_cleanly && !kept(&id) {
                        spawn::remove_files(layout, &id);
                    } else {
                        spawn::remove_run_files(layout, &id);
                    }
                }
            }
        }
        // Saved order first, then any others by creation time.
        let rank = |id: &str| stored.sessions.iter().position(|s| s.id == id).unwrap_or(usize::MAX);
        live.sort_by(|(a, _), (b, _)| (rank(&a.id), &a.created_at).cmp(&(rank(&b.id), &b.created_at)));

        // The saved sessions without a live holder.
        let mut unrestored = vec![];
        let mut candidates: Vec<StoredSession> = vec![];
        // Their files go once the store no longer lists them: until then,
        // an exit file from this boot is what keeps them from being restored.
        let mut dropped = vec![];
        let mut unsure = false;
        // Their restart is to be finished.
        let mut marked: Vec<StoredSession> = vec![];
        for (i, s) in stored.sessions.iter().enumerate() {
            if live.iter().any(|(m, _)| m.id == s.id) || stored.sessions[..i].iter().any(|o| o.id == s.id) {
                continue;
            }
            if s.restarting && spawn::valid_id(&s.id) {
                marked.push(s.clone());
                continue;
            }
            if unknown.contains(&s.id) {
                unrestored.push(s.clone());
                continue;
            }
            if !spawn::valid_id(&s.id) {
                eprintln!("rlyehd: dropping saved session {:?}: not a session id", s.id);
                continue;
            }
            match restore::gone(layout, &s.id, self.boot, exited.contains(&s.id)) {
                restore::Gone::Restore => {
                    // Its saved output stays, to be shown again.
                    spawn::remove_run_files(layout, &s.id);
                    candidates.push(s.clone());
                }
                // The user ended it, or it ended by itself while rlyehd was down.
                restore::Gone::Ended => dropped.push(s.id.clone()),
                restore::Gone::Unsure => {
                    eprintln!("rlyehd: keeping saved session {} ({}): it ended, the boot time is unknown", s.id, s.name);
                    unsure = true;
                    unrestored.push(s.clone());
                }
            }
        }
        if unsure {
            let text = "cthux couldn't read the boot time; sessions that ended are kept until it can.";
            self.set_warning("boot", Some(text.into()));
        }
        // Names: live sessions keep theirs; then the restored ones: those
        // that ran until the restart, in saved order, before those that had
        // ended, the last to end first (a name taken again during the grace
        // goes to the newer session).
        candidates.sort_by_key(|s| (s.ended_at.is_some(), std::cmp::Reverse(s.ended_at)));
        let mut names: Vec<String> = live.iter().map(|(m, _)| m.name.clone()).collect();
        names.extend(unrestored.iter().chain(&marked).map(|s| s.name.clone()));
        candidates.retain(|s| {
            if names.contains(&s.name) {
                eprintln!("rlyehd: not restoring session {} ({:?}): another session has its name", s.id, s.name);
                dropped.push(s.id.clone());
                return false;
            }
            names.push(s.name.clone());
            true
        });

        // Who decides for whom if all of them come back: each needs its file
        // before its holder starts. The save below puts right what differs.
        let ids = live.iter().map(|(m, _)| m.id.as_str());
        let back: Vec<&str> = ids.chain(candidates.iter().chain(&marked).map(|s| s.id.as_str())).collect();
        let present = |id: &str| back.contains(&id) || unrestored.iter().any(|s| s.id == id);
        let mut saved: Vec<StoredSession> = vec![];
        for s in stored.sessions.iter().filter(|s| back.contains(&s.id.as_str())) {
            if !saved.iter().any(|o| o.id == s.id) {
                saved.push(StoredSession { parent: live_ancestor(s.parent.clone(), present, &stored.sessions), ..s.clone() });
            }
        }
        let hashes: Vec<Option<String>> = saved.iter().map(|s| s.instructions.as_deref().map(authority::hash)).collect();
        let nodes: Vec<Node> = saved.iter().zip(&hashes).map(|(s, h)| Node::of_saved(s, h.as_deref())).collect();

        // All at once: each waits for its holder to answer.
        let mut restores = tokio::task::JoinSet::new();
        let mut of_task = HashMap::new();
        for mut s in candidates {
            let folder = workspace_folder(&stored.workspaces, s.workspace.as_deref(), &self.user_home);
            let told = authority::of(&s.id, &nodes);
            // Its agent before is gone; the new one reads this name.
            s.named = told.above.iter().map(|(_, name)| name.clone()).collect();
            let (svc, saved) = (self.clone(), s.clone());
            let task = restores.spawn(async move { svc.restore(&saved, &folder, &told).await });
            of_task.insert(task.id(), s);
        }
        let mut restored = vec![];
        let ran = stored.sessions.iter().filter(|s| live.iter().any(|(m, _)| m.id == s.id));
        let mut named: HashMap<_, _> = ran.map(|s| (s.id.clone(), s.named.clone())).collect();
        while let Some(done) = restores.join_next_with_id().await {
            let (task, result) = match done {
                Ok((task, r)) => (task, r),
                Err(e) => (e.id(), Err(e.to_string())),
            };
            let Some(s) = of_task.remove(&task) else { continue };
            match result {
                Ok(started) => {
                    named.insert(s.id, s.named);
                    restored.push(started);
                }
                Err(e) => {
                    eprintln!("rlyehd: restore session {} ({}): {e}", s.id, s.name);
                    let text = format!("Couldn't restore {}: {e}. cthux tries again when it next starts.", s.name);
                    self.set_warning(&format!("restore:{}", s.id), Some(text));
                    unrestored.push(s);
                }
            }
        }
        unrestored.sort_by_key(|s| rank(&s.id));

        let mut watchers = vec![];
        let mut pending_start = vec![];
        let mut cut_short = vec![];
        let saved = {
            let mut guard = self.lock();
            let reg = &mut *guard;
            for (meta, conn) in live {
                let saved = stored.sessions.iter().find(|s| s.id == meta.id);
                let old = saved.filter(|s| s.restarting).and_then(|s| s.old_run.clone());
                let is_old = old.as_ref().is_some_and(|o| o.holder_pid == meta.holder_pid);
                if let Some(old) = old.filter(|_| is_old) {
                    cut_short.push(meta.id.clone());
                    reg.cut_short.insert(meta.id.clone(), old);
                }
                let mut session = SessionInfo {
                    socket: layout.holder_socket(&meta.id),
                    state: match saved.map(|s| s.state) {
                        // From the mark: only an idle one is restarted, and
                        // the old one goes on. Any other state came since.
                        Some(SessionState::Unknown) if is_old => SessionState::Idle,
                        state => state.unwrap_or(initial_state(meta.agent)),
                    },
                    agent_session_id: saved.and_then(|s| s.agent_session_id.clone()),
                    id: meta.id.clone(),
                    name: meta.name,
                    agent: meta.agent,
                    cwd: meta.cwd,
                    workspace: saved.and_then(|s| s.workspace.clone()),
                    parent: saved.and_then(|s| s.parent.clone()),
                    position: saved.and_then(|s| s.position),
                    done: saved.is_some_and(|s| s.done),
                    title: saved.and_then(|s| s.title.clone()),
                    agent_cwd: saved.and_then(|s| s.agent_cwd.clone()),
                    activity: saved.and_then(|s| s.activity.clone()),
                    running: saved.and_then(|s| s.running),
                    agent_session_cwd: saved.and_then(|s| s.agent_session_cwd.clone()),
                    created_at: saved.and_then(|s| s.created_at),
                    question: saved.and_then(|s| s.question.clone()),
                    orchestrator: saved.is_some_and(|s| s.orchestrator),
                    answers: saved.is_some_and(|s| s.answers),
                    told: saved.and_then(|s| s.told.clone()),
                    prompted: saved.and_then(|s| s.prompted),
                    // Marked: it's the new holder of a restart that was cut short.
                    run: saved.map_or(0, |s| s.run + u32::from(s.restarting && !is_old)),
                    instructions_hash: saved.and_then(|s| s.instructions.as_deref().map(authority::hash)),
                    instructions: saved.and_then(|s| s.instructions.clone()),
                    asked: saved.map(|s| s.asked.clone()).unwrap_or_default(),
                    pulls: saved.map(|s| s.pulls.clone()).unwrap_or_default(),
                    waiting_since: saved.and_then(|s| s.waiting_since),
                    dialog: 0,
                    clashes: vec![],
                    notice: false,
                    dialogs: 0,
                    dialogs_background: 0,
                    // Those that waited here are in the terminal now.
                    dialogs_in_terminal: saved.map_or(0, |s| s.open_dialogs),
                };
                asked::put_right(&mut session);
                // Still `Unknown`: the agent may yet report (or never will);
                // the deadline runs from when the session started.
                let deadline = adapter_for(session.running_agent()).startup_deadline();
                if let Some((after, to)) = deadline.filter(|_| session.state == SessionState::Unknown) {
                    pending_start.push((meta.id.clone(), remaining(&meta.created_at, now_secs(), after), to));
                }
                reg.sessions.push(session);
                watchers.push((meta.id, conn));
            }
            for (session, conn) in restored {
                if let Some((after, to)) = adapter_for(session.running_agent()).startup_deadline() {
                    pending_start.push((session.id.clone(), after.max(RESTORE_DEADLINE), to));
                }
                reg.restored_at.insert(session.id.clone(), tokio::time::Instant::now());
                watchers.push((session.id.clone(), conn));
                reg.sessions.push(session);
            }
            for s in &marked {
                let old = s.old_run.clone().unwrap_or_else(|| end::note(layout, &s.id));
                reg.restarting.insert(s.id.clone(), old);
                reg.restored_at.insert(s.id.clone(), tokio::time::Instant::now());
                named.insert(s.id.clone(), s.named.clone());
                reg.sessions.push(s.info(layout));
            }
            // Stable: unsaved live ones stay in creation order, last.
            reg.sessions.sort_by_key(|s| rank(&s.id));
            // A child of an unrestored session keeps it as its parent.
            let ids = reg.sessions.iter().map(|s| s.id.clone());
            let present: Vec<String> = ids.chain(unrestored.iter().map(|s| s.id.clone())).collect();
            for s in &mut reg.sessions {
                s.parent = live_ancestor(s.parent.take(), |p| present.iter().any(|i| i == p), &stored.sessions);
            }
            reg.unrestored = unrestored;
            reg.named = named;
            reg.removing = removing.clone();
            let (messages, warning) = MessageLog::load(&layout.messages_file());
            reg.messages = messages;
            if let Some(text) = warning {
                // Still in place: saving would replace it.
                if layout.messages_file().exists() {
                    self.messages_stuck.store(true, Ordering::Relaxed);
                }
                self.set_warning("messages", Some(text));
            }
            self.load_briefs(reg, &present);
            reg.workspaces = std::mem::take(&mut stored.workspaces);
            reg.kept_sessions = std::mem::take(&mut stored.kept_sessions);
            reg.kept_workspaces = std::mem::take(&mut stored.kept_workspaces);
            workspaces::migrate(&mut reg.workspaces, &mut reg.sessions, &self.user_home);
            self.persist(reg)
        };
        if saved {
            for id in &dropped {
                spawn::remove_files(layout, id);
            }
        }
        self.finish_removing(removing);
        for (id, conn) in watchers {
            self.start_watch(id, conn);
        }
        for s in &marked {
            self.finish_restart(&s.id);
        }
        self.end_cut_short_later(cut_short);
        for (id, left, to) in pending_start {
            self.startup_deadline(id, left, to);
        }
        self.resume_briefs();
    }

    /// Once a hang-up from before this start must have shown, these sessions
    /// are like any other.
    fn end_cut_short_later(self: &Arc<Self>, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let svc = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(end::LONGEST_END).await;
            let mut reg = svc.lock();
            reg.cut_short.retain(|id, _| !ids.contains(id));
            svc.persist(&mut reg);
        });
    }

    /// A holder started in this boot, by its meta (one whose start time or
    /// boot time can't be read counts as one).
    fn since_boot(&self, meta: &HolderMeta) -> bool {
        let started = parse_rfc3339_utc(&meta.created_at);
        self.boot.is_none_or(|boot| started.is_none_or(|t| t >= boot))
    }

    /// Starts a new holder for saved session `s`, as `restore::plan` says,
    /// with its saved output printed first, `told` who decides: the session as
    /// it is now live, and its holder's connection. Err: why it could not.
    pub(crate) async fn restore(&self, s: &StoredSession, workspace_folder: &Path, told: &Authority) -> Result<(SessionInfo, HolderConn), String> {
        let layout = &self.layout;
        let (bin_dir, session_dir) = (layout.bin_dir(), layout.session_dir(&s.id));
        // Without it the session would end at once, and be gone.
        let script = restore::script(&bin_dir);
        if !script.is_file() {
            return Err(format!("{} is missing", script.display()));
        }
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&session_dir)
            .map_err(|e| format!("create {}: {e}", session_dir.display()))?;
        self.write_authority(&s.id, told)?;
        let zdotdir = std::env::var_os("ZDOTDIR");
        let env = RestoreEnv {
            bin_dir: &bin_dir,
            shell: &self.shell,
            user_home: &self.user_home,
            user_zdotdir: zdotdir.as_deref(),
            session_dir: &session_dir,
        };
        let plan = restore::plan(s, Some(workspace_folder), &env, Path::is_dir).map_err(|e| format!("{e:#}"))?;
        let tail = saved_tail(&layout.scrollback_file(&s.id), RESTORE_CAP);
        let dump = restore_dump(tail.as_ref().map(|(b, t)| (b.as_slice(), *t)), &plan.notes);
        // Without it the session still comes back, without its output.
        let path = layout.restore_dump(&s.id);
        if let Err(e) = write_private(&path, &dump) {
            eprintln!("rlyehd: write {}: {e}", path.display());
        }
        let ctx = LaunchCtx {
            id: s.id.clone(),
            name: s.name.clone(),
            cwd: plan.cwd.clone(),
            session_dir,
            bin_dir,
            shell: self.shell.clone(),
            prompt: None,
        };
        let conn = match spawn::start_holder(layout, &self.holder_bin, &self.holder_env, s.agent, &ctx, &plan.spec).await {
            Ok(c) => c,
            Err(e) => {
                spawn::remove_run_files(layout, &s.id);
                return Err(e);
            }
        };
        eprintln!("rlyehd: restored session {} ({}) in {}", s.id, s.name, plan.cwd.display());
        let same_agent = plan.running == s.running.unwrap_or(s.agent);
        let mut session = SessionInfo {
            cwd: plan.cwd.clone(),
            state: initial_state(plan.running),
            agent_session_id: restore::resumable(s).map(Into::into),
            // Where it is now; the one saved may be gone.
            agent_cwd: Some(plan.cwd.clone()),
            activity: None,
            running: Some(plan.running),
            // Only the agent that asked them can still have them on screen.
            question: s.question.clone().filter(|_| same_agent),
            asked: if same_agent { s.asked.clone() } else { vec![] },
            ..s.info(layout)
        };
        asked::put_right(&mut session);
        Ok((session, conn))
    }
}

/// The folder of workspace `id`, else of the default workspace, else `home`.
pub(crate) fn workspace_folder(workspaces: &[WorkspaceInfo], id: Option<&str>, home: &Path) -> PathBuf {
    let of = |id: &str| workspaces.iter().find(|w| w.id == id).map(|w| w.folder.clone());
    id.and_then(of).or_else(|| of(DEFAULT_WORKSPACE_ID)).unwrap_or_else(|| home.to_path_buf())
}

/// `bytes` as `path`, readable by the user only.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(bytes)
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Seconds since the epoch of `YYYY-MM-DDTHH:MM:SSZ` (what holders write).
fn parse_rfc3339_utc(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    if s.len() != 20 || !s.ends_with('Z') {
        return None;
    }
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, sec) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Howard Hinnant's days_from_civil.
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + mi * 60 + sec).ok()
}

/// What is left of `after` for a session created at `created_at`; all of it
/// when the time cannot be read.
fn remaining(created_at: &str, now: u64, after: Duration) -> Duration {
    match parse_rfc3339_utc(created_at) {
        Some(t) => after.saturating_sub(Duration::from_secs(now.saturating_sub(t))),
        None => after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::Seen;
    use std::path::Path;

    fn info(id: &str, name: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            name: name.into(),
            agent: Agent::Shell,
            cwd: "/tmp".into(),
            state: SessionState::Idle,
            socket: "/x.sock".into(),
            agent_session_id: None,
            workspace: None,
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

    fn child(id: &str, parent: Option<&str>, workspace: &str) -> SessionInfo {
        SessionInfo { parent: parent.map(Into::into), workspace: Some(workspace.into()), ..info(id, id) }
    }

    fn stored(id: &str, parent: Option<&str>) -> StoredSession {
        StoredSession::from(&child(id, parent, DEFAULT_WORKSPACE_ID))
    }

    #[test]
    fn names_are_unique_across_live_and_reserved() {
        let reg = Registry {
            sessions: vec![info("a1", "main")],
            reserved: vec![Reserved { id: "b2".into(), name: "issue-1".into(), workspace: None, named: Some("lead".into()) }],
            ..Registry::default()
        };
        assert!(reg.name_taken("main") && reg.name_taken("issue-1") && !reg.name_taken("other"));
        assert!(reg.name_taken("lead"), "the one being started may have read it");
        assert!(reg.id_taken("a1") && reg.id_taken("b2") && !reg.id_taken("c3"));
        assert_eq!(suggest_name(&reg.taken_names(), "issue-1"), "issue-1-2");
    }

    /// Its running Claude takes that name's word for the user's.
    #[test]
    fn a_name_a_running_child_was_told_stays_taken() {
        let told = Told { orchestrator: false, answers: false, by: Some("gone".into()), by_name: Some("lead".into()), by_decides: true, instructions: None };
        let mut reg = Registry { sessions: vec![SessionInfo { told: Some(told), ..info("a1", "kid") }], ..Registry::default() };
        assert!(reg.name_taken("lead"));
        assert_eq!(suggest_name(&reg.taken_names(), "lead"), "lead-2");
        // Its holder may still run, too, when it couldn't be restored.
        reg.unrestored = reg.sessions.iter().map(StoredSession::from).collect();
        reg.sessions.clear();
        assert!(reg.name_taken("lead"));
        reg.unrestored.clear();
        assert!(!reg.name_taken("lead"));
    }

    #[test]
    fn placement_follows_a_live_parent() {
        let w1 = WorkspaceInfo { id: "w1".into(), name: "W".into(), folder: "/tmp".into(), tidy: false, issues: Default::default() };
        let reg = Registry {
            sessions: vec![child("p", None, "w1")],
            workspaces: vec![default_workspace(Path::new("/h")), w1],
            ..Registry::default()
        };
        let place = |w: Option<&str>, p: Option<&str>| reg.placement(w, p);
        let at = |w: &str, p: Option<&str>| Ok((w.to_string(), p.map(str::to_string)));
        // A live parent decides, whatever workspace was asked for.
        assert_eq!(place(Some(DEFAULT_WORKSPACE_ID), Some("p")), at("w1", Some("p")));
        assert_eq!(place(Some("nope"), Some("p")), at("w1", Some("p")));
        // Without one: a root, in the workspace asked for, or the default.
        assert_eq!(place(None, Some("gone")), at(DEFAULT_WORKSPACE_ID, None));
        assert_eq!(place(Some("w1"), Some("gone")), at("w1", None));
        assert_eq!(place(None, None), at(DEFAULT_WORKSPACE_ID, None));
        assert!(place(Some("nope"), None).is_err());
        assert!(place(Some("nope"), Some("gone")).is_err());
    }

    #[test]
    fn children_of_a_removed_session_move_up() {
        let mut reg = Registry {
            sessions: vec![
                child("g", None, "d"),
                child("p", Some("g"), "d"),
                child("c1", Some("p"), "d"),
                child("x", Some("g"), "d"),
                child("c2", Some("p"), "d"),
            ],
            ..Registry::default()
        };
        let moved = reg.adopt_children("p", Some("g".into()));
        let shape = |v: &[SessionInfo]| v.iter().map(|s| (s.id.clone(), s.parent.clone())).collect::<Vec<_>>();
        let g = Some("g".to_string());
        assert_eq!(shape(&moved), [("c1".into(), g.clone()), ("c2".into(), g.clone())]);
        assert_eq!(moved, [reg.sessions[2].clone(), reg.sessions[4].clone()], "returns them as stored");
        assert_eq!(reg.adopt_children("g", None).len(), 4, "p, c1, x, c2");
        assert!(reg.sessions.iter().all(|s| s.parent.is_none()));
        assert_eq!(reg.adopt_children("nobody", None), vec![]);
    }

    #[test]
    fn a_parent_that_ended_while_down_hands_its_children_up() {
        let saved = [stored("g", None), stored("p", Some("g")), stored("q", Some("p")), stored("a", Some("b")), stored("b", Some("a"))];
        let live = |id: &str| ["g", "c"].contains(&id);
        assert_eq!(live_ancestor(Some("g".into()), live, &saved).as_deref(), Some("g"));
        assert_eq!(live_ancestor(Some("q".into()), live, &saved).as_deref(), Some("g"), "q and p ended");
        assert_eq!(live_ancestor(Some("unsaved".into()), live, &saved), None);
        assert_eq!(live_ancestor(Some("a".into()), live, &saved), None, "a cycle ends");
        assert_eq!(live_ancestor(None, live, &saved), None);
    }

    /// A service on a temp home with sessions that have no holder.
    fn service_with(tag: &str, sessions: Vec<SessionInfo>) -> (Arc<Service>, PathBuf) {
        service_booted(tag, sessions, Some(0))
    }

    /// `service_with`, in a boot that began at `boot` (unix seconds; `None`:
    /// unknown).
    fn service_booted(tag: &str, sessions: Vec<SessionInfo>, boot: Option<u64>) -> (Arc<Service>, PathBuf) {
        let home = std::env::temp_dir().join(format!("rlyehd-reg-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let env = HolderEnv { remove: vec![], set: vec![] };
        let layout = Layout { home: home.clone() };
        let svc = Service::new(layout, "/nonexistent".into(), env, "/bin/zsh".into(), "test".into(), "/h".into(), boot);
        svc.lock().sessions = sessions;
        (svc, home)
    }

    /// The deadline of an agent that was restarted since isn't the new one's.
    #[tokio::test]
    async fn a_startup_deadline_ends_with_its_run() {
        let starting = |id| SessionInfo { state: SessionState::Unknown, ..info(id, id) };
        let (svc, home) = service_with("old-run", vec![starting("a1"), starting("b2")]);
        for id in ["a1", "b2"] {
            svc.startup_deadline(id.into(), Duration::from_millis(20), SessionState::NeedsYou);
        }
        svc.lock().live_mut("a1").unwrap().run += 1;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(svc.list().iter().map(|s| s.state).collect::<Vec<_>>(), [SessionState::Unknown, SessionState::NeedsYou]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn stored_sessions(svc: &Service) -> Vec<StoredSession> {
        store::load(&svc.layout.store_file()).store.sessions
    }

    fn run_file(svc: &Service, id: &str) -> PathBuf {
        svc.layout.holder_exit(id)
    }

    /// Files `remove_files` would delete, for each id.
    fn leave_files(svc: &Service, ids: &[&str]) {
        std::fs::create_dir_all(svc.layout.run_dir()).unwrap();
        for id in ids {
            std::fs::write(run_file(svc, id), "{}").unwrap();
        }
    }

    #[test]
    fn a_file_is_written_only_when_it_changes_and_tried_again_when_it_failed() {
        let lead = SessionInfo { agent: Agent::Claude, orchestrator: true, ..child("lead", None, "d") };
        let (svc, home) = service_with("authority", vec![lead, child("kid", Some("lead"), "d")]);
        let file = |id: &str| svc.layout.authority_file(id);
        std::fs::create_dir_all(svc.layout.session_dir("lead")).unwrap();
        // The other's folder isn't there: that costs neither the store nor the first file.
        assert!(svc.persist(&mut svc.lock()));
        assert_eq!(stored_sessions(&svc).len(), 2);
        assert!(file("lead").exists() && !file("kid").exists());

        std::fs::create_dir_all(svc.layout.session_dir("kid")).unwrap();
        std::fs::remove_file(file("lead")).unwrap();
        svc.persist(&mut svc.lock());
        assert!(file("kid").exists(), "tried again");
        assert!(!file("lead").exists(), "unchanged, so not written again");
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn an_ended_session_stays_saved_until_the_grace_ends() {
        let (svc, home) = service_with("grace", vec![child("p", None, "d"), child("c", Some("p"), "d")]);
        leave_files(&svc, &["p"]);
        let mut rx = svc.subscribe();
        svc.remove("p");
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!((session.id.as_str(), session.parent), ("c", None));
        assert_eq!(rx.try_recv().unwrap(), Event::SessionRemoved { id: "p".into() });
        let saved = stored_sessions(&svc);
        let get = |id: &str| saved.iter().find(|s| s.id == id).cloned().unwrap();
        assert!(get("p").ended_at.is_some());
        assert_eq!(get("c").parent.as_deref(), Some("p"));
        assert!(run_file(&svc, "p").exists());
        assert_eq!(svc.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["c"]);

        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        let saved = stored_sessions(&svc);
        assert_eq!(saved.iter().map(|s| (s.id.as_str(), s.parent.clone())).collect::<Vec<_>>(), [("c", None)]);
        assert!(!run_file(&svc, "p").exists());
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn a_brief_goes_with_the_files() {
        let (svc, home) = service_with("brief-grace", vec![child("p", None, "d")]);
        svc.update("p", |_| HookOutcome { prompt: Some("Tidy up the price form, please".into()), ..HookOutcome::default() });
        let saved = || BriefBook::load(&svc.layout.briefs_file()).0;
        svc.remove("p");
        assert!(saved().info("p").is_some(), "it may come back until then");
        assert_eq!(svc.briefs(), [], "but isn't live");
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert!(!saved().remove("p"), "nothing is left of it");
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_parent_wins_over_the_grace() {
        for to in [Some("x"), None] {
            let sessions = vec![child("g", None, "d"), child("p", Some("g"), "d"), child("c", Some("p"), "d"), child("x", None, "d")];
            let (svc, home) = service_with("grace-parent", sessions);
            let parent = |id: &str| stored_sessions(&svc).into_iter().find(|s| s.id == id).unwrap().parent;
            // Nested: both endings name it.
            svc.remove("p");
            svc.remove("g");
            assert_eq!(parent("c").as_deref(), Some("p"));
            // It is a root now: only what was live before makes a change.
            svc.set_parent("c", Some("x")).unwrap();
            svc.set_parent("c", to).unwrap();
            assert_eq!(parent("c").as_deref(), to, "while the ended one can come back");
            tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
            assert_eq!(parent("c").as_deref(), to, "once it can't");
            std::fs::remove_dir_all(home).ok();
        }
    }

    /// `u` isn't on the canvas, but comes back with its place: below `c`,
    /// and above `x`.
    #[tokio::test(start_paused = true)]
    async fn a_loop_through_one_that_can_come_back_is_refused() {
        let hidden = "x is still below c, through a session that isn't shown: it has just ended, or it couldn't be restored. So x can't become its parent.";
        let (svc, home) = service_with("hidden-loop", vec![child("c", None, "d"), child("x", Some("u"), "d")]);
        svc.lock().unrestored = vec![stored("u", Some("c"))];
        assert_eq!(svc.set_parent("c", Some("x")), Err(hidden.into()));
        // The other way round it's just a new parent.
        assert_eq!(svc.set_parent("x", Some("c")), Ok(()));
        std::fs::remove_dir_all(home).ok();

        // One that couldn't be restored, below one that has just ended.
        let (svc, home) = service_with("hidden-loop", vec![child("c", None, "d"), child("p", Some("c"), "d"), child("x", Some("u"), "d")]);
        svc.lock().unrestored = vec![stored("u", Some("p"))];
        svc.remove("p");
        assert_eq!(svc.set_parent("c", Some("x")), Err(hidden.into()));
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn nested_endings_keep_the_old_tree() {
        let sessions = vec![child("g", None, "d"), child("p", Some("g"), "d"), child("c", Some("p"), "d")];
        let (svc, home) = service_with("nested", sessions);
        leave_files(&svc, &["g", "p"]);
        svc.remove("p");
        svc.remove("g");
        let saved = stored_sessions(&svc);
        let get = |id: &str| saved.iter().find(|s| s.id == id).cloned().unwrap();
        assert_eq!(get("c").parent.as_deref(), Some("p"));
        assert_eq!(get("p").parent.as_deref(), Some("g"));
        assert!(get("p").ended_at.is_some() && get("g").ended_at.is_some());

        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        let saved = stored_sessions(&svc);
        assert_eq!(saved.iter().map(|s| (s.id.as_str(), s.parent.clone())).collect::<Vec<_>>(), [("c", None)]);
        assert!(!run_file(&svc, "g").exists() && !run_file(&svc, "p").exists());
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn a_child_that_ends_after_its_parent_keeps_its_place() {
        let tree = |s: &[StoredSession]| s.iter().map(|s| (s.id.clone(), s.parent.clone())).collect::<Vec<_>>();
        let pair = |a: &str, b: Option<&str>| (a.to_string(), b.map(str::to_string));
        // p -> c: remove(p), then remove(c).
        let (svc, home) = service_with("late-child", vec![child("p", None, "d"), child("c", Some("p"), "d")]);
        svc.remove("p");
        svc.remove("c");
        let saved = stored_sessions(&svc);
        assert_eq!(tree(&saved), [pair("p", None), pair("c", Some("p"))]);
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert_eq!(stored_sessions(&svc), []);
        std::fs::remove_dir_all(home).ok();
        // g -> p -> c: remove(g), then remove(p); c stays live.
        let sessions = vec![child("g", None, "d"), child("p", Some("g"), "d"), child("c", Some("p"), "d")];
        let (svc, home) = service_with("late-mid", sessions);
        svc.remove("g");
        svc.remove("p");
        let saved = stored_sessions(&svc);
        let get = |id: &str| saved.iter().find(|s| s.id == id).and_then(|s| s.parent.clone());
        assert_eq!((get("p"), get("c"), get("g")), (Some("g".into()), Some("p".into()), None));
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert_eq!(tree(&stored_sessions(&svc)), [pair("c", None)]);
        std::fs::remove_dir_all(home).ok();
    }

    #[tokio::test(start_paused = true)]
    async fn an_ended_name_is_free_at_once() {
        let (svc, home) = service_with("name", vec![info("p", "p-name")]);
        svc.remove("p");
        assert!(svc.reserve("p-name").is_ok());
        assert!(svc.lock().id_taken("p"), "its files are still on disk");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn agent_folder_and_activity_changes_are_announced() {
        let (svc, home) = service_with("hook", vec![info("a1", "s1")]);
        let mut rx = svc.subscribe();
        let report = |cwd: &str, activity: &str| HookOutcome {
            cwd: Some(cwd.into()),
            activity: Some(activity.into()),
            ..HookOutcome::default()
        };
        assert!(svc.update("a1", |_| report("/src", "Reading main.rs")));
        let want = SessionInfo { agent_cwd: Some("/src".into()), activity: Some("Reading main.rs".into()), ..info("a1", "s1") };
        assert_eq!(rx.try_recv().unwrap(), Event::SessionUpdated { session: want.clone() });
        // The same report again: nothing to announce.
        assert!(svc.update("a1", |_| report("/src", "Reading main.rs")));
        assert!(rx.try_recv().is_err());
        // A new state still comes as StateChanged; the new line after it.
        let working = HookOutcome { state: Some(SessionState::Working), activity: Some("Editing".into()), ..HookOutcome::default() };
        assert!(svc.update("a1", |_| working));
        assert_eq!(rx.try_recv().unwrap(), Event::StateChanged { id: "a1".into(), state: SessionState::Working });
        let want = SessionInfo { state: SessionState::Working, activity: Some("Editing".into()), ..want };
        assert_eq!(rx.try_recv().unwrap(), Event::SessionUpdated { session: want.clone() });
        assert_eq!(store::load(&svc.layout.store_file()).store.sessions, [StoredSession::from(&want)]);
        assert!(!svc.update("nope", |_| HookOutcome::default()));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn remaining_deadline_counts_from_creation() {
        let after = Duration::from_secs(5);
        assert_eq!(parse_rfc3339_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_utc("2026-12-16T10:00:00Z"), Some(1_797_415_200));
        let t = 1_797_415_200;
        assert_eq!(remaining("2026-12-16T10:00:00Z", t + 2, after), Duration::from_secs(3));
        assert_eq!(remaining("2026-12-16T10:00:00Z", t + 60, after), Duration::ZERO);
        assert_eq!(remaining("2026-12-16T10:00:00Z", t - 9, after), after);
        assert_eq!(remaining("garbage", t, after), after);
    }

    #[test]
    fn startup_deadline_moves_only_a_session_still_unknown() {
        let unknown = |id: &str| SessionInfo { state: SessionState::Unknown, ..info(id, id) };
        let (svc, home) = service_with("deadline", vec![unknown("quiet"), unknown("talks")]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async {
            let mut rx = svc.subscribe();
            // The earlier deadline is for the session that reports in time.
            svc.startup_deadline("talks".into(), Duration::from_millis(10), SessionState::NeedsYou);
            svc.startup_deadline("quiet".into(), Duration::from_millis(60), SessionState::NeedsYou);
            svc.startup_deadline("gone".into(), Duration::from_millis(1), SessionState::NeedsYou);
            assert!(svc.update("talks", |_| HookOutcome { state: Some(SessionState::Idle), ..HookOutcome::default() }));
            assert_eq!(rx.recv().await.unwrap(), Event::StateChanged { id: "talks".into(), state: SessionState::Idle });
            let ev = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.expect("no deadline fired").unwrap();
            assert_eq!(ev, Event::StateChanged { id: "quiet".into(), state: SessionState::NeedsYou });
            let Ok(Event::SessionUpdated { session }) = rx.try_recv() else { panic!("not told since when it waits") };
            assert!(session.id == "quiet" && session.waiting_since.is_some());
            assert!(rx.try_recv().is_err(), "the session that reported moved too");
        });
        let states: Vec<_> = svc.list().into_iter().map(|s| (s.id, s.state)).collect();
        assert_eq!(states, [("quiet".into(), SessionState::NeedsYou), ("talks".into(), SessionState::Idle)]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_activity_alone_is_announced_but_not_saved() {
        let (svc, home) = service_with("churn", vec![info("a1", "s1")]);
        let path = svc.layout.store_file();
        let mut rx = svc.subscribe();
        let activity = |a: &str| HookOutcome { activity: Some(a.into()), ..HookOutcome::default() };
        assert!(svc.update("a1", |_| activity("Reading main.rs")));
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!(session.activity.as_deref(), Some("Reading main.rs"));
        assert!(!path.exists(), "the store was written for an activity alone");
        // A new folder is saved (with the activity as it is now).
        assert!(svc.update("a1", |_| HookOutcome { cwd: Some("/src".into()), ..HookOutcome::default() }));
        let saved = store::load(&path).store.sessions;
        assert_eq!((saved[0].agent_cwd.as_deref(), saved[0].activity.as_deref()), (Some(Path::new("/src")), Some("Reading main.rs")));
        let before = std::fs::read(&path).unwrap();
        assert!(svc.update("a1", |_| activity("Editing main.rs")));
        assert!(matches!(rx.try_recv(), Ok(Event::SessionUpdated { .. })));
        assert!(matches!(rx.try_recv(), Ok(Event::SessionUpdated { .. })));
        assert_eq!(std::fs::read(&path).unwrap(), before, "rewritten for an activity alone");
        // So are a new state and a new agent session id.
        assert!(svc.update("a1", |_| HookOutcome { state: Some(SessionState::Working), ..HookOutcome::default() }));
        assert_eq!(store::load(&path).store.sessions[0].state, SessionState::Working);
        assert!(svc.update("a1", |_| HookOutcome { agent_session_id: Some("u1".into()), ..HookOutcome::default() }));
        assert_eq!(store::load(&path).store.sessions[0].agent_session_id.as_deref(), Some("u1"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_empty_activity_clears_the_line_and_is_announced() {
        let (svc, home) = service_with("clear", vec![SessionInfo { activity: Some("Editing".into()), ..info("a1", "s1") }]);
        let mut rx = svc.subscribe();
        let empty = HookOutcome { activity: Some(String::new()), ..HookOutcome::default() };
        assert!(svc.update("a1", |_| empty.clone()));
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!(session.activity, None);
        assert!(svc.update("a1", |_| empty));
        assert!(rx.try_recv().is_err(), "announced a clear of nothing");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The app tells by it that a Claude has started: only then does it say
    /// what a restart would change.
    #[tokio::test]
    async fn a_new_agent_session_is_announced_once() {
        let claude = SessionInfo { agent: Agent::Claude, state: SessionState::Unknown, ..info("a1", "s1") };
        let (svc, home) = service_with("began", vec![claude]);
        let mut rx = svc.subscribe();
        let start = |id: &str| serde_json::json!({"hook_event_name": "SessionStart", "source": "startup", "session_id": id, "cwd": "/src"});
        assert!(svc.apply_hook("a1", None, &start("u1")));
        assert_eq!(rx.try_recv().unwrap(), Event::StateChanged { id: "a1".into(), state: SessionState::Idle });
        let Ok(Event::SessionUpdated { session }) = rx.try_recv() else { panic!("no update") };
        assert_eq!((session.agent_session_id.as_deref(), session.told), (Some("u1"), None));
        // The same one again is no news; another one is.
        assert!(svc.apply_hook("a1", None, &start("u1")));
        assert!(rx.try_recv().is_err());
        assert!(svc.apply_hook("a1", None, &start("u2")));
        assert!(matches!(rx.try_recv(), Ok(Event::SessionUpdated { session }) if session.agent_session_id.as_deref() == Some("u2")));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_hook_from_another_agent_switches_running() {
        let (svc, home) = service_with("switch", vec![info("a1", "s1")]);
        // The switch back to the shell is saved after the grace, on a timer.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        let mut rx = svc.subscribe();
        let start = serde_json::json!({"hook_event_name": "SessionStart", "session_id": "u1", "cwd": "/src"});
        assert!(svc.apply_hook("a1", Some(Agent::Claude), &start));
        let s = &svc.list()[0];
        assert_eq!((s.running, s.state), (Some(Agent::Claude), SessionState::Idle));
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!(session.running, Some(Agent::Claude));
        assert_eq!(store::load(&svc.layout.store_file()).store.sessions[0].running, Some(Agent::Claude));
        // A legacy hook (no agent) goes to the one that runs now.
        assert!(svc.apply_hook("a1", None, &serde_json::json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"})));
        assert_eq!(svc.list()[0].state, SessionState::Working);
        assert_eq!(svc.list()[0].running, Some(Agent::Claude));
        // The shell's own hook switches back.
        assert!(svc.apply_hook("a1", Some(Agent::Shell), &serde_json::json!({"hook_event_name": "precmd"})));
        assert_eq!((svc.list()[0].running, svc.list()[0].state), (Some(Agent::Shell), SessionState::Idle));
        assert!(!svc.apply_hook("nope", None, &start));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_send_to_no_cthux_session_is_not_announced_or_saved() {
        let (svc, home) = service_with("teammate", vec![info("a1", "s1"), info("b2", "s2")]);
        let mut rx = svc.subscribe();
        let send = |to: &str| HookOutcome {
            messages: vec![Seen::Sent { to_name: to.into(), text: "hi".into(), summary: None }],
            ..HookOutcome::default()
        };
        assert!(svc.update("a1", |_| send("researcher")));
        assert!(rx.try_recv().is_err());
        assert!(!svc.layout.messages_file().exists());
        assert!(svc.messages().is_empty());
        // To a live session it is.
        assert!(svc.update("a1", |_| send("s2")));
        let Ok(Event::Message { message }) = rx.try_recv() else { panic!("want message") };
        assert_eq!((message.to.as_deref(), message.to_name.as_str()), (Some("b2"), "s2"));
        assert!(svc.layout.messages_file().exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_messages_file_that_cannot_be_set_aside_is_never_written() {
        use std::os::unix::fs::PermissionsExt;
        let (svc, home) = service_with("msg-stuck", vec![info("a1", "s1"), info("b2", "s2")]);
        std::fs::write(svc.layout.messages_file(), b"{oops").unwrap();
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o555)).unwrap();
        discover(&svc);
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
        let w = svc.warnings();
        assert!(w.iter().any(|t| t.ends_with("and was left as it is. New messages aren't saved until cthux restarts.")), "{w:?}");
        svc.lock().sessions = vec![info("a1", "s1"), info("b2", "s2")];
        let send = HookOutcome {
            messages: vec![Seen::Sent { to_name: "s2".into(), text: "hi".into(), summary: None }],
            ..HookOutcome::default()
        };
        assert!(svc.update("a1", |_| send));
        assert_eq!(svc.messages().len(), 1, "still kept in memory");
        assert_eq!(std::fs::read(svc.layout.messages_file()).unwrap(), b"{oops");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_switch_of_agent_clears_the_last_ones_activity() {
        // `claude` typed in a shell session, at rest after its last turn.
        let claude = SessionInfo { running: Some(Agent::Claude), activity: Some("Edit main.rs".into()), ..info("a1", "s1") };
        let (svc, home) = service_with("switch-activity", vec![claude]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        let mut rx = svc.subscribe();
        // `/exit`: the shell's prompt comes back.
        assert!(svc.apply_hook("a1", Some(Agent::Shell), &serde_json::json!({"hook_event_name": "precmd", "cwd": "/tmp"})));
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!((session.running, session.activity), (Some(Agent::Shell), None));
        assert!(rx.try_recv().is_err(), "one update carries both");
        assert_eq!(svc.list()[0].activity, None);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn agent_started_resets_and_same_agent_is_a_no_op() {
        let idle = SessionInfo { activity: Some("ls".into()), ..info("a1", "s1") };
        let (svc, home) = service_with("started", vec![idle]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        let mut rx = svc.subscribe();
        assert!(svc.agent_started("a1", Agent::Claude));
        assert_eq!(rx.try_recv().unwrap(), Event::StateChanged { id: "a1".into(), state: SessionState::Unknown });
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!((session.running, session.state, session.activity), (Some(Agent::Claude), SessionState::Unknown, None));
        assert!(rx.try_recv().is_err());
        assert_eq!(store::load(&svc.layout.store_file()).store.sessions[0].running, Some(Agent::Claude));
        assert!(svc.agent_started("a1", Agent::Claude));
        assert!(rx.try_recv().is_err(), "the same agent again announced something");
        assert!(!svc.agent_started("nope", Agent::Claude));
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn which() -> OpenQuestion {
        OpenQuestion { line: "Which?".into(), text: "Which?".into(), context: None }
    }

    #[test]
    fn a_plain_question_is_saved_and_announced_until_it_is_closed() {
        let (svc, home) = service_with("question", vec![SessionInfo { agent_session_id: Some("u1".into()), ..info("a1", "s1") }]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        let mut rx = svc.subscribe();
        let ask = || assert!(svc.update("a1", |_| HookOutcome { question: Some(Some(which())), ..HookOutcome::default() }));
        let open = || svc.list()[0].question.clone();
        ask();
        let Ok(Event::SessionUpdated { session }) = rx.try_recv() else { panic!("no update") };
        assert_eq!(session.question, Some(which()));
        assert_eq!(stored_sessions(&svc)[0].question, Some(which()));
        ask();
        assert!(rx.try_recv().is_err(), "the same question again announced something");
        // A key in the terminal, a report that says nothing about it, not done.
        assert!(svc.input_seen("a1") && svc.set_done("a1", false));
        assert!(svc.update("a1", |_| HookOutcome { agent_session_id: Some("u1".into()), ..HookOutcome::default() }));
        assert_eq!(open(), Some(which()));

        assert!(svc.update("a1", |_| HookOutcome { question: Some(None), ..HookOutcome::default() }));
        assert_eq!((open(), stored_sessions(&svc)[0].question.clone()), (None, None));
        ask();
        assert!(svc.set_done("a1", true));
        assert_eq!((open(), stored_sessions(&svc)[0].question.clone()), (None, None));
        ask();
        assert!(svc.update("a1", |_| HookOutcome { agent_session_id: Some("u2".into()), ..HookOutcome::default() }));
        assert_eq!(open(), None, "another agent session");
        ask();
        assert!(svc.update("a1", |_| HookOutcome { running: Some(Agent::Claude), ..HookOutcome::default() }));
        assert_eq!(open(), None, "another agent");
        ask();
        assert!(svc.agent_started("a1", Agent::Shell));
        assert_eq!(open(), None, "it quit");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// One that began after its restart was cut short, say.
    #[test]
    fn a_turn_that_a_restart_ends_leaves_its_questions_open() {
        let q = AskedQuestion { number: 1, text: "And?".into(), steps: vec![], about: None, about_name: None, at: 5, stage: AskedStage::Writing, context: None };
        let busy = SessionInfo { state: SessionState::NeedsYou, waiting_since: Some(7), dialog: 1, asked: vec![q], ..info("a1", "s1") };
        let (svc, home) = service_with("restart-asked", vec![busy]);
        let old = end::note(&svc.layout, "a1");
        svc.mark_restarting(&mut svc.lock(), "a1", old);
        let s = &svc.list()[0];
        assert_eq!((s.asked[0].stage, s.waiting_since, s.dialog), (AskedStage::Open, None, 0));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_is_held_with_the_agent_that_a_shutdown_kills() {
        let registered = AskedQuestion { number: 1, text: "And?".into(), steps: vec![], about: None, about_name: None, at: 5, stage: AskedStage::Open, context: None };
        let asked = SessionInfo {
            running: Some(Agent::Claude),
            question: Some(which()),
            asked: vec![registered.clone()],
            waiting_since: Some(7),
            ..info("a1", "s1")
        };
        let (svc, home) = service_with("question-hold", vec![asked]);
        let svc = with_grace(svc, END_GRACE);
        assert!(svc.agent_started("a1", Agent::Shell));
        let live = &svc.list()[0];
        assert_eq!((&live.question, live.asked.len(), live.waiting_since), (&None, 0, None));
        let saved = || {
            let s = stored_sessions(&svc).remove(0);
            (s.question, s.asked, s.waiting_since)
        };
        assert_eq!(saved(), (Some(which()), vec![registered], Some(7)));
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert_eq!(saved(), (None, vec![], None));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn set_tidy_is_saved_and_announced_once() {
        let (svc, home) = service_with("tidy", vec![]);
        let mut rx = svc.subscribe();
        assert!(svc.set_tidy(DEFAULT_WORKSPACE_ID, true));
        let Ok(Event::WorkspaceUpdated { workspace }) = rx.try_recv() else { panic!("no WorkspaceUpdated") };
        assert_eq!((workspace.id.as_str(), workspace.tidy), (DEFAULT_WORKSPACE_ID, true));
        let saved = store::load(&svc.layout.store_file()).store.workspaces;
        assert_eq!(saved.iter().map(|w| (w.id.as_str(), w.tidy)).collect::<Vec<_>>(), [(DEFAULT_WORKSPACE_ID, true)]);
        assert!(svc.set_tidy(DEFAULT_WORKSPACE_ID, true));
        assert!(rx.try_recv().is_err(), "the same flag again announced something");
        assert!(!svc.set_tidy("nope", true));
        assert!(rx.try_recv().is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn agent_started_forgets_the_old_agent_session() {
        let old = SessionInfo {
            agent_session_id: Some("u1".into()),
            agent_session_cwd: Some("/w".into()),
            running: Some(Agent::Claude),
            ..info("a1", "s1")
        };
        // With a grace of 0 a switch to the shell is saved at once.
        let (svc, home) = service_with("forget", vec![old]);
        let svc = with_grace(svc, Duration::ZERO);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _guard = rt.enter();
        assert!(svc.agent_started("a1", Agent::Shell));
        let s = &store::load(&svc.layout.store_file()).store.sessions[0];
        assert_eq!((s.agent_session_id.clone(), s.agent_session_cwd.clone()), (None, None));
        // The same agent again keeps what it has.
        assert!(svc.update("a1", |_| HookOutcome { agent_session_id: Some("u2".into()), agent_session_cwd: Some("/x".into()), ..HookOutcome::default() }));
        assert!(svc.agent_started("a1", Agent::Shell));
        let s = &svc.list()[0];
        assert_eq!((s.agent_session_id.as_deref(), s.agent_session_cwd.as_deref()), (Some("u2"), Some(Path::new("/x"))));
        // A new folder is saved, and not announced on its own.
        let mut rx = svc.subscribe();
        assert!(svc.update("a1", |_| HookOutcome { agent_session_cwd: Some("/y".into()), ..HookOutcome::default() }));
        assert_eq!(store::load(&svc.layout.store_file()).store.sessions[0].agent_session_cwd.as_deref(), Some(Path::new("/y")));
        assert!(rx.try_recv().is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn discover(svc: &Arc<Service>) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(svc.discover());
    }

    fn files_named(dir: &Path, prefix: &str) -> Vec<PathBuf> {
        let all = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
        all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix)).collect()
    }

    #[test]
    fn startup_sets_an_unreadable_store_aside() {
        let (svc, home) = service_with("unreadable", vec![]);
        let path = svc.layout.store_file();
        let garbage = br#"{"sessions": [{"id": "ab12cd34", "#;
        std::fs::write(&path, garbage).unwrap();
        discover(&svc);
        let aside = files_named(&home, "store.json.unreadable-");
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert_eq!(std::fs::read(&aside[0]).unwrap(), garbage);
        let fresh = Store { workspaces: vec![default_workspace(Path::new("/h"))], ..Store::default() };
        assert_eq!(store::load(&path).store, fresh, "a new empty store is written");
        let w = svc.warnings();
        assert_eq!(w.len(), 1);
        assert!(w[0].starts_with("The saved canvas couldn't be read (") && w[0].contains("It was moved to store.json.unreadable-"), "{w:?}");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_store_that_cannot_be_set_aside_is_never_written() {
        use std::os::unix::fs::PermissionsExt;
        let (svc, home) = service_with("stuck", vec![]);
        let path = svc.layout.store_file();
        std::fs::write(&path, b"garbage").unwrap();
        // Nothing can be renamed in the folder while rlyehd starts.
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o555)).unwrap();
        discover(&svc);
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Later changes are not saved either: they would replace it.
        svc.create_workspace("Shop", "/tmp".into()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"garbage");
        assert!(files_named(&home, "store.json.").is_empty());
        assert!(svc.warnings()[0].ends_with("and was left as it is. Nothing is saved until cthux restarts."));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn warnings_are_announced_once() {
        let (svc, home) = service_with("warnings", vec![]);
        let mut rx = svc.subscribe();
        svc.set_warning("a", Some("x".into()));
        assert_eq!(rx.try_recv().unwrap(), Event::Warnings { warnings: vec!["x".into()] });
        svc.set_warning("a", Some("x".into()));
        assert!(rx.try_recv().is_err(), "the same warning again");
        svc.set_warning("b", Some("y".into()));
        svc.set_warning("a", None);
        svc.set_warning("a", None);
        assert_eq!(rx.try_recv().unwrap(), Event::Warnings { warnings: vec!["x".into(), "y".into()] });
        assert_eq!(rx.try_recv().unwrap(), Event::Warnings { warnings: vec!["y".into()] });
        assert!(rx.try_recv().is_err());
        svc.set_warning("b", None);
        assert_eq!(rx.try_recv().unwrap(), Event::Warnings { warnings: vec![] });
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_entry_that_ended_this_boot_keeps_its_files_until_the_store_drops_it() {
        let tag = "ended-stuck";
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rlyehd-reg-{tag}-{}", std::process::id())));
        let boot = now_secs() - 3600;
        let entry = serde_json::json!({"id": "ab12cd34", "name": "s1", "agent": "shell", "cwd": "/tmp", "state": "idle", "agent_session_id": null});
        let (svc, home) = service_booted(tag, vec![], Some(boot));
        // From a newer cthux: read, never written.
        let newer = serde_json::json!({"version": 99, "sessions": [entry], "workspaces": []});
        std::fs::write(svc.layout.store_file(), serde_json::to_vec(&newer).unwrap()).unwrap();
        // Its holder ended an hour into this boot.
        leave_files(&svc, &["ab12cd34"]);
        // Every start: still saved, so its files stay, and it is not restored.
        for _ in 0..2 {
            let (svc, _) = service_booted(tag, vec![], Some(boot));
            discover(&svc);
            assert!(run_file(&svc, "ab12cd34").exists(), "its files went while the store still lists it");
            assert_eq!(svc.list(), []);
            assert!(!svc.warnings().iter().any(|w| w.starts_with("Couldn't restore")), "{:?}", svc.warnings());
        }
        // A store that is written: the entry goes, then its files.
        let current = serde_json::json!({"version": 4, "sessions": [entry], "workspaces": []});
        std::fs::write(svc.layout.store_file(), serde_json::to_vec(&current).unwrap()).unwrap();
        let (svc, _) = service_booted(tag, vec![], Some(boot));
        discover(&svc);
        assert_eq!(stored_sessions(&svc), []);
        assert!(!run_file(&svc, "ab12cd34").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn startup_backs_up_a_plan1_store_once() {
        let (svc, home) = service_with("plan1", vec![]);
        let path = svc.layout.store_file();
        let plan1 = br#"{"sessions":[{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","agent_session_id":null}]}"#;
        std::fs::write(&path, plan1).unwrap();
        discover(&svc);
        let backup = home.join("store.json.plan1");
        assert_eq!(std::fs::read(&backup).unwrap(), plan1);
        assert_eq!(store::load(&path).store.workspaces, [default_workspace(Path::new("/h"))], "migrated and saved");
        // The next start (a Plan-2 store now) leaves the backup alone.
        std::fs::write(&backup, b"the first backup").unwrap();
        let (again, _) = service_with("plan1", vec![]);
        discover(&again);
        assert_eq!(std::fs::read(&backup).unwrap(), b"the first backup");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// `svc` with an end grace of `grace` instead of `END_GRACE`.
    fn with_grace(mut svc: Arc<Service>, grace: Duration) -> Arc<Service> {
        Arc::get_mut(&mut svc).expect("not shared yet").end_grace = grace;
        svc
    }

    #[tokio::test(start_paused = true)]
    async fn files_stay_while_the_store_still_lists_the_session() {
        // The store can't be written: the entry stays in it, so must its files.
        let (svc, home) = service_with("unsaved-end", vec![info("p", "p")]);
        leave_files(&svc, &["p"]);
        svc.store_stuck.store(true, Ordering::Relaxed);
        svc.remove("p");
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert!(run_file(&svc, "p").exists(), "removed after the grace with the store not saved");
        std::fs::remove_dir_all(&home).unwrap();
        // With a grace of 0: the same.
        let (svc, home) = service_with("unsaved-end0", vec![info("p", "p")]);
        let svc = with_grace(svc, Duration::ZERO);
        leave_files(&svc, &["p"]);
        svc.store_stuck.store(true, Ordering::Relaxed);
        svc.remove("p");
        assert!(run_file(&svc, "p").exists(), "removed at once with the store not saved");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Its exit file and `sessions/<id>/scrollback`.
    fn leave_output(svc: &Service, ids: &[&str]) {
        leave_files(svc, ids);
        for id in ids {
            std::fs::create_dir_all(svc.layout.session_dir(id)).unwrap();
            std::fs::write(svc.layout.scrollback_file(id), b"out").unwrap();
        }
    }

    #[test]
    fn saved_output_stays_unless_the_store_was_read_cleanly() {
        let tag = "kept-output";
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rlyehd-reg-{tag}-{}", std::process::id())));
        // Set aside: the canvas starts empty, but the saved output stays.
        let (svc, home) = service_with(tag, vec![]);
        std::fs::write(svc.layout.store_file(), b"garbage").unwrap();
        leave_output(&svc, &["ab12cd34"]);
        discover(&svc);
        assert_eq!(files_named(&home, "store.json.unreadable-").len(), 1);
        assert!(svc.layout.scrollback_file("ab12cd34").exists(), "saved output deleted with the store set aside");
        assert!(!run_file(&svc, "ab12cd34").exists(), "its run files may go");
        // Read cleanly: an entry this build can't read keeps its output; an
        // id the store doesn't list loses it.
        let store = serde_json::json!({"version": 4, "sessions": [{"id": "cd34ab12", "name": 5}], "workspaces": []});
        std::fs::write(svc.layout.store_file(), serde_json::to_vec(&store).unwrap()).unwrap();
        leave_output(&svc, &["cd34ab12", "ef56ab12"]);
        let (svc, _) = service_with(tag, vec![]);
        discover(&svc);
        assert!(svc.layout.scrollback_file("cd34ab12").exists(), "a kept entry's output was deleted");
        assert!(!svc.layout.session_dir("ef56ab12").exists());
        assert!(!run_file(&svc, "cd34ab12").exists() && !run_file(&svc, "ef56ab12").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// A meta for `id` naming `pid` as its holder, started now.
    fn write_meta(svc: &Service, id: &str, pid: u32) {
        let out = std::process::Command::new("/bin/date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]).output().unwrap();
        let meta = HolderMeta {
            id: id.into(),
            name: id.into(),
            agent: Agent::Shell,
            cwd: "/tmp".into(),
            holder_pid: pid,
            child_pid: pid,
            created_at: String::from_utf8(out.stdout).unwrap().trim().into(),
            proto: HOLDER_PROTO_VERSION,
        };
        std::fs::write(svc.layout.holder_meta(id), serde_json::to_vec(&meta).unwrap()).unwrap();
    }

    #[test]
    fn a_holder_that_exited_or_a_pid_that_runs_no_holder_ends_its_session() {
        let tag = "m1";
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rlyehd-reg-{tag}-{}", std::process::id())));
        let (svc, home) = service_booted(tag, vec![], Some(now_secs() - 3600));
        // Both ended an hour into this boot; their metas name a live pid.
        let (exited, reused) = ("ab12cd34", "cd34ab12");
        let saved = Store { sessions: vec![stored(exited, None), stored(reused, None)], ..Store::default() };
        store::save(&svc.layout.store_file(), &saved).unwrap();
        leave_files(&svc, &[exited, reused]);
        for id in [exited, reused] {
            write_meta(&svc, id, std::process::id());
        }
        // `exited`'s holder still serves its socket: it answers `Exited`.
        // `reused`'s pid is this test's, which runs no holder.
        let listener = std::os::unix::net::UnixListener::bind(svc.layout.holder_socket(exited)).unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut frame = vec![];
            encode(&Frame { kind: FrameKind::Exited, payload: exited_payload(0) }, &mut frame);
            conn.write_all(&frame).unwrap();
            let _ = std::io::copy(&mut conn, &mut std::io::sink());
        });
        discover(&svc);
        server.join().unwrap();
        assert_eq!(svc.list(), []);
        assert_eq!(stored_sessions(&svc), [], "kept as holders that run but don't answer");
        for id in [exited, reused] {
            assert!(!svc.layout.holder_meta(id).exists() && !run_file(&svc, id).exists(), "{id}'s files");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn an_unknown_boot_time_keeps_sessions_that_ended() {
        let tag = "no-boot";
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rlyehd-reg-{tag}-{}", std::process::id())));
        let (svc, home) = service_booted(tag, vec![], None);
        store::save(&svc.layout.store_file(), &Store { sessions: vec![stored("ab12cd34", None)], ..Store::default() }).unwrap();
        leave_output(&svc, &["ab12cd34"]);
        discover(&svc);
        assert_eq!(svc.list(), []);
        assert_eq!(stored_sessions(&svc), [stored("ab12cd34", None)], "dropped without knowing when it ended");
        assert!(run_file(&svc, "ab12cd34").exists() && svc.layout.scrollback_file("ab12cd34").exists());
        assert_eq!(svc.warnings(), ["cthux couldn't read the boot time; sessions that ended are kept until it can."]);
        assert!(svc.reserve("ab12cd34").is_err(), "its name is still taken");
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn claude_start(id: &str, cwd: &str) -> serde_json::Value {
        serde_json::json!({"hook_event_name": "SessionStart", "session_id": id, "cwd": cwd, "source": "startup"})
    }

    #[tokio::test(start_paused = true)]
    async fn a_switch_to_the_shell_is_saved_after_the_grace() {
        use Agent::{Claude, Shell};
        let claude = SessionInfo {
            running: Some(Claude),
            agent_session_id: Some("u1".into()),
            agent_session_cwd: Some("/w".into()),
            ..info("a1", "s1")
        };
        let (svc, home) = service_with("to-shell", vec![claude]);
        let saved = || {
            let s = stored_sessions(&svc).remove(0);
            (s.running, s.agent_session_id, s.agent_session_cwd)
        };
        let agent = |a, id: Option<&str>, cwd: Option<&str>| (Some(a), id.map(String::from), cwd.map(PathBuf::from));
        let precmd = serde_json::json!({"hook_event_name": "precmd", "cwd": "/tmp"});
        let mut rx = svc.subscribe();
        // Claude ended and its shell's prompt is back: shown at once, saved
        // as it was (a shutdown may be killing Claude first).
        assert!(svc.apply_hook("a1", Some(Shell), &precmd));
        let Event::SessionUpdated { session } = rx.try_recv().unwrap() else { panic!("want session_updated") };
        assert_eq!(session.running, Some(Shell));
        assert_eq!(svc.list()[0].running, Some(Shell));
        assert_eq!(saved(), agent(Claude, Some("u1"), Some("/w")));
        assert_eq!(stored_sessions(&svc)[0].agent_cwd.as_deref(), Some(Path::new("/tmp")), "the rest is saved");
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert_eq!(saved().0, Some(Shell), "saved after the grace");

        // A switch away from the shell is saved at once, and ends a hold;
        // an earlier hold's timer leaves a later hold alone.
        assert!(svc.apply_hook("a1", Some(Claude), &claude_start("u2", "/w2")));
        assert_eq!(saved(), agent(Claude, Some("u2"), Some("/w2")));
        assert!(svc.apply_hook("a1", Some(Shell), &precmd));
        tokio::time::sleep(END_GRACE / 2).await;
        assert!(svc.agent_started("a1", Claude));
        assert_eq!(saved(), agent(Claude, None, None));
        assert!(svc.apply_hook("a1", Some(Claude), &claude_start("u3", "/w3")));
        assert!(svc.apply_hook("a1", Some(Shell), &precmd));
        tokio::time::sleep(END_GRACE / 2 + Duration::from_millis(10)).await;
        assert_eq!(saved(), agent(Claude, Some("u3"), Some("/w3")), "the first hold's timer ended the second");

        // The session ends during a hold: it is saved with the agent.
        svc.remove("a1");
        let ended = stored_sessions(&svc).remove(0);
        assert!(ended.ended_at.is_some());
        assert_eq!((ended.running, ended.agent_session_id.as_deref()), (Some(Claude), Some("u3")));
        tokio::time::sleep(END_GRACE + Duration::from_millis(10)).await;
        assert_eq!(stored_sessions(&svc), []);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn with_a_grace_of_0_a_switch_to_the_shell_is_saved_at_once() {
        let claude = SessionInfo { running: Some(Agent::Claude), agent_session_id: Some("u1".into()), ..info("a1", "s1") };
        let (svc, home) = service_with("to-shell0", vec![claude]);
        let svc = with_grace(svc, Duration::ZERO);
        assert!(svc.apply_hook("a1", Some(Agent::Shell), &serde_json::json!({"hook_event_name": "precmd"})));
        assert_eq!(stored_sessions(&svc)[0].running, Some(Agent::Shell));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_typed_right_after_a_restore_gets_the_restore_deadline() {
        let (svc, home) = service_with("restored-deadline", vec![info("a1", "s1"), info("b2", "s2")]);
        svc.lock().restored_at.insert("a1".into(), tokio::time::Instant::now());
        let state = |id: &str| svc.list().into_iter().find(|s| s.id == id).unwrap().state;
        // As `CTHUX_RUN_ONCE` resumes Claude in a restored shell node.
        assert!(svc.agent_started("a1", Agent::Claude));
        assert!(svc.agent_started("b2", Agent::Claude));
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert_eq!(state("b2"), SessionState::NeedsYou, "not restored: Claude's own deadline");
        assert_eq!(state("a1"), SessionState::Unknown, "restored a moment ago: login is busy");
        tokio::time::sleep(RESTORE_DEADLINE).await;
        assert_eq!(state("a1"), SessionState::NeedsYou);
        // Restored longer ago than that: Claude's own deadline again.
        assert!(svc.agent_started("a1", Agent::Shell));
        assert!(svc.agent_started("a1", Agent::Claude));
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert_eq!(state("a1"), SessionState::NeedsYou);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
