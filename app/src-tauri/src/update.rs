//! cthux updating itself: what is known and under way, and when to look.
//! Where the versions come from is behind `Source`.

use serde::Serialize;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// An `Err` is a sentence for the user.
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

pub trait Source: Send + Sync + 'static {
    fn check(&self) -> Answer<Option<Available>>;
    /// Loads and verifies what the last `check` found, if that is `version`.
    /// `progress`: percent, None if the size isn't known.
    fn load(&self, version: &str, progress: Box<dyn Fn(Option<u8>) + Send + Sync>) -> Answer<Vec<u8>>;
    fn install(&self, package: Vec<u8>) -> Answer<()>;
    fn restart(&self);
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Available {
    pub version: String,
    pub notes: String,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Check {
    Idle,
    Checking,
    Done,
    Failed { why: String },
}

#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Install {
    Idle,
    Loading { percent: Option<u8> },
    Installing,
    Failed { why: String },
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct UpdateState {
    pub current: String,
    pub supported: bool,
    pub available: Option<Available>,
    pub check: Check,
    pub install: Install,
}

const EVERY: Duration = Duration::from_secs(15 * 60);
const AFTER_AN_ANSWER: Duration = Duration::from_secs(24 * 60 * 60);
const AFTER_A_FAILURE: Duration = Duration::from_secs(60 * 60);

/// By the wall clock, so that time asleep counts.
pub fn due(now: SystemTime, answered: Option<SystemTime>, failed: Option<SystemTime>) -> bool {
    // A time in the future: the clock was set back.
    let passed = |since, wait| now.duration_since(since).map_or(true, |d| d >= wait);
    match (failed, answered) {
        (Some(failed), _) => passed(failed, AFTER_A_FAILURE),
        (None, Some(answered)) => passed(answered, AFTER_AN_ANSWER),
        (None, None) => true,
    }
}

#[derive(Debug, PartialEq)]
pub enum Feed {
    Release,
    At(String),
}

/// Where this build gets its updates; None: it doesn't update itself.
pub fn feed(in_applications: bool, own_home: bool, debug: bool, url: Option<&str>) -> Option<Feed> {
    if debug {
        url.map(|u| Feed::At(u.to_string()))
    } else {
        (in_applications && !own_home).then_some(Feed::Release)
    }
}

/// The wall clock; a test moves its own.
type Clock = Arc<dyn Fn() -> SystemTime + Send + Sync>;

type Watcher = Box<dyn Fn(UpdateState) -> bool + Send>;

struct Inner {
    state: UpdateState,
    source: Option<Arc<dyn Source>>,
    watcher: Option<Watcher>,
    clock: Clock,
    /// The last check that got an answer.
    answered: Option<SystemTime>,
    /// The last check, if it got none.
    failed: Option<SystemTime>,
    /// What a check found while an update was under way.
    later: Option<Option<Available>>,
    checks: u64,
    /// Counts the installs, so that a cancelled one isn't heard any more.
    run: u64,
    loading: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Inner {
    fn updating(&self) -> bool {
        matches!(self.state.install, Install::Loading { .. } | Install::Installing)
    }

    fn tell(&mut self) {
        if self.watcher.as_ref().is_some_and(|on| !on(self.state.clone())) {
            self.watcher = None;
        }
    }

    fn set_install(&mut self, install: Install) {
        if self.state.install != install {
            self.state.install = install;
            // The offer stands still while an update runs, and catches up after.
            if !self.updating() {
                if let Some(found) = self.later.take() {
                    self.state.available = found;
                }
            }
            self.tell();
        }
    }

    /// Moves run `run` on, if it is still loading: not cancelled, not replaced.
    fn advance(&mut self, run: u64, to: Install) -> bool {
        let current = self.run == run && matches!(self.state.install, Install::Loading { .. });
        if current {
            self.set_install(to);
        }
        current
    }
}

pub struct Updates {
    inner: Mutex<Inner>,
    /// Held while the source is asked, so that it is asked once at a time.
    asking: tokio::sync::Mutex<()>,
}

impl Updates {
    /// Unsupported until `start`.
    pub fn new(current: &str) -> Arc<Updates> {
        let state = UpdateState { current: current.to_string(), supported: false, available: None, check: Check::Idle, install: Install::Idle };
        let inner = Inner { state, source: None, watcher: None, clock: Arc::new(SystemTime::now), answered: None, failed: None, later: None, checks: 0, run: 0, loading: None };
        Arc::new(Updates { inner: Mutex::new(inner), asking: Default::default() })
    }

    /// Checks now, then by the clock.
    pub fn start(self: &Arc<Self>, source: Arc<dyn Source>) {
        self.start_every(source, EVERY, Arc::new(SystemTime::now));
    }

    fn start_every(self: &Arc<Self>, source: Arc<dyn Source>, every: Duration, clock: Clock) {
        {
            let mut inner = self.lock();
            inner.source = Some(source);
            inner.clock = clock;
            inner.state.supported = true;
            inner.tell();
        }
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let now = {
                    let inner = me.lock();
                    due((inner.clock)(), inner.answered, inner.failed)
                };
                if now {
                    me.check().await;
                }
                tokio::time::sleep(every).await;
            }
        });
    }

    /// Tells `on` the state at once and on each change, until it returns false
    /// or another takes its place. It is called under the lock, which keeps the
    /// states in order: it must not call back into `Updates`.
    pub fn watch(&self, on: impl Fn(UpdateState) -> bool + Send + 'static) {
        let mut inner = self.lock();
        inner.watcher = Some(Box::new(on));
        inner.tell();
    }

    /// Returns when the source has answered. Whoever asks while it is being
    /// asked gets that answer.
    pub async fn check(self: &Arc<Self>) {
        let seen = self.lock().checks;
        let _one = self.asking.lock().await;
        let source = {
            let mut inner = self.lock();
            if inner.checks != seen || inner.updating() {
                return;
            }
            let Some(source) = inner.source.clone() else { return };
            inner.state.check = Check::Checking;
            inner.tell();
            source
        };
        let answer = source.check().await;
        let mut inner = self.lock();
        inner.checks += 1;
        match answer {
            Ok(found) => {
                (inner.answered, inner.failed) = (Some((inner.clock)()), None);
                inner.state.check = Check::Done;
                // The question on screen is about the version already known.
                if inner.updating() {
                    inner.later = Some(found);
                } else {
                    inner.state.available = found;
                }
            }
            Err(why) => {
                inner.failed = Some((inner.clock)());
                inner.state.check = Check::Failed { why };
            }
        }
        inner.tell();
    }

    pub fn install(self: &Arc<Self>) {
        let mut inner = self.lock();
        if inner.updating() {
            return;
        }
        let Some(version) = inner.state.available.as_ref().map(|a| a.version.clone()) else { return };
        let Some(source) = inner.source.clone() else { return };
        inner.run += 1;
        inner.set_install(Install::Loading { percent: None });
        inner.loading = Some(tauri::async_runtime::spawn(self.clone().run(source, version, inner.run)));
    }

    async fn run(self: Arc<Self>, source: Arc<dyn Source>, version: String, run: u64) {
        let me = self.clone();
        let progress = move |percent| {
            me.lock().advance(run, Install::Loading { percent });
        };
        let package = match source.load(&version, Box::new(progress)).await {
            Ok(package) => package,
            Err(why) => {
                self.lock().advance(run, Install::Failed { why });
                return;
            }
        };
        if !self.lock().advance(run, Install::Installing) {
            return;
        }
        match source.install(package).await {
            Ok(()) => source.restart(),
            Err(why) => self.lock().set_install(Install::Failed { why }),
        }
    }

    /// Only a load can be stopped: an install under way goes on.
    pub fn cancel(&self) {
        let mut inner = self.lock();
        if matches!(inner.state.install, Install::Loading { .. }) {
            if let Some(load) = inner.loading.take() {
                load.abort();
            }
            inner.set_install(Install::Idle);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::{mpsc, oneshot};

    type Reply<T> = oneshot::Sender<Result<T, String>>;
    type Progress = Box<dyn Fn(Option<u8>) + Send + Sync>;

    enum Asked {
        Check(Reply<Option<Available>>),
        Load(String, Progress, Reply<Vec<u8>>),
        Install(Vec<u8>, Reply<()>),
        Restart,
    }

    /// Hands each call to the test, which answers it when it wants to.
    struct Fake(mpsc::UnboundedSender<Asked>);

    impl Fake {
        fn ask<T: Send + 'static>(&self, call: impl FnOnce(Reply<T>) -> Asked) -> Answer<T> {
            let (tx, rx) = oneshot::channel();
            let _ = self.0.send(call(tx));
            Box::pin(async move { rx.await.unwrap_or_else(|_| Err("no answer".into())) })
        }
    }

    impl Source for Fake {
        fn check(&self) -> Answer<Option<Available>> {
            self.ask(Asked::Check)
        }
        fn load(&self, version: &str, progress: Progress) -> Answer<Vec<u8>> {
            self.ask(|r| Asked::Load(version.to_string(), progress, r))
        }
        fn install(&self, package: Vec<u8>) -> Answer<()> {
            self.ask(|r| Asked::Install(package, r))
        }
        fn restart(&self) {
            let _ = self.0.send(Asked::Restart);
        }
    }

    struct Test {
        updates: Arc<Updates>,
        asked: mpsc::UnboundedReceiver<Asked>,
        states: mpsc::UnboundedReceiver<UpdateState>,
    }

    async fn soon<T>(f: impl Future<Output = Option<T>>) -> T {
        tokio::time::timeout(Duration::from_secs(5), f).await.expect("in time").expect("open")
    }

    fn watched(updates: &Updates) -> mpsc::UnboundedReceiver<UpdateState> {
        let (tx, rx) = mpsc::unbounded_channel();
        updates.watch(move |s| tx.send(s).is_ok());
        rx
    }

    fn v(version: &str) -> Available {
        Available { version: version.into(), notes: "- new".into() }
    }

    impl Test {
        /// Started, with the check of the start still unanswered.
        fn start() -> Test {
            let updates = Updates::new("0.1.0");
            let (tx, asked) = mpsc::unbounded_channel();
            updates.start(Arc::new(Fake(tx)));
            let states = watched(&updates);
            Test { updates, asked, states }
        }

        /// The check of the start found 0.2.0.
        async fn found() -> Test {
            let mut t = Test::start();
            t.check_reply().await.send(Ok(Some(v("0.2.0")))).unwrap();
            t.until(|s| s.check == Check::Done).await;
            t
        }

        async fn next(&mut self) -> Asked {
            soon(self.asked.recv()).await
        }

        async fn check_reply(&mut self) -> Reply<Option<Available>> {
            match self.next().await {
                Asked::Check(r) => r,
                _ => panic!("not a check"),
            }
        }

        async fn load(&mut self) -> (Progress, Reply<Vec<u8>>) {
            match self.next().await {
                Asked::Load(_, p, r) => (p, r),
                _ => panic!("not a load"),
            }
        }

        async fn install_reply(&mut self) -> (Vec<u8>, Reply<()>) {
            match self.next().await {
                Asked::Install(p, r) => (p, r),
                _ => panic!("not an install"),
            }
        }

        async fn until(&mut self, what: impl Fn(&UpdateState) -> bool) -> UpdateState {
            loop {
                let s = soon(self.states.recv()).await;
                if what(&s) {
                    return s;
                }
            }
        }

        /// Without taking the watcher's place.
        fn now(&self) -> UpdateState {
            self.updates.lock().state.clone()
        }
    }

    const MIN: Duration = Duration::from_secs(60);
    const H: Duration = Duration::from_secs(60 * 60);

    /// claim: update.start
    #[tokio::test]
    async fn checks_at_the_start() {
        let mut t = Test::start();
        t.check_reply().await.send(Ok(Some(v("0.2.0")))).unwrap();
        t.until(|s| s.available == Some(v("0.2.0"))).await;
    }

    /// claim: update.daily
    #[tokio::test]
    async fn checks_once_a_day_while_it_runs() {
        let start = SystemTime::now();
        let moved = Arc::new(Mutex::new(Duration::ZERO));
        let (looks, looked) = tokio::sync::watch::channel(0);
        let clock = {
            let moved = moved.clone();
            move || {
                looks.send_modify(|n| *n += 1);
                start + *moved.lock().unwrap()
            }
        };
        let updates = Updates::new("0.1.0");
        let (tx, asked) = mpsc::unbounded_channel();
        updates.start_every(Arc::new(Fake(tx)), Duration::from_millis(1), Arc::new(clock));
        let states = watched(&updates);
        let mut t = Test { updates, asked, states };

        for day in 1..=3 {
            t.check_reply().await.send(Ok(None)).unwrap();
            // Only then is the answer's time noted.
            t.until(|s| s.check == Check::Done).await;
            // A minute short of a day later, the loop looks and leaves it.
            *moved.lock().unwrap() = day * 24 * H - MIN;
            let mut looked = looked.clone();
            let seen = *looked.borrow();
            soon(async { looked.wait_for(|n| *n >= seen + 5).await.ok().map(|_| ()) }).await;
            assert!(t.asked.try_recv().is_err(), "day {day}: too soon");
            *moved.lock().unwrap() = day * 24 * H;
        }
    }

    #[test]
    fn due_at_start_and_after_a_day() {
        let now = SystemTime::now();
        assert!(due(now, None, None));
        assert!(!due(now, Some(now - (24 * H - MIN)), None));
        assert!(due(now, Some(now - 24 * H), None));
        assert!(due(now, Some(now - 72 * H), None));
    }

    #[test]
    fn due_an_hour_after_a_failure() {
        let now = SystemTime::now();
        for answered in [None, Some(now - 48 * H)] {
            assert!(!due(now, answered, Some(now - 59 * MIN)));
            assert!(due(now, answered, Some(now - 60 * MIN)));
        }
    }

    #[test]
    fn due_when_the_clock_was_set_back() {
        let now = SystemTime::now();
        assert!(due(now, Some(now + H), None));
        assert!(due(now, None, Some(now + H)));
    }

    #[test]
    fn which_builds_update_themselves() {
        let url = Some("http://x");
        assert_eq!(feed(true, false, false, None), Some(Feed::Release));
        assert_eq!(feed(true, false, false, url), Some(Feed::Release));
        for u in [None, url] {
            assert_eq!(feed(false, false, false, u), None);
            assert_eq!(feed(true, true, false, u), None);
        }
        assert_eq!(feed(true, false, true, None), None);
        assert_eq!(feed(false, true, true, url), Some(Feed::At("http://x".into())));
    }

    #[tokio::test]
    async fn one_check_at_a_time() {
        let mut t = Test::found().await;
        let updates = t.updates.clone();
        tokio::join!(updates.check(), updates.check(), async {
            t.check_reply().await.send(Ok(Some(v("0.3.0")))).unwrap();
        });
        assert!(t.asked.try_recv().is_err());
        assert_eq!(t.now().available, Some(v("0.3.0")));
    }

    #[tokio::test]
    async fn a_failed_check_keeps_what_is_known() {
        let mut t = Test::found().await;
        let updates = t.updates.clone();
        tokio::join!(updates.check(), async {
            t.check_reply().await.send(Err("No network.".into())).unwrap();
        });
        assert_eq!(t.now().available, Some(v("0.2.0")));
        assert_eq!(t.now().check, Check::Failed { why: "No network.".into() });
    }

    #[tokio::test]
    async fn installs_and_restarts() {
        let mut t = Test::found().await;
        t.updates.install();
        let (progress, loaded) = t.load().await;
        progress(Some(40));
        loaded.send(Ok(vec![7])).unwrap();
        let (package, installed) = t.install_reply().await;
        assert_eq!(package, [7]);
        installed.send(Ok(())).unwrap();
        assert!(matches!(t.next().await, Asked::Restart));
        let mut states = vec![];
        while let Ok(s) = t.states.try_recv() {
            states.push(s.install);
        }
        assert_eq!(states, [Install::Loading { percent: None }, Install::Loading { percent: Some(40) }, Install::Installing]);
        assert!(t.asked.try_recv().is_err());
    }

    #[tokio::test]
    async fn cancel_while_loading() {
        let mut t = Test::found().await;
        t.updates.install();
        let (_, mut loaded) = t.load().await;
        let run = t.updates.lock().run;
        t.updates.cancel();
        assert_eq!(t.now().install, Install::Idle);
        // A load that ended just before the cancel doesn't go on to install.
        assert!(!t.updates.lock().advance(run, Install::Installing));
        // The load is dropped, so it can't end in an install.
        tokio::time::timeout(Duration::from_secs(5), loaded.closed()).await.expect("dropped");
        assert!(t.asked.try_recv().is_err());
        assert_eq!(t.now().install, Install::Idle);
    }

    #[tokio::test]
    async fn a_cancelled_run_is_not_heard_any_more() {
        let mut t = Test::found().await;
        t.updates.install();
        let (old, _loaded) = t.load().await;
        t.updates.cancel();
        t.updates.install();
        let _second = t.load().await;
        old(Some(90));
        assert_eq!(t.now().install, Install::Loading { percent: None });
    }

    #[tokio::test]
    async fn no_cancel_while_installing() {
        let mut t = Test::found().await;
        t.updates.install();
        t.load().await.1.send(Ok(vec![])).unwrap();
        let (_, installed) = t.install_reply().await;
        t.updates.cancel();
        assert_eq!(t.now().install, Install::Installing);
        installed.send(Ok(())).unwrap();
        assert!(matches!(t.next().await, Asked::Restart));
    }

    #[tokio::test]
    async fn install_twice_loads_once() {
        let mut t = Test::found().await;
        t.updates.install();
        t.updates.install();
        t.load().await.1.send(Ok(vec![])).unwrap();
        t.install_reply().await;
        assert!(t.asked.try_recv().is_err());
    }

    #[tokio::test]
    async fn no_check_during_an_update() {
        let mut t = Test::found().await;
        t.updates.install();
        let _loading = t.load().await;
        t.updates.check().await;
        assert!(t.asked.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_check_that_ends_during_an_update_changes_nothing_offered() {
        let mut t = Test::found().await;
        let updates = t.updates.clone();
        tokio::join!(updates.check(), async {
            let reply = t.check_reply().await;
            updates.install();
            reply.send(Ok(None)).unwrap();
        });
        assert_eq!(t.now().available, Some(v("0.2.0")));
    }

    #[tokio::test]
    async fn install_loads_the_offered_version() {
        let mut t = Test::found().await;
        t.updates.install();
        match t.next().await {
            Asked::Load(version, ..) => assert_eq!(version, "0.2.0"),
            _ => panic!("not a load"),
        }
    }

    #[tokio::test]
    async fn what_a_check_found_during_an_update_is_taken_over_when_it_ends() {
        for found in [Some(v("0.3.0")), None] {
            for cancel in [true, false] {
                let mut t = Test::found().await;
                let updates = t.updates.clone();
                tokio::join!(updates.check(), async {
                    let reply = t.check_reply().await;
                    updates.install();
                    reply.send(Ok(found.clone())).unwrap();
                });
                let (_, loaded) = t.load().await;
                assert_eq!(t.now().available, Some(v("0.2.0")));
                if cancel {
                    t.updates.cancel();
                } else {
                    loaded.send(Err("The download broke off.".into())).unwrap();
                    t.until(|s| matches!(s.install, Install::Failed { .. })).await;
                }
                assert_eq!(t.now().available, found, "cancel: {cancel}");
            }
        }
    }

    #[tokio::test]
    async fn a_failed_install_can_be_tried_again() {
        let mut t = Test::found().await;
        t.updates.install();
        t.load().await.1.send(Err("The download broke off.".into())).unwrap();
        t.until(|s| s.install == Install::Failed { why: "The download broke off.".into() }).await;
        t.updates.install();
        assert_eq!(t.now().install, Install::Loading { percent: None });
        t.load().await.1.send(Ok(vec![])).unwrap();
        t.install_reply().await.1.send(Err("Not allowed.".into())).unwrap();
        t.until(|s| s.install == Install::Failed { why: "Not allowed.".into() }).await;
        assert!(t.asked.try_recv().is_err(), "no restart after a failure");
    }

    #[tokio::test]
    async fn nothing_to_install() {
        let none = Updates::new("0.1.0");
        none.check().await;
        none.install();
        let s = watched(&none).try_recv().unwrap();
        assert_eq!((s.current.as_str(), s.supported, s.check, s.install), ("0.1.0", false, Check::Idle, Install::Idle));

        let mut t = Test::start();
        t.check_reply().await.send(Ok(None)).unwrap();
        t.until(|s| s.check == Check::Done).await;
        t.updates.install();
        assert_eq!(t.now().install, Install::Idle);
        assert!(t.now().supported);
        assert!(t.asked.try_recv().is_err());
    }

    #[tokio::test]
    async fn watching_starts_with_the_state() {
        let mut t = Test::found().await;
        let mut second = watched(&t.updates);
        assert_eq!(second.try_recv().unwrap().available, Some(v("0.2.0")));
        t.updates.install();
        assert_eq!(second.try_recv().unwrap().install, Install::Loading { percent: None });
        // The first watcher's sender is gone with it.
        assert_eq!(t.states.try_recv(), Err(mpsc::error::TryRecvError::Disconnected));
    }
}
