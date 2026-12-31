//! Carries out what the brief book wants: looks issues up, has the parts of
//! a brief written one at a time, announces changes. Also starts an issue in
//! a session.
//!
//! Nothing here can hold the registry lock across an `.await`: the registry
//! is only reachable through `Service::with`, whose closure can't wait.
//! Whatever took a while (a lookup, a writer, a timer) checks under the lock
//! that it still applies.

use crate::agent::adapter_for;
use crate::agent::text::clean_text;
use crate::api::{bad_request, start_session, NewSession};
use crate::authority;
use crate::briefs::{Action, Answer, BriefBook, Part, Source, Tree, Written};
use crate::issues::{repo_address, Access, tracker, IssueDetails, Project, Tracker};
use crate::pulls::Looks;
use crate::registry::{now_ms, Dropped, Registry, Service};
use crate::spawn;
use crate::sub_briefs::SubBriefs;
use crate::tools::Tools;
use crate::writer::{self, WriteError, Writers};
use cthux_proto::*;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::time::Instant;

/// How many of the issues a text names are read.
const MAX_KEYS: usize = 5;
/// How long after a drop its session has to start (`$CTHUX_PICKUP_MS`).
const PICKUP: Duration = Duration::from_secs(10);
/// How old an issue in a brief may get before the end of a turn has it read
/// again (`$CTHUX_ISSUE_REREAD_MS`). A session's folder is looked up as often.
const REREAD: Duration = Duration::from_secs(5 * 60);
/// The same for a linked issue when another one is to take its place: by a
/// drop, or by a lookup.
const REREAD_TO_REPLACE: Duration = Duration::from_secs(30);

/// Where to look for a workspace's issues.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Place {
    pub(crate) folder: PathBuf,
    source: IssueSource,
}

impl Place {
    pub(crate) fn of(w: &WorkspaceInfo) -> Place {
        Place { folder: w.folder.clone(), source: w.issues.clone() }
    }

    pub(crate) fn tracker(&self) -> Box<dyn Tracker> {
        tracker(&self.source)
    }
}

const SOURCE_CHANGED: &str = "The issues of this workspace come from somewhere else now. Drop it again.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// A part of a session's brief.
    Session(String, Part),
    /// The brief of a sub-issue that the user may choose.
    Sub(IssueId),
}

/// The parts to write, one at a time.
#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<Job>,
    /// The sub-issues, which can be many: they go after all sessions.
    subs: VecDeque<Job>,
    running: bool,
}

impl Queue {
    /// Adds `job`, unless it waits already. The one that runs doesn't count
    /// as waiting: added again, it goes again afterwards. True: nothing ran,
    /// so the caller is to work the queue off.
    pub fn push(&mut self, job: Job) -> bool {
        let line = if matches!(job, Job::Sub(_)) { &mut self.subs } else { &mut self.waiting };
        if !line.contains(&job) {
            line.push_back(job);
        }
        !std::mem::replace(&mut self.running, true)
    }

    /// The next one to run, the last one being over. None: that's all.
    pub fn pop(&mut self) -> Option<Job> {
        let job = self.waiting.pop_front().or_else(|| self.subs.pop_front());
        self.running = job.is_some();
        job
    }
}

/// An issue as `(workspace, key)`, or a session's folder as `(session, key)`
/// with the key of the issue it's named for.
pub(crate) type IssueId = (String, String);

/// What is read more than once: the issues in briefs, or those that folders
/// are named for.
#[derive(Default)]
struct Reads {
    /// Twice in it: the user asked for it while it was read.
    running: Vec<IssueId>,
    /// When one was last asked for, also in vain.
    tried: HashMap<IssueId, Instant>,
}

impl Reads {
    /// True: `issue` is to be read now, and counts as running until `end`.
    /// `every`: not if it runs already or was tried less than that ago.
    /// None, for what the user asks for: in any case.
    fn begin(&mut self, issue: &IssueId, every: Option<Duration>) -> bool {
        let too_soon = |every| self.running.contains(issue) || self.tried.get(issue).is_some_and(|at| at.elapsed() < every);
        if every.is_some_and(too_soon) {
            return false;
        }
        self.tried.retain(|_, at| at.elapsed() < every.unwrap_or_default().max(REREAD));
        self.tried.insert(issue.clone(), Instant::now());
        self.running.push(issue.clone());
        true
    }

    fn end(&mut self, issue: &IssueId) {
        if let Some(i) = self.running.iter().position(|r| r == issue) {
            self.running.swap_remove(i);
        }
    }
}

/// Calls its function when it goes out of scope, also after a panic.
struct AtEnd<F: FnMut()>(F);

impl<F: FnMut()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)()
    }
}

/// What the work on briefs needs besides the registry.
pub(crate) struct BriefWork {
    pub(crate) tools: Arc<Tools>,
    pub(crate) access: Access,
    writers: Writers,
    pub(crate) subs: Mutex<SubBriefs>,
    queue: Mutex<Queue>,
    /// Why Apple's model can't be used, as far as known.
    apple_problem: Mutex<Option<String>>,
    /// A check of it is under way.
    checking: AtomicBool,
    rereads: Mutex<Reads>,
    folders: Mutex<Reads>,
    pub(crate) looks: Looks,
    pickup: Duration,
    reread: Duration,
}

impl BriefWork {
    pub(crate) fn new(layout: &Layout, shell: &Path) -> BriefWork {
        let ms = |var: &str, default| {
            std::env::var(var).ok().and_then(|v| v.parse().ok()).map_or(default, Duration::from_millis)
        };
        let tools = Arc::new(Tools::new(shell.to_path_buf()));
        let helper = writer::helper_bin().unwrap_or_else(|e| {
            eprintln!("rlyehd: find the brief helper: {e:#}");
            "/nonexistent/cthux-brief".into()
        });
        let writers = Writers { helper, tools: tools.clone(), empty_dir: layout.home.join("empty") };
        BriefWork {
            access: Access::new(&layout.home, tools.clone()),
            tools,
            apple_problem: Mutex::new(writers.apple_missing()),
            writers,
            subs: Mutex::default(),
            queue: Mutex::default(),
            checking: AtomicBool::new(false),
            rereads: Mutex::default(),
            folders: Mutex::default(),
            looks: Looks::default(),
            pickup: ms("CTHUX_PICKUP_MS", PICKUP),
            reread: ms("CTHUX_ISSUE_REREAD_MS", REREAD),
        }
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a hook report, or a change of state, may mean for the brief book.
pub(crate) struct News<'a> {
    pub before: SessionState,
    pub after: SessionState,
    pub prompt: Option<String>,
    pub report: Option<String>,
    pub questions: Option<Vec<Question>>,
    pub asking: Option<bool>,
    pub messages: &'a [MessageInfo],
    /// The agent went to another folder.
    pub moved: bool,
}

impl News<'_> {
    pub(crate) fn state(before: SessionState, after: SessionState) -> News<'static> {
        News { before, after, prompt: None, report: None, questions: None, asking: None, messages: &[], moved: false }
    }

    fn turn_over(&self) -> bool {
        turn_over(self.before, self.after, self.report.is_some())
    }
}

/// With a report, or without one: after an error or an Esc.
pub(crate) fn turn_over(before: SessionState, after: SessionState, reported: bool) -> bool {
    let was_in_turn = matches!(before, SessionState::Working | SessionState::NeedsYou);
    reported || (was_in_turn && after == SessionState::Idle)
}

/// Characters: the longest work, the longest remark of the app, and the words around them.
const MAX_VERDICT: usize = 1600;
/// Characters: a few answers of the app's 1000 each, with their questions.
const MAX_ANSWER: usize = 4000;

/// The start of an issue in a session (see `Registry::starting`).
#[derive(Debug, Default)]
pub(crate) struct Start {
    /// The user has typed there since it began.
    pub(crate) typed: AtomicBool,
    /// The issue is being typed there right now.
    typing: AtomicBool,
}

impl Registry {
    /// Feeds the book; what it wants done, and whether it is to be saved.
    fn feed(&mut self, id: &str, news: News) -> (Vec<Action>, bool) {
        let started = news.after == SessionState::Working && news.before != SessionState::Working;
        let mut actions = vec![];
        if started || news.prompt.is_some() {
            self.pickups.remove(id);
        }
        // Not when it only `started`: an answer to its first question, like
        // whether to trust the folder, counts as that, too.
        if news.prompt.is_some() {
            self.launches.remove(id);
        } else if news.after == SessionState::Idle {
            // Only from now on: before, it may have asked whether to trust
            // the folder, for as long as the user liked.
            if let Some(key) = self.launches.remove(id) {
                let ready = Instant::now();
                self.pickups.insert(id.to_string(), ready);
                actions.push(Action::ExpectPickup { session: id.to_string(), key, ready });
            }
        }
        match news.asking {
            Some(true) => {
                self.asking.insert(id.to_string());
            }
            Some(false) => {
                self.asking.remove(id);
            }
            None => {}
        }
        let folder = if news.moved { self.folder_issue(id) } else { None };
        let source = self.place_of(id).map(|p| p.source).unwrap_or_default();
        let turn_over = news.turn_over();
        let book = &mut self.briefs;
        let mut save = false;
        if let Some(q) = news.questions {
            actions.extend(book.questions(id, q));
            save = true;
        } else if news.before == SessionState::NeedsYou && news.after != SessionState::NeedsYou {
            let cleared = book.questions(id, vec![]);
            save |= !cleared.is_empty();
            actions.extend(cleared);
        }
        if let Some(p) = &news.prompt {
            actions.extend(book.prompt(id, p, &tracker(&source).mentions(p)));
            save = true;
        } else if started && book.info(id).is_some_and(|b| b.not_picked_up) {
            actions.extend(book.picked_up(id, true));
            save = true;
        }
        for m in news.messages {
            actions.extend(book.message(m, &tracker(&source).mentions(&m.text), &Tree { sessions: &self.sessions }));
            save = true;
        }
        // Only asks for a lookup; the book stays as it is.
        actions.extend(book.folder(id, folder.as_deref()));
        if turn_over {
            save |= news.report.is_some() || book.has_open_message(id);
            actions.extend(book.report(id, news.report.as_deref().unwrap_or_default(), now_ms()));
        }
        (actions, save)
    }

    /// Of the session's workspace. None: there is no such session.
    fn place_of(&self, id: &str) -> Option<Place> {
        let workspace = workspace_of(self.live(id)?);
        self.workspaces.iter().find(|w| w.id == workspace).map(Place::of)
    }

    /// The live sessions of a workspace.
    fn sessions_in(&self, workspace: &str) -> Vec<String> {
        self.sessions.iter().filter(|s| workspace_of(s) == workspace).map(|s| s.id.clone()).collect()
    }

    /// The session has issue `key` linked and open, and an AI to work on it:
    /// it hasn't quit.
    fn works_on(&self, s: &SessionInfo, key: &str) -> bool {
        adapter_for(s.running_agent()).takes_prompts() && self.briefs.issue(&s.id).is_some_and(|i| i.open && i.key == key)
    }

    /// Another live session of its workspace has issue `key` linked and open,
    /// and can still work on it.
    fn taken(&self, id: &str, key: &str) -> bool {
        let Some(workspace) = self.live(id).map(workspace_of) else { return false };
        self.sessions.iter().any(|s| s.id != id && workspace_of(s) == workspace && self.works_on(s, key))
    }

    /// The one live session of the workspace that works on issue `key`; None
    /// if several do.
    fn only_one_on(&self, workspace: &str, key: &str) -> Option<String> {
        let mut on_it = self.sessions.iter().filter(|s| workspace_of(s) == workspace && self.works_on(s, key));
        let one = on_it.next()?;
        on_it.next().is_none().then(|| one.id.clone())
    }

    /// The issue that the session's folder is named for, if that can tell
    /// what the session works on: only an AI works on issues, and a session
    /// that looks into the folder of another one doesn't.
    fn folder_issue(&self, id: &str) -> Option<String> {
        let s = self.live(id).filter(|s| adapter_for(s.running_agent()).takes_prompts())?;
        let place = self.place_of(id)?;
        let key = place.tracker().from_folder(s.agent_cwd.as_ref().unwrap_or(&s.cwd), &place.folder)?;
        (!self.taken(id, &key)).then_some(key)
    }

    fn open_issue(&self, id: &str) -> Option<String> {
        self.briefs.issue(id).filter(|i| i.open).map(|i| i.key.clone())
    }

    /// The session has a linked issue, last read at least `age` ago.
    fn read_before(&self, id: &str, age: Duration) -> bool {
        self.briefs.read_at(id).is_some_and(|at| is_older(at, age))
    }

    /// Whether looking `keys` up can't change anything for the session.
    fn is_settled(&self, id: &str, keys: &[String], source: Source, reread: Duration) -> bool {
        let Some(linked) = self.briefs.issue(id).filter(|i| keys.first() == Some(&i.key)) else {
            return false;
        };
        match source {
            // It ends a suggestion, or it's about the end of the linked one.
            Source::Task => linked.open && keys.len() == 1 && self.briefs.suggestion(id).is_none(),
            Source::Folder => linked.open || !self.read_before(id, reread),
            _ => linked.open,
        }
    }

    /// Why nothing can be typed into the prompt of live session `id` now, if
    /// so. `unsent`: it holds text not sent yet.
    ///
    /// Only an idle one is typed into: in the middle of a turn a permission
    /// dialog can open before its hook gets here, and a digit of the issue's
    /// number would answer it. Nor is one where a dialog may still be open.
    pub(crate) fn cannot_prompt(&self, id: &str, unsent: bool) -> Option<Blocked> {
        let takes_prompts = |s: &&SessionInfo| adapter_for(s.running_agent()).takes_prompts();
        let Some(s) = self.live(id).filter(takes_prompts) else { return Some(Blocked::NoAgent) };
        // Whatever its state says. One that waits here may move to the terminal
        // at any moment, and would take what is typed for its answer.
        if s.dialogs + s.dialogs_in_terminal > 0 {
            return Some(Blocked::NeedsYou);
        }
        match s.state {
            SessionState::NeedsYou => Some(Blocked::NeedsYou),
            SessionState::Unknown => Some(Blocked::Starting),
            SessionState::Working => Some(Blocked::Working),
            // A dialog may still be open in a session shown as idle; any
            // other state gives its own reason.
            SessionState::Idle if self.asking.contains(id) => Some(Blocked::NeedsYou),
            // A drop or a verdict is on its way: two would run into one line.
            SessionState::Idle if self.is_typed_into(id) => Some(Blocked::Working),
            SessionState::Idle => unsent.then_some(Blocked::UnsentText),
        }
    }

    /// The session's open issue, if it blocks the start of issue `key`. The
    /// one the user wants to `replace` doesn't, unless it is that very issue.
    fn blocking_issue(&self, id: &str, key: &str, replace: Option<&str>) -> Option<&IssueRef> {
        self.briefs.issue(id).filter(|i| i.open && (i.key == key || replace != Some(i.key.as_str())))
    }

    /// The session, if issue `key` may be typed into it now; else the answer
    /// that says why not (see `cannot_prompt` and `blocking_issue`).
    fn may_start(&self, id: &str, key: &str, unsent: bool, replace: Option<&str>) -> Result<&SessionInfo, Box<Response>> {
        let Some(s) = self.live(id) else {
            return Err(Box::new(bad_request(format!("no session {id:?}"))));
        };
        // Nothing is ever typed into one. The app doesn't ask for it, but the
        // session may have become one since the drop.
        if s.orchestrator {
            let why = format!("{} is an orchestrator, so nothing is typed into it. Drop the issue again for a new child session.", s.name);
            return Err(Box::new(bad_request(why)));
        }
        let has_issue = self.blocking_issue(id, key, replace).map(|i| Blocked::HasIssue { issue: i.clone() });
        // The phrase for the old one may still be on its way to the agent.
        let is_starting = || (replace.is_some() && self.pickups.contains_key(id)).then_some(Blocked::Working);
        match has_issue.or_else(|| self.cannot_prompt(id, unsent)).or_else(is_starting) {
            Some(blocked) => Err(Box::new(Response::Blocked { blocked })),
            None => Ok(s),
        }
    }

    /// The name of session `id`, if it lives in `workspace`.
    fn name_in(&self, workspace: &str, id: &str) -> Option<String> {
        self.live(id).filter(|s| workspace_of(s) == workspace).map(|s| s.name.clone())
    }

    /// If session `id` is an orchestrator: the first one below it that works
    /// on issue `key`, also below another orchestrator in between.
    fn already_on(&self, id: &str, key: &str) -> Option<&SessionInfo> {
        self.live(id).filter(|s| s.orchestrator)?;
        let nodes = self.nodes();
        self.sessions.iter().find(|s| self.works_on(s, key) && authority::is_below(&s.id, id, &nodes))
    }

    /// Marks that an issue is being started in the session, until the mark is
    /// dropped.
    pub(crate) fn mark_start(&mut self, id: &str) -> Arc<Start> {
        self.starting.retain(|(_, mark)| mark.strong_count() > 0);
        let mark = Arc::new(Start::default());
        self.starting.push((id.to_string(), Arc::downgrade(&mark)));
        mark
    }

    /// The issues being started in the session.
    fn starts<'a>(&'a self, id: &'a str) -> impl Iterator<Item = Arc<Start>> + 'a {
        self.starting.iter().filter(move |(s, _)| s == id).filter_map(|(_, mark)| mark.upgrade())
    }

    /// An issue is being started in the session.
    pub(crate) fn is_starting(&self, id: &str) -> bool {
        self.starts(id).next().is_some()
    }

    /// An issue is being typed into the session right now.
    pub(crate) fn is_typed_into(&self, id: &str) -> bool {
        self.starts(id).any(|s| s.typing.load(Ordering::Relaxed))
    }

    /// Issue `key` was read again, from `at` on, for the sessions of its
    /// workspace. In those that had it and find it closed, the suggested
    /// issue takes over; not where the user drops one right now, as that one
    /// wins.
    fn reread(&mut self, workspace: &str, key: &str, details: &IssueDetails, at: u64) -> Vec<Action> {
        let there = self.sessions_in(workspace);
        let mut actions = self.briefs.reread(key, details, &there, at);
        for id in &there {
            if !self.is_starting(id) && self.briefs.issue(id).is_some_and(|i| i.key == key) {
                let taken = self.briefs.suggestion(id).is_some_and(|i| self.taken(id, &i.key));
                actions.extend(self.briefs.take_over(id, taken));
            }
        }
        actions
    }

    /// The user typed into the session.
    pub(crate) fn note_typing(&self, id: &str) {
        for start in self.starts(id) {
            start.typed.store(true, Ordering::Relaxed);
        }
    }
}

fn workspace_of(s: &SessionInfo) -> &str {
    s.workspace.as_deref().unwrap_or(DEFAULT_WORKSPACE_ID)
}

/// `at` (milliseconds since the epoch) was at least `age` ago.
fn is_older(at: u64, age: Duration) -> bool {
    u128::from(now_ms().saturating_sub(at)) >= age.as_millis()
}

// ---- the book ----

impl Service {
    /// Startup: the saved briefs, without those of sessions that are gone.
    /// Called with the sessions in place.
    pub(crate) fn load_briefs(&self, reg: &mut Registry, saved: &[String]) {
        let path = self.layout.briefs_file();
        let (briefs, warning) = BriefBook::load(&path);
        reg.briefs = briefs;
        if let Some(text) = warning {
            // Still in place: saving would replace it.
            if path.exists() {
                self.briefs_stuck.store(true, Ordering::Relaxed);
            }
            self.set_warning("briefs", Some(text));
        }
        reg.briefs.keep_only(saved);
        for s in &reg.sessions {
            reg.dialogs.recall(s);
            if s.state == SessionState::NeedsYou {
                reg.asking.insert(s.id.clone());
            } else {
                // Gone with a restored session's agent.
                reg.briefs.questions(&s.id, vec![]);
            }
        }
        if path.exists() {
            self.save_briefs(reg);
        }
    }

    /// After startup: checks Apple's model, has written what wasn't finished,
    /// and links sessions that are in an issue's folder already.
    pub(crate) fn resume_briefs(self: &Arc<Self>) {
        self.check_apple_later();
        self.queue_unfinished();
        let svc = self.clone();
        // The newest first: a worker is newer than the main session that may
        // be looking into its folder. One after the other, so that not every
        // session starts a program at once.
        let ids: Vec<String> = self.with(|reg| reg.sessions.iter().rev().map(|s| s.id.clone()).collect());
        tokio::spawn(async move {
            for id in ids {
                svc.look_at_folder(&id).await;
            }
        });
    }

    fn save_briefs(&self, reg: &Registry) {
        if self.briefs_stuck.load(Ordering::Relaxed) {
            return;
        }
        let path = self.layout.briefs_file();
        if let Err(e) = reg.briefs.save(&path) {
            eprintln!("rlyehd: write {}: {e}", path.display());
        }
    }

    /// Feeds the book and saves it. The actions are for `carry_out`, once
    /// the lock is released.
    pub(crate) fn feed_briefs(&self, reg: &mut Registry, id: &str, news: News) -> Vec<Action> {
        let (actions, save) = reg.feed(id, news);
        if save {
            self.save_briefs(reg);
        }
        actions
    }

    /// Changes the book, saves it and carries out what it wants. None from
    /// `f`: it changed nothing.
    fn change_briefs(self: &Arc<Self>, f: impl FnOnce(&mut Registry) -> Option<Vec<Action>>) {
        let actions = self.with(|reg| {
            let actions = f(reg)?;
            self.save_briefs(reg);
            Some(actions)
        });
        self.carry_out(actions.unwrap_or_default());
    }

    /// `change_briefs` for one session; false if there is no such session.
    fn change_brief_of(self: &Arc<Self>, id: &str, f: impl FnOnce(&mut BriefBook) -> Vec<Action>) -> bool {
        let mut live = false;
        self.change_briefs(|reg| {
            live = reg.live(id).is_some();
            live.then(|| f(&mut reg.briefs))
        });
        live
    }

    /// Forgets an ended session's brief.
    pub(crate) fn remove_brief(&self, id: &str) {
        self.with(|reg| {
            reg.launches.remove(id);
            if reg.briefs.remove(id) {
                self.save_briefs(reg);
            }
        });
    }

    /// Carries out what the book wants. Never blocks: what takes a while
    /// runs in a task of its own.
    pub fn carry_out(self: &Arc<Self>, actions: Vec<Action>) {
        self.unmark_linked();
        for action in actions {
            match action {
                Action::Announce { session } => self.announce_brief(&session),
                Action::Write { session, part } => self.queue_write(session, part),
                Action::ExpectPickup { session, key, ready } => self.expect_pickup(session, key, ready),
                Action::LookUp { session, keys, source, under } => {
                    tokio::spawn(self.clone().look_up(session, keys, source, under));
                }
            }
        }
    }

    /// A session without a brief (any more) is announced with an empty one.
    fn announce_brief(&self, id: &str) {
        self.with(|reg| {
            if reg.live(id).is_some() {
                let brief = reg.briefs.info(id).map(|b| self.shown(reg, b));
                let brief = brief.unwrap_or_else(|| BriefInfo { session: id.into(), ..BriefInfo::default() });
                let _ = self.events.send(Event::Brief { brief });
            }
        });
    }

    /// The briefs of the live sessions.
    pub(crate) fn briefs(&self) -> Vec<BriefInfo> {
        self.with(|reg| reg.briefs.all().into_iter().filter(|b| reg.live(&b.session).is_some()).map(|b| self.shown(reg, b)).collect())
    }

    /// While Apple's model can't be used, what waits for it isn't on its way.
    fn shown(&self, reg: &Registry, brief: BriefInfo) -> BriefInfo {
        let out = reg.briefs.writer() == BriefWriter::Apple && self.apple_is_out();
        BriefInfo { writing: brief.writing && !out, ..brief }
    }

    /// The user unlinks the session's issue; false if there is no such session.
    pub(crate) fn unlink_issue(self: &Arc<Self>, id: &str) -> bool {
        self.change_brief_of(id, |book| book.unlink(id))
    }

    /// Links the issue suggested for the session, if it's still open: it's
    /// read again first. False if there is no such session.
    pub(crate) async fn accept_suggestion(self: &Arc<Self>, id: &str) -> bool {
        let suggested = self.with(|reg| Some((reg.briefs.suggestion(id)?.key.clone(), reg.place_of(id)?)));
        let Some((key, place)) = suggested else {
            return self.with(|reg| reg.live(id).is_some());
        };
        let at = now_ms();
        let issue = self.read_issue(&place, &key).await.ok().flatten();
        self.change_brief_of(id, |book| book.accept(id, &key, issue, at))
    }

    /// The session doesn't work on the issue suggested for it; false if there
    /// is no such session.
    pub(crate) fn dismiss_suggestion(self: &Arc<Self>, id: &str) -> bool {
        self.change_brief_of(id, |book| book.dismiss(id))
    }

    /// Reads the session's issue again and has everything written anew, in
    /// the background; false if there is no such session.
    pub(crate) fn refresh_brief(self: &Arc<Self>, id: &str) -> bool {
        let live = self.with(|reg| reg.live(id).is_some());
        if live {
            let (svc, id) = (self.clone(), id.to_string());
            tokio::spawn(async move {
                svc.reread_linked(&id).await;
                svc.change_brief_of(&id, |book| book.refresh(&id));
            });
        }
        live
    }
}

// ---- issues ----

impl Service {
    /// The web address of the repository session `id` works in now.
    pub async fn repo_address(&self, id: &str) -> Option<String> {
        let folder = self.with(|reg| reg.live(id).map(|s| s.agent_cwd.clone().unwrap_or_else(|| s.cwd.clone())))?;
        repo_address(&self.work.tools, &folder).await
    }

    /// The open issues of a workspace's project.
    pub async fn list_issues(self: &Arc<Self>, workspace: &str) -> IssueList {
        let place = self.with(|reg| reg.workspaces.iter().find(|w| w.id == workspace).map(Place::of));
        let at = now_ms();
        let read = async {
            let access = &self.work.access;
            let place = place.ok_or(IssueProblem::NoProject)?;
            let tracker = place.tracker();
            let (issues, more) = tracker.list(access, &tracker.detect(access, &place.folder).await?).await?;
            Ok((place, issues, more))
        };
        let (issues, more, problem) = match read.await {
            Ok((place, issues, more)) => {
                if place.source == IssueSource::Github {
                    self.tool_answered();
                }
                if !more {
                    self.feed_list(workspace, place, &issues, at);
                }
                (issues, more, None)
            }
            Err(p) => (vec![], false, Some(p)),
        };
        IssueList { workspace: workspace.to_string(), issues, more, problem }
    }

    /// The briefs follow the workspace's complete list of open issues, as of
    /// `at`. A linked issue that isn't open or closed as the list has it is
    /// read again.
    fn feed_list(self: &Arc<Self>, workspace: &str, place: Place, issues: &[IssueInfo], at: u64) {
        let mut again = vec![];
        self.change_briefs(|reg| {
            let actions;
            (actions, again) = reg.briefs.listed(issues, &reg.sessions_in(workspace), at);
            (!actions.is_empty()).then_some(actions)
        });
        if again.is_empty() {
            return;
        }
        let (svc, workspace) = (self.clone(), workspace.to_string());
        tokio::spawn(async move {
            for key in again {
                svc.reread(&(workspace.clone(), key), &place, Some(Duration::ZERO)).await;
            }
        });
    }

    async fn read_from(&self, tracker: &dyn Tracker, project: &Project, key: &str) -> Result<Option<IssueDetails>, IssueProblem> {
        tracker.read(&self.work.access, project, key).await.inspect_err(|e| eprintln!("rlyehd: read {key}: {e:?}"))
    }

    /// Issue `key` of the project there; `Ok(None)` if there is none.
    async fn read_issue(&self, place: &Place, key: &str) -> Result<Option<IssueDetails>, IssueProblem> {
        let tracker = place.tracker();
        let project = tracker.detect(&self.work.access, &place.folder).await?;
        self.read_from(&*tracker, &project, key).await
    }

    async fn look_up(self: Arc<Self>, id: String, keys: Vec<String>, source: Source, under: Option<String>) {
        let (nr, at) = (self.with(|reg| reg.briefs.begin(&id, source, &keys)), now_ms());
        let found = self.find(&id, &keys, source, under.as_deref()).await;
        let (source, answer) = found.unwrap_or((source, Answer::Failed));
        self.change_briefs(|reg| {
            reg.live(&id)?;
            let taken = matches!(&answer, Answer::Issue(d) if reg.taken(&id, &d.issue.key));
            let (source, answer) = match source {
                // Another session has it, maybe only since the lookup began.
                Source::Folder if taken => (source, Answer::Nothing),
                // The message then only mentions it. (Beside an open issue, a
                // task never does more than suggest.)
                Source::Task if taken && reg.open_issue(&id).is_none() => (Source::Mention, answer),
                _ => (source, answer),
            };
            Some(reg.briefs.answered(&id, nr, source, answer, at))
        });
    }

    /// What `keys` say the session works on: an open sub-issue of `under`,
    /// else the first open issue, and what that comes from. In a message, one
    /// that another session has comes after all others. An error if one of
    /// them can't be read, as the next best could be the wrong one.
    ///
    /// The issue the session has may be closed by now, say by a merge. So
    /// it's read again before another one is only suggested beside it.
    async fn find(self: &Arc<Self>, id: &str, keys: &[String], source: Source, under: Option<&str>) -> Result<(Source, Answer), IssueProblem> {
        let nothing = Ok((source, Answer::Nothing));
        let place = self.with(|reg| reg.place_of(id).filter(|_| !reg.is_settled(id, keys, source, self.work.reread)));
        let Some(place) = place else { return nothing };
        let tracker = place.tracker();
        let project = match tracker.detect(&self.work.access, &place.folder).await {
            Ok(p) => p,
            Err(IssueProblem::NoProject) => return nothing,
            Err(e) => return Err(e),
        };
        let mut short: Vec<String> = vec![];
        for key in keys.iter().take(MAX_KEYS).filter_map(|k| tracker.short_key(&project, k)) {
            if !short.contains(&key) {
                short.push(key);
            }
        }
        let is_own = |key: &String| under == Some(key.as_str());
        // A message is about every issue it names, a prompt or a folder says
        // to work on the first one.
        let names = |linked: &String| if source == Source::Task { short.contains(linked) } else { short.first() == Some(linked) };

        let mut linked = self.with(|reg| reg.open_issue(id));
        let mut sure = true;
        if let Some(l) = linked.as_ref().filter(|_| source != Source::Mention) {
            let another = short.iter().any(|k| k != l && !is_own(k)) || self.with(|reg| reg.briefs.suggestion(id).is_some());
            // What the user says to work on is the issue, closed or not.
            if another && (source == Source::Task || !names(l)) && !short.iter().all(is_own) {
                sure = self.reread_to_replace(id).await;
                linked = self.with(|reg| reg.open_issue(id));
            }
        }
        if linked.as_ref().is_some_and(names) {
            return if sure { Ok((source, Answer::Stays)) } else { Err(IssueProblem::Failed) };
        }

        let is_taken = |key: &&String| source == Source::Task && self.with(|reg| reg.taken(id, key));
        let (taken, free): (Vec<_>, Vec<_>) = short.iter().filter(|k| !is_own(k)).partition(is_taken);
        for group in [free, taken] {
            let mut first = None;
            for key in group {
                let Some(d) = self.read_from(&*tracker, &project, key).await?.filter(|d| d.issue.open) else { continue };
                if under.is_none() || d.parent.as_deref() == under {
                    return Ok((source, Answer::Issue(d)));
                }
                first.get_or_insert(d);
            }
            if let Some(d) = first {
                return Ok((source, Answer::Issue(d)));
            }
        }
        // The sender's own issue only says what the task is a part of.
        if let Some(key) = short.iter().find(|k| is_own(k)).filter(|_| linked.is_none()) {
            let own = self.read_from(&*tracker, &project, key).await?.filter(|d| d.issue.open);
            return Ok((Source::Mention, own.map_or(Answer::Nothing, Answer::Issue)));
        }
        nothing
    }

    /// Reads an issue in a brief again, for every session of its workspace
    /// that has it linked or suggested. `every`: see `Reads::begin`. False: it
    /// wasn't, or couldn't be read.
    async fn reread(self: &Arc<Self>, issue: &IssueId, place: &Place, every: Option<Duration>) -> bool {
        if !lock(&self.work.rereads).begin(issue, every) {
            return false;
        }
        let _over = AtEnd(|| lock(&self.work.rereads).end(issue));
        let (workspace, key) = issue;
        let at = now_ms();
        let Ok(details) = self.read_issue(place, key).await else { return false };
        self.change_briefs(|reg| Some(reg.reread(workspace, key, &details?, at)));
        true
    }

    /// An issue in the session's brief, for `reread`.
    fn issue_of(&self, id: &str, key: impl FnOnce(&BriefBook) -> Option<String>) -> Option<(IssueId, Place)> {
        self.with(|reg| Some(((workspace_of(reg.live(id)?).to_string(), key(&reg.briefs)?), reg.place_of(id)?)))
    }

    /// After a change of the workspace's source: the sessions' issues go, and
    /// their folders may name new ones.
    pub(crate) fn forget_issues(&self, reg: &mut Registry, workspace: &str) -> Vec<Action> {
        let mut actions = vec![];
        for id in reg.sessions_in(workspace) {
            actions.extend(reg.briefs.forget_issue(&id));
            let key = reg.folder_issue(&id);
            actions.extend(reg.briefs.folder(&id, key.as_deref()));
        }
        self.save_briefs(reg);
        actions
    }

    /// Reads the session's linked issue again, as the user asks for it.
    async fn reread_linked(self: &Arc<Self>, id: &str) {
        if let Some((issue, place)) = self.issue_of(id, |book| Some(book.issue(id)?.key.clone())) {
            self.reread(&issue, &place, None).await;
        }
    }

    /// Before a lookup may replace the session's linked issue: reads that one
    /// again, unless it was read just now. False: whether it's still open
    /// isn't known.
    async fn reread_to_replace(self: &Arc<Self>, id: &str) -> bool {
        let every = REREAD_TO_REPLACE.min(self.work.reread);
        if !self.with(|reg| reg.read_before(id, every)) {
            return true;
        }
        match self.issue_of(id, |book| Some(book.issue(id)?.key.clone())) {
            Some((issue, place)) => self.reread(&issue, &place, Some(every)).await,
            None => true,
        }
    }

    /// What the end of a turn brings up to date, one after the other: the
    /// issues in the brief, if they were last read, or tried, long enough ago;
    /// the task, if its lookup had no answer; and the session's folder.
    pub(crate) fn after_turn(self: &Arc<Self>, id: &str) {
        let (svc, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            let every = svc.work.reread;
            for (key, at) in svc.with(|reg| reg.briefs.issues_shown(&id)) {
                if let Some((issue, place)) = svc.issue_of(&id, |_| Some(key)).filter(|_| is_older(at, every)) {
                    svc.reread(&issue, &place, Some(every)).await;
                }
            }
            if let Some((keys, under)) = svc.with(|reg| reg.briefs.retry(&id)) {
                svc.clone().look_up(id.clone(), keys, Source::Task, under).await;
            }
            svc.look_at_folder(&id).await;
            svc.look_at_pulls(Some(&id)).await;
        });
    }

    /// If the session has no open issue: the one its folder is named for, at
    /// most every five minutes.
    pub(crate) async fn look_at_folder(self: &Arc<Self>, id: &str) {
        let key = self.with(|reg| {
            // Its own closed issue is read again as any linked one.
            let is_known = |key: &String| reg.briefs.issue(id).is_some_and(|i| i.open || i.key == *key);
            reg.folder_issue(id).filter(|key| !is_known(key) && !reg.briefs.folder(id, Some(key)).is_empty())
        });
        let Some(folder) = key.map(|key| (id.to_string(), key)) else { return };
        if !lock(&self.work.folders).begin(&folder, Some(self.work.reread)) {
            return;
        }
        let _over = AtEnd(|| lock(&self.work.folders).end(&folder));
        self.clone().look_up(id.to_string(), vec![folder.1.clone()], Source::Folder, None).await;
    }

    /// The user dropped issue `key` on the session: links it, and types the
    /// tracker's phrase. `unsent`: its prompt holds text not sent yet.
    /// `replace`: the open issue whose place it takes, as the user saw it.
    /// `Ok`, `Blocked`, or an error; without `Ok` the issue isn't linked, and
    /// the one it was to replace still is.
    pub async fn start_issue(self: &Arc<Self>, id: &str, key: &str, unsent: bool, replace: Option<&str>) -> Response {
        // Lives until this is over, however it ends.
        let start = self.with(|reg| reg.mark_start(id));
        let unsent = || unsent || start.typed.load(Ordering::Relaxed);
        // The issue it has may be closed by now, say by a merge.
        let stale = REREAD_TO_REPLACE.min(self.work.reread);
        if self.with(|reg| reg.blocking_issue(id, key, replace).is_some() && reg.read_before(id, stale)) {
            self.reread_linked(id).await;
        }
        let first = self.with(|reg| {
            let s = reg.may_start(id, key, unsent(), replace)?;
            Ok::<_, Box<Response>>((s.name.clone(), s.socket.clone(), reg.place_of(id).unwrap_or_default()))
        });
        let (name, socket, place) = match first {
            Ok(s) => s,
            Err(answer) => return *answer,
        };
        let at = now_ms();
        let details = match self.read_dropped(&place, key).await {
            Ok(d) => d,
            Err(answer) => return *answer,
        };
        let phrase = place.tracker().phrase(&details.issue);
        let key = details.issue.key.clone();
        let cannot_type = |why: String| bad_request(format!("cthux couldn't type into {name}: {why}."));
        // Before the check, as it may take a while too.
        let conn = match spawn::connect_to_type(&socket).await {
            Ok(conn) => conn,
            Err(why) => return cannot_type(why),
        };
        let dropped = Instant::now();
        // Meanwhile another drop, a prompt or a question may have come, or the
        // user has typed. Linked under the same lock, so that a second drop
        // finds it; typed right after it.
        let linked = self.with(|reg| {
            if reg.place_of(id).as_ref() != Some(&place) {
                return Err(Box::new(bad_request(SOURCE_CHANGED.into())));
            }
            reg.may_start(id, &key, unsent(), replace)?;
            let before = replace.and_then(|_| reg.briefs.link_before(id));
            if reg.briefs.issue(id).is_some_and(|i| replace == Some(i.key.as_str())) {
                // As the user does it, so that its folder doesn't bring it
                // back. What that asks for is about to be out of date.
                reg.briefs.unlink(id);
            }
            let actions = reg.briefs.found(id, Source::Drop, Some(details), at);
            self.save_briefs(reg);
            // Before it's typed: the prompt may be back sooner than we are.
            reg.pickups.insert(id.to_string(), dropped);
            // Until that is over, the session can't become an orchestrator.
            start.typing.store(true, Ordering::Relaxed);
            Ok::<_, Box<Response>>((actions, before))
        });
        let before = match linked {
            Ok((actions, before)) => {
                self.carry_out(actions);
                before
            }
            Err(answer) => return *answer,
        };
        // The Return follows the text even if the session isn't idle any more
        // by then: the text is there already, and a prompt from elsewhere
        // can't lead to a dialog within that moment.
        let sent = spawn::type_and_send(conn, &phrase).await;
        start.typing.store(false, Ordering::Relaxed);
        if let Err(why) = sent {
            self.change_briefs(|reg| {
                reg.pickups.remove(id);
                // Unless it has changed since: the user may have unlinked it.
                let linked = reg.briefs.issue(id).is_some_and(|i| i.key == key);
                Some(match before {
                    Some(before) if linked => reg.briefs.put_back_link(id, before),
                    _ => reg.briefs.cancel_drop(id, &key),
                })
            });
            return cannot_type(why);
        }
        self.expect_pickup(id.to_string(), key, dropped);
        Response::Ok
    }

    /// Types the user's verdict on the finished work `number` into session
    /// `id`, and closes the work. `unsent`: its prompt holds text not sent
    /// yet. `Ok`, `Blocked`, or an error; without `Ok` the work stays.
    pub async fn send_verdict(self: &Arc<Self>, id: &str, number: u64, text: &str, unsent: bool) -> Response {
        let waits = |s: &SessionInfo| s.asked.iter().any(|q| q.number == number && !q.steps.is_empty());
        let sent = self.type_reply(id, ("signoff", waits), text, MAX_VERDICT, unsent).await;
        if sent == Response::Ok {
            self.dismiss_question(id, Some(number));
        }
        sent
    }

    /// Types the user's answer to the questions `numbers` into session `id`,
    /// or, without numbers, to its plain-text question `asked`, and closes
    /// them. Otherwise as `send_verdict`.
    pub async fn send_answer(self: &Arc<Self>, id: &str, numbers: &[u64], asked: Option<&str>, text: &str, unsent: bool) -> Response {
        let waits = |s: &SessionInfo| match numbers {
            // Another one may have taken its place since the user read it.
            [] => s.question.as_ref().is_some_and(|q| Some(q.text.as_str()) == asked),
            _ => numbers.iter().all(|&n| s.asked.iter().any(|q| q.number == n && q.steps.is_empty() && q.stage != AskedStage::Writing)),
        };
        let sent = self.type_reply(id, ("answer", waits), text, MAX_ANSWER, unsent).await;
        if sent == Response::Ok {
            if numbers.is_empty() {
                self.dismiss_question(id, None);
            }
            for &n in numbers {
                self.dismiss_question(id, Some(n));
            }
        }
        sent
    }

    /// Types what the user replies to session `id` as one line, if the
    /// session still waits for it. `what`: its name for the user, and that
    /// check. Unlike an issue, also into an orchestrator: the user answers it.
    async fn type_reply(self: &Arc<Self>, id: &str, what: (&str, impl Fn(&SessionInfo) -> bool), text: &str, max: usize, unsent: bool) -> Response {
        let (name, waits) = what;
        let start = self.with(|reg| reg.mark_start(id));
        let may_send = |reg: &Registry| {
            let Some(s) = reg.live(id) else { return Err(Box::new(bad_request(format!("no session {id:?}")))) };
            if !waits(s) {
                return Err(Box::new(bad_request(format!("{} doesn't wait for this {name} any more.", s.name))));
            }
            match reg.cannot_prompt(id, unsent || start.typed.load(Ordering::Relaxed)) {
                Some(blocked) => Err(Box::new(Response::Blocked { blocked })),
                None => Ok((s.name.clone(), s.socket.clone())),
            }
        };
        let line = clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            return bad_request(format!("The {name} is empty."));
        }
        if line.chars().count() > max {
            return bad_request(format!("The {name} is too long: at most {max} characters are possible."));
        }
        match self.type_line(&start, line, may_send).await {
            Ok(()) => Response::Ok,
            Err(answer) => *answer,
        }
    }

    /// Types `line` into a session and sends it, as long as `may_type`, which
    /// returns the session's name and socket, lets it. Err: the answer that
    /// says why it wasn't. `start`: the session's mark for this.
    pub(crate) async fn type_line(
        &self,
        start: &Start,
        mut line: String,
        may_type: impl Fn(&Registry) -> Result<(String, PathBuf), Box<Response>>,
    ) -> Result<(), Box<Response>> {
        // Else Return picks a file from the menu that Claude opens at an `@`,
        // or only starts a new line after a `\`.
        if line.ends_with('\\') || line.rsplit(' ').next().is_some_and(|word| word.contains('@')) {
            line.push(' ');
        }
        let (name, socket) = self.with(|reg| may_type(reg))?;
        let cannot_type = |why: String| Box::new(bad_request(format!("cthux couldn't type into {name}: {why}.")));
        let conn = spawn::connect_to_type(&socket).await.map_err(cannot_type)?;
        // Again, as connecting took a while.
        self.with(|reg| {
            may_type(reg)?;
            // Until that is over, nothing else is typed there.
            start.typing.store(true, Ordering::Relaxed);
            Ok::<_, Box<Response>>(())
        })?;
        let sent = spawn::type_and_send(conn, &line).await;
        start.typing.store(false, Ordering::Relaxed);
        sent.map_err(cannot_type)
    }

    /// The issue the user dropped, which is open; else the answer that says
    /// why it can't be started.
    async fn read_dropped(&self, place: &Place, key: &str) -> Result<IssueDetails, Box<Response>> {
        Err(Box::new(match self.read_issue(place, key).await {
            Ok(Some(d)) if d.issue.open => return Ok(d),
            Ok(Some(_)) => Response::Blocked { blocked: Blocked::NotOpen },
            Ok(None) => bad_request(format!("Couldn't read {key}.")),
            Err(why) => bad_request(format!("Couldn't read {key}. {}", place.tracker().advice(why))),
        }))
    }

    /// The user dropped issue `key` on the empty canvas, or on a session
    /// `parent` to get a child: a new session of the workspace, named for the
    /// issue and linked to it, whose agent starts with the tracker's phrase.
    /// Without a `parent`, a sub-issue goes under the session that works on
    /// its parent issue. If `parent` decides for a session that has the issue
    /// already, that one is the answer, unless the user wants another one
    /// `anyway`. With the sub-issues `lead`, which start below it next, it is
    /// an orchestrator. Without `Created`, there is no session.
    pub(crate) async fn create_for_issue(
        self: &Arc<Self>,
        workspace: &str,
        key: &str,
        position: Option<Pos>,
        parent: Option<&str>,
        anyway: bool,
        lead: &[String],
    ) -> Response {
        let found = self.with(|reg| reg.workspaces.iter().find(|w| w.id == workspace).cloned());
        let Some(ws) = found else { return bad_request(format!("no workspace {workspace:?}")) };
        let mut parent_name = None;
        if let Some(p) = parent {
            parent_name = self.with(|reg| reg.name_in(workspace, p));
            if parent_name.is_none() {
                return bad_request("The session it was to be a child of has ended.".into());
            }
        }
        let at = now_ms();
        let place = Place::of(&ws);
        if !lead.is_empty() {
            let tracker = place.tracker();
            // They end up in a prompt. Why there is no project, `read_dropped` says.
            if let Ok(p) = tracker.detect(&self.work.access, &place.folder).await {
                if let Some(key) = lead.iter().find(|k| tracker.short_key(&p, k).as_ref() != Some(*k)) {
                    return bad_request(format!("{key} isn't an issue of this workspace."));
                }
            }
        }
        let details = match self.read_dropped(&place, key).await {
            Ok(d) => d,
            Err(answer) => return *answer,
        };
        // As things are now: reading the issue took a while.
        let below = self.with(|reg| {
            if reg.workspaces.iter().any(|w| w.id == workspace && Place::of(w) != place) {
                return Err(bad_request(SOURCE_CHANGED.into()));
            }
            let Some(p) = parent else {
                return Ok(details.parent.as_deref().and_then(|i| reg.only_one_on(workspace, i)));
            };
            if reg.live(p).is_none() {
                return Err(bad_request(format!("{} has ended.", parent_name.unwrap_or_default())));
            }
            match reg.already_on(p, &details.issue.key).filter(|_| !anyway) {
                Some(s) => {
                    let blocked = Blocked::AlreadyOn { session: s.id.clone(), name: s.name.clone(), issue: details.issue.clone() };
                    Err(Response::Blocked { blocked })
                }
                None => Ok(Some(p.to_string())),
            }
        });
        let parent = match below {
            Ok(parent) => parent,
            Err(answer) => return answer,
        };
        let wanted = issue_session_name(&ws.name, &details.issue.key);
        let mut name = wanted.clone();
        let res = loop {
            match self.reserve(&name) {
                Ok(res) => break res,
                // Another one may take the free name first: then from the start.
                Err(free) => name = if name == wanted { free } else { wanted.clone() },
            }
        };
        let tracker = place.tracker();
        let prompt = if lead.is_empty() { tracker.phrase(&details.issue) } else { tracker.lead_phrase(&details.issue, lead) };
        let new = NewSession {
            name,
            agent: Agent::Claude,
            cwd: ws.folder,
            workspace: ws.id,
            parent,
            position,
            orchestrator: !lead.is_empty(),
            answers: false,
            instructions: None,
            prompt: Some(prompt),
            issue: Some(Dropped { details, at }),
        };
        start_session(self, res, new).await
    }

    /// Links a session just added to the issue it was launched with. The
    /// actions are for `carry_out`, once the lock is released.
    pub(crate) fn link_launched(&self, reg: &mut Registry, id: &str, Dropped { details, at }: Dropped) -> Vec<Action> {
        reg.launches.insert(id.to_string(), details.issue.key.clone());
        let actions = reg.briefs.found(id, Source::Drop, Some(details), at);
        self.save_briefs(reg);
        actions
    }

    /// Unless a prompt or `Working` comes in time (`feed` then takes the drop
    /// out of `pickups`), the brief says that the session didn't start.
    fn expect_pickup(self: &Arc<Self>, id: String, key: String, dropped: Instant) {
        let svc = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(svc.work.pickup).await;
            svc.change_briefs(|reg| {
                if reg.pickups.get(&id) != Some(&dropped) {
                    return None;
                }
                reg.pickups.remove(&id);
                reg.live(&id)?;
                reg.briefs.issue(&id).filter(|i| i.key == key)?;
                Some(reg.briefs.picked_up(&id, false))
            });
        });
    }
}

// ---- writers ----

impl Service {
    fn queue_write(self: &Arc<Self>, session: String, part: Part) {
        self.queue_job(Job::Session(session, part));
    }

    pub(crate) fn queue_job(self: &Arc<Self>, job: Job) {
        if lock(&self.work.queue).push(job) {
            tokio::spawn(self.clone().write_queued());
        }
    }

    /// What was asked for and not answered: before a restart, or while the
    /// writer wasn't available.
    fn queue_unfinished(self: &Arc<Self>) {
        for (session, part) in self.with(|reg| reg.briefs.unfinished()) {
            self.queue_write(session, part);
        }
    }

    async fn write_queued(self: Arc<Self>) {
        loop {
            let next = lock(&self.work.queue).pop();
            let Some(job) = next else { return };
            let svc = self.clone();
            // A task of its own: a panic there doesn't end the queue.
            let _ = tokio::spawn(async move {
                match job {
                    Job::Session(id, part) => svc.write_part(&id, part).await,
                    Job::Sub(issue) => svc.write_sub(issue).await,
                }
            })
            .await;
        }
    }

    /// Has the chosen writer write `part`, if the session still wants it.
    async fn write_part(self: &Arc<Self>, id: &str, part: Part) {
        if self.writer_stays_out().await {
            // Still wanted; written when the model is back.
            return;
        }
        let start = self.with(|reg| {
            reg.live(id)?;
            if !reg.briefs.unfinished().iter().any(|(s, p)| s == id && *p == part) {
                return None;
            }
            let by = reg.briefs.writer();
            let material = reg.briefs.material(id, part, writer::max_chars(by))?;
            let has_issue = reg.briefs.issue(id).is_some();
            let (generation, actions) = reg.briefs.started(id);
            Some((by, material, has_issue, generation, actions))
        });
        let Some((by, material, has_issue, generation, actions)) = start else { return };
        self.carry_out(actions);
        let result = match self.write_with(by, part, has_issue, material).await {
            Ok(w) => Ok(w),
            // No failure of this brief, and no reason to ask Claude.
            Err(WriteError::Unavailable(why)) if by == BriefWriter::Apple => {
                self.carry_out(self.with(|reg| reg.briefs.put_back(id, part, generation)));
                self.set_apple_problem(Some(why));
                return;
            }
            Err(e) => {
                eprintln!("rlyehd: write the brief of session {id}: {e:?}");
                Err(())
            }
        };
        self.change_briefs(|reg| Some(reg.briefs.written(id, part, generation, result, by, now_ms())));
    }

    /// The chosen writer is Apple's model, and a new check says as well that
    /// it can't be used.
    pub(crate) async fn writer_stays_out(self: &Arc<Self>) -> bool {
        if !self.writer_is_out() {
            return false;
        }
        self.check_apple().await;
        self.writer_is_out()
    }

    /// As far as known.
    pub(crate) fn writer_is_out(&self) -> bool {
        self.brief_settings_known().writer == BriefWriter::Apple && self.apple_is_out()
    }

    pub(crate) async fn write_with(self: &Arc<Self>, by: BriefWriter, part: Part, has_issue: bool, material: String) -> Result<Written, WriteError> {
        let svc = self.clone();
        let write = async move { svc.work.writers.write(by, part, has_issue, &material).await };
        // A task of its own: a panic there is a failure like any other. Its
        // message isn't passed on to the failure, but Rust's default hook
        // still prints it to rlyehd's log.
        let written = tokio::spawn(write).await;
        written.unwrap_or_else(|_| Err(WriteError::Failed("the writer panicked".into())))
    }

    /// The settings as far as known; a check of Apple's model follows, whose
    /// news come as `Event::BriefSettingsChanged`.
    pub(crate) fn brief_settings(self: &Arc<Self>) -> BriefSettings {
        self.check_apple_later();
        self.brief_settings_known()
    }

    fn brief_settings_known(&self) -> BriefSettings {
        let writer = self.with(|reg| reg.briefs.writer());
        BriefSettings { writer, apple_problem: lock(&self.work.apple_problem).clone() }
    }

    /// The user's choice; the only way to the paid writer. What the last one
    /// left out is written now, everything else when it's next due.
    pub(crate) fn set_brief_writer(self: &Arc<Self>, writer: BriefWriter) {
        // What the last writer was to write, and what this one is.
        let mut waiting = self.with(|reg| reg.briefs.unfinished());
        let changed = self.with(|reg| {
            let changed = reg.briefs.set_writer(writer);
            if changed {
                self.save_briefs(reg);
                waiting.extend(reg.briefs.unfinished());
            }
            changed
        });
        if changed {
            self.announce_brief_settings();
            self.announce_waiting(waiting);
            self.queue_unfinished();
        }
    }

    /// Whether a brief that waits for its writer is on its way has changed.
    fn announce_waiting(&self, waiting: Vec<(String, Part)>) {
        for id in waiting.into_iter().map(|(id, _)| id).collect::<BTreeSet<_>>() {
            self.announce_brief(&id);
        }
    }

    fn announce_brief_settings(&self) {
        let _ = self.events.send(Event::BriefSettingsChanged { settings: self.brief_settings_known() });
    }

    fn apple_is_out(&self) -> bool {
        lock(&self.work.apple_problem).is_some()
    }

    async fn check_apple(self: &Arc<Self>) {
        let problem = self.work.writers.apple_problem().await;
        self.set_apple_problem(problem);
    }

    /// In the background, unless a check runs already.
    pub(crate) fn check_apple_later(self: &Arc<Self>) {
        if self.work.checking.swap(true, Ordering::Relaxed) {
            return;
        }
        let svc = self.clone();
        tokio::spawn(async move {
            let _over = AtEnd(|| svc.work.checking.store(false, Ordering::Relaxed));
            svc.check_apple().await;
        });
    }

    pub(crate) fn set_apple_problem(self: &Arc<Self>, problem: Option<String>) {
        let out = problem.is_some();
        let changed = {
            let mut known = lock(&self.work.apple_problem);
            let changed = *known != problem;
            *known = problem;
            changed
        };
        if changed {
            self.announce_brief_settings();
            self.announce_waiting(self.with(|reg| reg.briefs.unfinished()));
            if !out {
                self.queue_unfinished();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_rules() {
        let job = |id: &str, part| Job::Session(id.to_string(), part);
        let mut q = Queue::default();
        assert_eq!(q.pop(), None);
        // The first one starts the work, the others only wait.
        assert!(q.push(job("a", Part::About)));
        assert!(!q.push(job("a", Part::About)), "waits already");
        assert!(!q.push(job("a", Part::Done)));
        assert!(!q.push(job("b", Part::About)));
        // One at a time, in order.
        assert_eq!(q.pop(), Some(job("a", Part::About)));
        // Pushed while it runs: again, once, after the others.
        assert!(!q.push(job("a", Part::About)));
        assert!(!q.push(job("a", Part::About)));
        assert_eq!(q.pop(), Some(job("a", Part::Done)));
        assert_eq!(q.pop(), Some(job("b", Part::About)));
        assert_eq!(q.pop(), Some(job("a", Part::About)));
        assert_eq!(q.pop(), None);
        // Worked off: the next one starts it again.
        assert!(q.push(job("a", Part::About)));
        assert_eq!(q.pop(), Some(job("a", Part::About)));
    }
    #[test]
    fn sub_issues_wait_for_all_sessions() {
        let sub = |key: &str| Job::Sub(("w".into(), key.into()));
        let mut q = Queue::default();
        assert!(q.push(sub("#1")));
        assert!(!q.push(sub("#2")));
        assert!(!q.push(sub("#2")), "waits already");
        assert!(!q.push(Job::Session("a".into(), Part::About)));
        assert_eq!(q.pop(), Some(Job::Session("a".into(), Part::About)));
        assert_eq!(q.pop(), Some(sub("#1")));
        assert_eq!(q.pop(), Some(sub("#2")));
        assert_eq!(q.pop(), None);
    }
}
