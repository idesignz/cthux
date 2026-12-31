//! Integration tests: start the built `rlyehd` with a temp `CTHUX_HOME` and
//! talk JSON lines to its control socket (and frames to the holders it spawns).

use cthux_proto::*;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_rlyehd");
const T: Duration = Duration::from_secs(10);

/// `cthux-holder` from the same target dir. `cargo test -p rlyehd` alone does
/// not build it, so build it once per test run.
fn holder_bin() -> PathBuf {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let st = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "-p", "cthux-holder"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo");
        assert!(st.success(), "cargo build -p cthux-holder: {st}");
    });
    Path::new(BIN).with_file_name("cthux-holder")
}

/// A short, unique `/tmp/cxt-…` dir (socket paths must stay <= 103 bytes).
fn temp_home() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos();
    let p = PathBuf::from(format!(
        "/tmp/cxt-{:x}-{}-{:x}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed),
        nanos
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn wait_for(what: &str, timeout: Duration, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

/// One `rlyehd` on its own temp home. Drop kills it and every holder it left.
struct Daemon {
    home: PathBuf,
    proc_: Option<Child>,
    /// Start rlyehd without LANG and LC_* (as an app opened from Finder).
    no_locale: bool,
    /// `$CTHUX_HOLDER_BIN` instead of the built holder.
    holder: Option<PathBuf>,
    /// `$CTHUX_STARTUP_DEADLINE_MS` for rlyehd.
    startup_ms: Option<u64>,
    end_grace_ms: Option<u64>,
}

impl Daemon {
    fn start() -> Daemon {
        Self::start_with(false)
    }

    fn start_with(no_locale: bool) -> Daemon {
        let home = temp_home();
        // Empty ZDOTDIR: the session shells never run the user's dotfiles.
        std::fs::create_dir_all(home.join("zdot")).unwrap();
        // A cthux-hook that reports nothing: no shell prompt adds events
        // here (tests/shell.rs has those).
        std::fs::write(home.join("quiet-hook"), "#!/bin/sh\n").unwrap();
        let mut d = Daemon { home, proc_: None, no_locale, holder: None, startup_ms: None, end_grace_ms: None };
        d.restart();
        d
    }

    fn cmd(&self) -> Command {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.home.join("rlyehd.log"))
            .unwrap();
        let mut c = Command::new(BIN);
        c.env("CTHUX_END_GRACE_MS", self.end_grace_ms.unwrap_or(0).to_string())
            .env("CTHUX_HOME", &self.home)
            .env("CTHUX_SHELL", "/bin/zsh")
            .env("ZDOTDIR", self.home.join("zdot"))
            .env("CTHUX_HOLDER_BIN", self.holder.clone().unwrap_or_else(holder_bin))
            .env("CTHUX_HOOK_BIN", self.home.join("quiet-hook"))
            // Never the user's Keychain.
            .env("CTHUX_LINEAR_KEY_FILE", self.home.join("linear-key"))
            .env("CTHUX_LINEAR_BIN", "/usr/bin/false")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        if let Some(ms) = self.startup_ms {
            c.env("CTHUX_STARTUP_DEADLINE_MS", ms.to_string());
        }
        if self.no_locale {
            for (k, _) in std::env::vars_os() {
                if k == "LANG" || k.to_string_lossy().starts_with("LC_") {
                    c.env_remove(k);
                }
            }
        }
        c
    }

    /// Starts rlyehd (again) and waits until it answers `List`.
    fn restart(&mut self) {
        assert!(self.proc_.is_none(), "already running");
        self.proc_ = Some(self.cmd().spawn().unwrap());
        let sock = self.layout().control_socket();
        wait_for("rlyehd to answer List", T, || {
            Ctl::connect(&sock).is_ok_and(|mut c| matches!(c.request(&Request::List), Response::Sessions { .. }))
        });
    }

    fn pid(&self) -> u32 {
        self.proc_.as_ref().expect("not running").id()
    }

    fn kill9(&mut self) {
        let mut p = self.proc_.take().expect("not running");
        p.kill().unwrap();
        p.wait().unwrap();
    }

    fn layout(&self) -> Layout {
        Layout { home: self.home.clone() }
    }

    fn ctl(&self) -> Ctl {
        Ctl::connect(&self.layout().control_socket()).unwrap()
    }

    fn request(&self, r: &Request) -> Response {
        self.ctl().request(r)
    }

    fn create(&self, name: &str, cwd: &str) -> Response {
        self.request(&Request::Create { name: name.into(), agent: Agent::Shell, cwd: cwd.into(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None })
    }

    fn created(&self, name: &str) -> SessionInfo {
        match self.create(name, "/tmp") {
            Response::Created { session } => session,
            r => panic!("create {name}: {r:?}"),
        }
    }

    /// A shell in `/tmp` with the canvas fields of `Create`.
    fn create_at(&self, name: &str, workspace: Option<&str>, parent: Option<&str>, position: Option<Pos>) -> Response {
        self.request(&Request::Create {
            name: name.into(),
            agent: Agent::Shell,
            cwd: "/tmp".into(),
            workspace: workspace.map(Into::into),
            parent: parent.map(Into::into),
            position,
            orchestrator: false,
            answers: false,
            instructions: None,
        })
    }

    fn created_at(&self, name: &str, workspace: Option<&str>, parent: Option<&str>, position: Option<Pos>) -> SessionInfo {
        match self.create_at(name, workspace, parent, position) {
            Response::Created { session } => session,
            r => panic!("create {name}: {r:?}"),
        }
    }

    fn create_workspace(&self, name: &str, folder: &str) -> Response {
        self.request(&Request::CreateWorkspace { name: name.into(), folder: folder.into() })
    }

    fn workspace_created(&self, name: &str, folder: &str) -> WorkspaceInfo {
        match self.create_workspace(name, folder) {
            Response::WorkspaceCreated { workspace } => workspace,
            r => panic!("create workspace {name:?}: {r:?}"),
        }
    }

    fn workspaces(&self) -> Vec<WorkspaceInfo> {
        match self.request(&Request::ListWorkspaces) {
            Response::Workspaces { workspaces } => workspaces,
            r => panic!("list workspaces: {r:?}"),
        }
    }

    /// Types `exit` into the session's shell.
    fn exit(&self, s: &SessionInfo) {
        let mut h = Holder::connect(&s.socket);
        h.attach();
        h.send(FrameKind::Input, b"exit\n");
    }

    fn list(&self) -> Vec<SessionInfo> {
        match self.request(&Request::List) {
            Response::Sessions { sessions } => sessions,
            r => panic!("list: {r:?}"),
        }
    }

    /// File names in `run/`.
    fn run_files(&self) -> Vec<String> {
        let mut v: Vec<String> = match std::fs::read_dir(self.layout().run_dir()) {
            Ok(rd) => rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(),
            Err(_) => vec![],
        };
        v.sort();
        v
    }

    fn store(&self) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(self.layout().store_file()).unwrap()).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        for f in self.run_files() {
            if !f.ends_with(".json") || f.ends_with(".exit.json") {
                continue;
            }
            let meta = std::fs::read(self.layout().run_dir().join(&f)).ok();
            if let Some(m) = meta.and_then(|m| serde_json::from_slice::<HolderMeta>(&m).ok()) {
                // Never 0, 1 or a negative pid (a group, or every process).
                for pid in [m.child_pid, m.holder_pid] {
                    if let Ok(pid @ 2..) = i32::try_from(pid) {
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                }
            }
        }
        if std::thread::panicking() {
            if let Ok(log) = std::fs::read_to_string(self.home.join("rlyehd.log")) {
                eprintln!("--- rlyehd.log ---\n{log}--- end ---");
            }
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// The default workspace every rlyehd has: the user's home folder.
fn home_workspace() -> WorkspaceInfo {
    WorkspaceInfo { id: DEFAULT_WORKSPACE_ID.into(), name: "Home".into(), folder: std::env::var_os("HOME").unwrap().into(), tidy: false, issues: Default::default() }
}

fn home_workspace_json() -> serde_json::Value {
    serde_json::to_value(home_workspace()).unwrap()
}

fn error_code(r: Response) -> ErrorCode {
    match r {
        Response::Error { code, .. } => code,
        r => panic!("expected an error, got {r:?}"),
    }
}

/// A JSON-lines control-socket client.
struct Ctl {
    s: UnixStream,
    buf: Vec<u8>,
}

impl Ctl {
    fn connect(path: &Path) -> std::io::Result<Ctl> {
        Ok(Ctl { s: UnixStream::connect(path)?, buf: vec![] })
    }

    fn send(&mut self, r: &Request) {
        let mut line = serde_json::to_vec(r).unwrap();
        line.push(b'\n');
        self.s.write_all(&line).unwrap();
    }

    fn line(&mut self, timeout: Duration) -> String {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return String::from_utf8(line).unwrap();
            }
            let now = Instant::now();
            assert!(now < deadline, "no line from rlyehd within {timeout:?}");
            let _ = self.s.set_read_timeout(Some(deadline - now));
            match self.s.read(&mut chunk) {
                Ok(0) => panic!("rlyehd closed the connection"),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => panic!("read: {e}"),
            }
        }
    }

    /// The next response; events in between are skipped.
    fn response(&mut self) -> Response {
        loop {
            let l = self.line(T);
            if let Ok(r) = serde_json::from_str::<Response>(&l) {
                return r;
            }
            serde_json::from_str::<Event>(&l).unwrap_or_else(|e| panic!("neither response nor event ({e}): {l}"));
        }
    }

    fn request(&mut self, r: &Request) -> Response {
        self.send(r);
        self.response()
    }

    fn subscribe(&mut self) {
        assert_eq!(self.request(&Request::Subscribe), Response::Ok);
    }

    fn event(&mut self) -> Event {
        let l = self.line(T);
        serde_json::from_str(&l).unwrap_or_else(|e| panic!("not an event ({e}): {l}"))
    }
}

/// A holder client speaking the v1 frame protocol.
struct Holder {
    s: UnixStream,
    dec: FrameDecoder,
}

impl Holder {
    fn connect(path: &Path) -> Holder {
        Holder { s: UnixStream::connect(path).unwrap(), dec: FrameDecoder::new() }
    }

    fn send(&mut self, kind: FrameKind, payload: &[u8]) {
        let mut buf = vec![];
        encode(&Frame { kind, payload: payload.to_vec() }, &mut buf);
        self.s.write_all(&buf).unwrap();
    }

    fn frame(&mut self) -> Frame {
        let deadline = Instant::now() + T;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if let Some(f) = self.dec.next_frame().unwrap() {
                return f;
            }
            let now = Instant::now();
            assert!(now < deadline, "no frame from the holder within {T:?}");
            let _ = self.s.set_read_timeout(Some(deadline - now));
            match self.s.read(&mut buf) {
                Ok(0) => panic!("holder closed the connection"),
                Ok(n) => self.dec.push(&buf[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => panic!("read: {e}"),
            }
        }
    }

    fn hello(&mut self) -> u16 {
        self.send(FrameKind::Hello, &hello_payload());
        let f = self.frame();
        assert_eq!(f.kind, FrameKind::Hello);
        parse_hello(&f.payload).unwrap()
    }

    /// Hello + Attach; returns the Replay payload.
    fn attach(&mut self) -> Vec<u8> {
        assert_eq!(self.hello(), 2);
        self.send(FrameKind::Attach, &size_payload(Size { cols: 80, rows: 24 }));
        let f = self.frame();
        assert_eq!(f.kind, FrameKind::Replay);
        f.payload
    }

    /// Collects Output into `acc` until it contains `needle`.
    fn output_until(&mut self, acc: &mut Vec<u8>, needle: &[u8]) {
        while !contains(acc, needle) {
            let f = self.frame();
            assert_eq!(f.kind, FrameKind::Output, "waiting for {:?}", String::from_utf8_lossy(needle));
            acc.extend_from_slice(&f.payload);
        }
    }

    /// Reads until `Exited`; returns the exit code.
    fn exited(&mut self) -> i32 {
        loop {
            let f = self.frame();
            if f.kind == FrameKind::Exited {
                return parse_exited(&f.payload).unwrap();
            }
        }
    }
}

#[test]
fn create_list_and_event() {
    let d = Daemon::start();
    let mut sub = d.ctl();
    sub.subscribe();
    let s = d.created("s1");
    assert_eq!(s.name, "s1");
    assert_eq!(s.agent, Agent::Shell);
    assert_eq!(s.state, SessionState::Idle);
    assert_eq!(s.cwd, Path::new("/tmp"));
    assert_eq!(s.socket, d.layout().holder_socket(&s.id));
    assert_eq!(s.agent_session_id, None);
    match sub.event() {
        Event::SessionAdded { session } => assert_eq!(session, s),
        e => panic!("expected SessionAdded, got {e:?}"),
    }
    assert_eq!(d.list(), vec![s.clone()]);
    assert_eq!(Holder::connect(&s.socket).hello(), 2);
    assert_eq!(
        d.store(),
        serde_json::json!({"version": 4, "sessions": [{
            "id": s.id, "name": "s1", "agent": "shell", "cwd": "/tmp", "state": "idle", "agent_session_id": null,
            "workspace": "default", "parent": null, "position": null, "done": false, "title": null, "agent_cwd": null, "activity": null, "running": "shell", "agent_session_cwd": null, "created_at": s.created_at, "question": null, "orchestrator": false, "answers": false, "told": null, "prompted": null, "run": 0, "instructions": null, "named": [], "restarting": false, "old_run": null, "asked": [], "pulls": [], "waiting_since": null, "ended_at": null,
        }], "workspaces": [home_workspace_json()]})
    );
}

#[test]
fn create_rejects_invalid_name_without_spawning() {
    let d = Daemon::start();
    let r = d.create("a'b; rm -rf ~", "/tmp");
    assert!(matches!(r, Response::Error { code: ErrorCode::NameInvalid, .. }), "{r:?}");
    assert_eq!(d.run_files(), Vec::<String>::new());
    assert_eq!(d.list(), vec![]);
}

#[test]
fn duplicate_name_gets_suggestion() {
    let d = Daemon::start();
    d.created("issue-1");
    match d.create("issue-1", "/tmp") {
        Response::Error { code: ErrorCode::NameTaken, suggestion, .. } => {
            assert_eq!(suggestion.as_deref(), Some("issue-1-2"))
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(d.list().len(), 1);
}

#[test]
fn missing_cwd_is_reported() {
    let d = Daemon::start();
    let r = d.create("s1", "/nope");
    assert!(matches!(r, Response::Error { code: ErrorCode::CwdMissing, .. }), "{r:?}");
    assert_eq!(d.run_files(), Vec::<String>::new());
}

#[test]
fn exit_removes_session() {
    let d = Daemon::start();
    let mut sub = d.ctl();
    sub.subscribe();
    let s = d.created("s1");
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.send(FrameKind::Input, b"exit\n");
    assert_eq!(sub.event(), Event::SessionRemoved { id: s.id.clone() });
    assert_eq!(d.list(), vec![]);
    assert_eq!(d.store(), serde_json::json!({"version": 4, "sessions": [], "workspaces": [home_workspace_json()]}));
    assert!(!d.run_files().iter().any(|f| f.starts_with(&s.id)), "{:?}", d.run_files());
}

#[test]
fn exit_keeps_files_for_the_grace() {
    let mut d = Daemon::start();
    d.end_grace_ms = Some(500);
    d.kill9();
    d.restart();
    let mut sub = d.ctl();
    sub.subscribe();
    let s = d.created("s1");
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    d.exit(&s);
    assert_eq!(sub.event(), Event::SessionRemoved { id: s.id.clone() });
    // The files and the saved entry stay: checked first, before the grace
    // can run out in a round-trip.
    let session_dir = d.layout().session_dir(&s.id);
    assert!(d.run_files().iter().any(|f| f.starts_with(&s.id)), "{:?}", d.run_files());
    assert!(session_dir.exists());
    let saved = |d: &Daemon| d.store()["sessions"].as_array().unwrap().iter().any(|e| e["id"] == s.id.as_str());
    assert!(saved(&d));
    // The node is gone at once.
    assert_eq!(d.list(), vec![]);
    // The session folder goes last: after the store is saved and the run files go.
    wait_for("the session folder to go", T, || !session_dir.exists());
    assert!(!d.run_files().iter().any(|f| f.starts_with(&s.id)), "{:?}", d.run_files());
    assert!(!saved(&d));
}

/// claim: restart.service
#[test]
fn sessions_survive_rlyehd_restart() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    let mut h = Holder::connect(&s.socket);
    let mut out = h.attach();
    h.send(FrameKind::Input, b"echo before-restart\n");
    h.output_until(&mut out, b"before-restart");
    drop(h);

    d.kill9();
    d.restart();
    let list = d.list();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!((list[0].id.as_str(), list[0].name.as_str()), (s.id.as_str(), "s1"));
    let replay = Holder::connect(&list[0].socket).attach();
    assert!(contains(&replay, b"before-restart"), "{:?}", String::from_utf8_lossy(&replay));

    // The restarted service watches the rediscovered holder.
    let mut sub = d.ctl();
    sub.subscribe();
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.send(FrameKind::Input, b"exit\n");
    assert_eq!(sub.event(), Event::SessionRemoved { id: s.id.clone() });
    assert_eq!(d.list(), vec![]);
}

#[test]
fn restart_removes_session_whose_child_exited_while_down() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    d.kill9();

    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.send(FrameKind::Input, b"exit\n");
    // `exit` reuses `$?`, which the system zshrc may leave non-zero.
    h.exited();
    let layout = d.layout();
    wait_for("holder to clean up", T, || !layout.holder_meta(&s.id).exists() && !s.socket.exists());
    assert!(layout.holder_exit(&s.id).exists(), "holder left no exit file");

    d.restart();
    assert_eq!(d.list(), vec![]);
    assert!(!d.run_files().iter().any(|f| f.starts_with(&s.id)), "{:?}", d.run_files());
    assert_eq!(d.store(), serde_json::json!({"version": 4, "sessions": [], "workspaces": [home_workspace_json()]}));
}

#[test]
fn second_instance_exits() {
    let d = Daemon::start();
    let mut second = d.cmd().stderr(Stdio::piped()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let st = loop {
        if let Some(st) = second.try_wait().unwrap() {
            break st;
        }
        if Instant::now() >= deadline {
            let _ = second.kill();
            let _ = second.wait();
            panic!("second rlyehd still running after 1 s");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(st.success(), "{st:?}");
    let mut err = String::new();
    second.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert!(err.contains("already running"), "stderr: {err:?}");
    assert_eq!(d.list(), vec![]);
}

#[test]
fn sessions_get_a_utf8_locale_when_rlyehd_has_none() {
    // An app opened from Finder has no LANG. A login zsh would then fall
    // back to C.UTF-8 (macOS's /etc/zprofile), other shells to the C locale;
    // sessions get the user's macOS region instead, as in Ghostty or cmux.
    use rlyehd::spawn::{apple_locale, locale_exists, session_lang};
    let want = session_lang(&[], apple_locale, locale_exists).unwrap();
    assert!(want.ends_with(".UTF-8") && want != "C.UTF-8", "{want}");
    let d = Daemon::start_with(true);
    let s = d.created("s1");
    let mut h = Holder::connect(&s.socket);
    let mut out = h.attach();
    // The typed line's echo shows `[$LANG]`; only the output has the value.
    h.send(FrameKind::Input, b"echo \"lang=[$LANG]\"\n");
    h.output_until(&mut out, format!("lang=[{want}]").as_bytes());
}

#[test]
fn version_names_the_build() {
    let d = Daemon::start();
    let build = file_build_id(Path::new(BIN)).unwrap();
    assert_eq!(
        d.request(&Request::Version),
        Response::Version { version: env!("CARGO_PKG_VERSION").into(), build, proto: CONTROL_PROTO_VERSION, pid: d.pid() }
    );
}

#[test]
fn shutdown_exits_and_sessions_survive() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    assert_eq!(d.request(&Request::Shutdown), Response::Ok);
    let mut p = d.proc_.take().unwrap();
    let deadline = Instant::now() + T;
    let st = loop {
        if let Some(st) = p.try_wait().unwrap() {
            break st;
        }
        assert!(Instant::now() < deadline, "rlyehd still running after shutdown");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(st.success(), "{st:?}");
    assert_eq!(Holder::connect(&s.socket).hello(), 2, "the session's holder is gone");
    d.restart();
    assert_eq!(d.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [s.id.as_str()]);
}

#[test]
fn holders_run_from_a_copy_named_by_its_hash() {
    // Reinstalling the app bundle must never rewrite a running holder's
    // binary: holders run from a copy under bin/, one per build (unused old ones are pruned at startup).
    let home = temp_home();
    std::fs::create_dir_all(home.join("zdot")).unwrap();
    let layout = Layout { home: home.clone() };
    std::fs::create_dir_all(layout.bin_dir()).unwrap();
    let old = layout.bin_dir().join("cthux-holder-0000000000000000");
    std::fs::write(&old, b"an older build, still running somewhere").unwrap();
    let mut d = Daemon { home, proc_: None, no_locale: false, holder: None, startup_ms: None, end_grace_ms: None };
    d.restart();

    let src = std::fs::read(holder_bin()).unwrap();
    let copy = layout.bin_dir().join(format!("cthux-holder-{}", build_id(&src)));
    assert_eq!(std::fs::read(&copy).unwrap(), src);
    let s = d.created("s1");
    let meta: HolderMeta = serde_json::from_slice(&std::fs::read(layout.holder_meta(&s.id)).unwrap()).unwrap();
    let out = Command::new("ps").args(["-o", "comm=", "-p", &meta.holder_pid.to_string()]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), copy.display().to_string());
    // Housekeeping: no live holder runs the older build's copy, so it goes.
    assert!(!old.exists(), "kept an older build's unused holder binary");

    // A restart reuses the copy.
    let before = std::fs::metadata(&copy).unwrap().modified().unwrap();
    d.kill9();
    d.restart();
    assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), before);
}

#[test]
fn a_holder_slow_to_start_still_makes_a_session() {
    // Under load a holder can take seconds to answer: well past the 3 s
    // rlyehd used to wait, within the 10 s it waits now.
    let home = temp_home();
    std::fs::create_dir_all(home.join("zdot")).unwrap();
    let slow = home.join("slow-holder");
    std::fs::write(&slow, format!("#!/bin/sh\nsleep 4\nexec '{}' \"$@\"\n", holder_bin().display())).unwrap();
    let mut d = Daemon { home, proc_: None, no_locale: false, holder: Some(slow), startup_ms: None, end_grace_ms: None };
    d.restart();
    let started = Instant::now();
    let s = d.created("slow");
    assert!(started.elapsed() >= Duration::from_secs(4), "the holder was not slow");
    assert_eq!(d.list().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [s.id.as_str()]);
}

#[test]
fn plan1_store_and_holders_migrate_to_home() {
    let mut d = Daemon::start();
    let (a, b) = (d.created("a"), d.created("b"));
    d.kill9();
    // What a Plan-1 rlyehd saved: sessions only, none of the canvas fields.
    let plan1: Vec<_> = [&a, &b]
        .iter()
        .map(|s| {
            serde_json::json!({"id": s.id, "name": s.name, "agent": "shell", "cwd": "/tmp", "state": "idle",
                "agent_session_id": null})
        })
        .collect();
    std::fs::write(d.layout().store_file(), serde_json::to_vec(&serde_json::json!({ "sessions": plan1 })).unwrap())
        .unwrap();

    d.restart();
    assert_eq!(d.workspaces(), vec![home_workspace()]);
    let list = d.list();
    let shape: Vec<_> = list.iter().map(|s| (s.id.as_str(), s.name.as_str(), s.workspace.as_deref(), s.parent.as_deref())).collect();
    assert_eq!(shape, [(a.id.as_str(), "a", Some("default"), None), (b.id.as_str(), "b", Some("default"), None)]);
    // The migration is saved.
    let store = d.store();
    assert_eq!(store["workspaces"], serde_json::json!([home_workspace_json()]));
    for s in store["sessions"].as_array().unwrap() {
        assert_eq!((&s["workspace"], &s["parent"]), (&serde_json::json!("default"), &serde_json::Value::Null), "{s}");
    }
    for s in &list {
        let mut h = Holder::connect(&s.socket);
        let mut out = h.attach();
        h.send(FrameKind::Input, format!("echo still-{}\n", s.name).as_bytes());
        h.output_until(&mut out, format!("still-{}", s.name).as_bytes());
    }
}

#[test]
fn create_workspace_rules() {
    let mut d = Daemon::start();
    let mut sub = d.ctl();
    sub.subscribe();
    for bad in ["", "   ", "a\tb", "line\nbreak", &"x".repeat(41)] {
        assert_eq!(error_code(d.create_workspace(bad, "/tmp")), ErrorCode::NameInvalid, "{bad:?}");
    }
    let shop = d.workspace_created(" Shop ", "/tmp");
    assert_eq!((shop.name.as_str(), shop.folder.as_path()), ("Shop", Path::new("/tmp")));
    assert!(shop.id.len() == 8 && shop.id.chars().all(|c| c.is_ascii_hexdigit()), "{}", shop.id);
    assert_eq!(sub.event(), Event::WorkspaceAdded { workspace: shop.clone() });

    assert_eq!(error_code(d.create_workspace("shop", "/tmp")), ErrorCode::NameTaken);
    assert_eq!(error_code(d.create_workspace("HOME", "/tmp")), ErrorCode::NameTaken);
    for folder in ["/nope", "tmp", "/etc/hosts"] {
        assert_eq!(error_code(d.create_workspace("Garden", folder)), ErrorCode::CwdMissing, "{folder}");
    }
    // Any Unicode, up to 40 characters (not bytes).
    let long = "ö".repeat(40);
    let garden = d.workspace_created(&long, "/tmp");
    assert_eq!(sub.event(), Event::WorkspaceAdded { workspace: garden.clone() });

    let all = vec![home_workspace(), shop, garden];
    assert_eq!(d.workspaces(), all);
    d.kill9();
    d.restart();
    assert_eq!(d.workspaces(), all, "workspaces did not survive a restart");
}

#[test]
fn child_inherits_parent_workspace() {
    let d = Daemon::start();
    let w = d.workspace_created("W", "/tmp");
    let p = d.created_at("p", Some(&w.id), None, None);
    assert_eq!((p.workspace.as_deref(), p.parent.as_deref(), p.position), (Some(w.id.as_str()), None, None));

    let pos = Pos { x: 300, y: -80 };
    let c = d.created_at("c", Some(DEFAULT_WORKSPACE_ID), Some(&p.id), Some(pos));
    assert_eq!((c.workspace.as_deref(), c.parent.as_deref(), c.position), (Some(w.id.as_str()), Some(p.id.as_str()), Some(pos)));
    // With a live parent, even an unknown workspace is ignored.
    let c2 = d.created_at("c2", Some("nope"), Some(&p.id), None);
    assert_eq!((c2.workspace.as_deref(), c2.parent.as_deref()), (Some(w.id.as_str()), Some(p.id.as_str())));
    assert_eq!(d.list(), vec![p, c, c2]);

    // Without one, it is an error, and nothing is spawned.
    let files = d.run_files();
    assert_eq!(error_code(d.create_at("x", Some("nope"), None, None)), ErrorCode::BadRequest);
    assert_eq!(d.run_files(), files);
    assert_eq!(d.list().len(), 3);
}

#[test]
fn create_with_vanished_parent_makes_a_root() {
    let d = Daemon::start();
    let s = d.created_at("orphan", None, Some("deadbeef"), None);
    assert_eq!((s.workspace.as_deref(), s.parent.as_deref()), (Some(DEFAULT_WORKSPACE_ID), None));
    let w = d.workspace_created("W", "/tmp");
    let s2 = d.created_at("orphan-2", Some(&w.id), Some("deadbeef"), None);
    assert_eq!((s2.workspace.as_deref(), s2.parent.as_deref()), (Some(w.id.as_str()), None));
    assert_eq!(error_code(d.create_at("orphan-3", Some("nope"), Some("deadbeef"), None)), ErrorCode::BadRequest);
}

#[test]
fn create_sets_created_at() {
    let d = Daemon::start();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let (a, b) = (d.created("a"), d.created("b"));
    let (ta, tb) = (a.created_at.expect("created_at"), b.created_at.expect("created_at"));
    assert!(ta < tb, "{ta} {tb}");
    for t in [ta, tb] {
        assert!(t.abs_diff(now) < 5000, "{t} vs {now}");
    }
    assert_eq!(d.list().iter().map(|s| s.created_at).collect::<Vec<_>>(), [Some(ta), Some(tb)]);
}

#[test]
fn set_tidy_broadcasts_once_and_persists() {
    let mut d = Daemon::start();
    let mut sub = d.ctl();
    sub.subscribe();
    let req = Request::SetTidy { workspace: DEFAULT_WORKSPACE_ID.into(), tidy: true };
    assert_eq!(d.request(&req), Response::Ok);
    assert_eq!(sub.event(), Event::WorkspaceUpdated { workspace: WorkspaceInfo { tidy: true, ..home_workspace() } });
    assert_eq!(d.request(&req), Response::Ok);
    assert_eq!(error_code(d.request(&Request::SetTidy { workspace: "nope".into(), tidy: true })), ErrorCode::BadRequest);
    d.kill9();
    d.restart();
    let Response::Workspaces { workspaces } = d.request(&Request::ListWorkspaces) else { panic!("workspaces") };
    assert_eq!(workspaces, [WorkspaceInfo { tidy: true, ..home_workspace() }]);
}

#[test]
fn set_position_and_done_broadcast_and_persist() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    let mut sub = d.ctl();
    sub.subscribe();
    let pos = Pos { x: -120, y: 48 };
    assert_eq!(d.request(&Request::SetPosition { id: s.id.clone(), position: pos }), Response::Ok);
    let moved = SessionInfo { position: Some(pos), ..s.clone() };
    assert_eq!(sub.event(), Event::SessionUpdated { session: moved.clone() });
    assert_eq!(d.request(&Request::SetDone { id: s.id.clone(), done: true }), Response::Ok);
    let done = SessionInfo { done: true, ..moved };
    assert_eq!(sub.event(), Event::SessionUpdated { session: done.clone() });

    assert_eq!(error_code(d.request(&Request::SetPosition { id: "nope".into(), position: pos })), ErrorCode::BadRequest);
    assert_eq!(error_code(d.request(&Request::SetDone { id: "nope".into(), done: true })), ErrorCode::BadRequest);

    d.kill9();
    d.restart();
    assert_eq!(d.list(), vec![done]);
}

/// claim: titles.kept
#[test]
fn set_title_is_cleaned_broadcast_and_persisted() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    assert_eq!(s.title, None);
    let mut sub = d.ctl();
    sub.subscribe();
    let title = |d: &Daemon, t: Option<&str>| d.request(&Request::SetTitle { id: s.id.clone(), title: t.map(Into::into) });
    let mut says = |t: Option<&str>| {
        let want = SessionInfo { title: t.map(Into::into), ..s.clone() };
        assert_eq!(sub.event(), Event::SessionUpdated { session: want.clone() });
        want
    };
    assert_eq!(title(&d, Some("  PDF\n layout\u{7}\u{202e} ")), Response::Ok);
    says(Some("PDF layout"));
    assert_eq!(title(&d, Some(&"ü".repeat(81))), Response::Ok);
    says(Some(&format!("{}…", "ü".repeat(79))));
    assert_eq!(title(&d, Some(" \n ")), Response::Ok);
    says(None);
    assert_eq!(title(&d, Some("VAT")), Response::Ok);
    says(Some("VAT"));
    assert_eq!(title(&d, None), Response::Ok);
    says(None);
    assert_eq!(title(&d, Some("My words")), Response::Ok);
    let kept = says(Some("My words"));
    assert_eq!(error_code(d.request(&Request::SetTitle { id: "nope".into(), title: None })), ErrorCode::BadRequest);

    d.kill9();
    d.restart();
    assert_eq!(d.list(), vec![kept]);
}

fn set_parent(d: &Daemon, s: &SessionInfo, parent: Option<&SessionInfo>) -> Response {
    d.request(&Request::SetParent { id: s.id.clone(), parent: parent.map(|p| p.id.clone()) })
}

#[test]
fn set_parent_connects_replaces_and_clears() {
    let mut d = Daemon::start();
    let (a, b, c) = (d.created("a"), d.created("b"), d.created("c"));
    let kid = d.created_at("kid", None, Some(&c.id), Some(Pos { x: 5, y: 6 }));
    let mut sub = d.ctl();
    sub.subscribe();
    let under = |s: &SessionInfo, p: &SessionInfo| SessionInfo { parent: Some(p.id.clone()), ..s.clone() };
    assert_eq!(set_parent(&d, &c, Some(&a)), Response::Ok);
    assert_eq!(sub.event(), Event::SessionUpdated { session: under(&c, &a) });
    // The same again says nothing: the next event is the next change.
    assert_eq!(set_parent(&d, &c, Some(&a)), Response::Ok);
    assert_eq!(set_parent(&d, &c, Some(&b)), Response::Ok);
    assert_eq!(sub.event(), Event::SessionUpdated { session: under(&c, &b) });
    assert_eq!(d.list(), [a.clone(), b.clone(), under(&c, &b), kid.clone()], "its child stays with it");
    d.kill9();
    d.restart();
    assert_eq!(d.list(), [a.clone(), b.clone(), under(&c, &b), kid.clone()]);
    assert_eq!(set_parent(&d, &c, None), Response::Ok);
    assert_eq!(d.list(), [a, b, c, kid]);
}

#[test]
fn set_parent_refuses() {
    let d = Daemon::start();
    let a = d.created("a");
    let b = d.created_at("b", None, Some(&a.id), None);
    let c = d.created_at("c", None, Some(&b.id), None);
    let w = d.workspace_created("W", "/tmp");
    let far = d.created_at("far", Some(&w.id), None, None);
    let gone = SessionInfo { id: "nope".into(), ..a.clone() };
    let before = d.list();
    let why = |s: &SessionInfo, p: Option<&SessionInfo>| match set_parent(&d, s, p) {
        Response::Error { code: ErrorCode::BadRequest, message, .. } => message,
        r => panic!("{r:?}"),
    };
    assert_eq!(why(&a, Some(&a)), "a can't be its own parent.");
    for below in [&b, &c] {
        assert_eq!(why(&a, Some(below)), format!("{} is below a already, so it can't become its parent.", below.name));
    }
    assert_eq!(why(&far, Some(&a)), "far and a are in different workspaces.");
    assert_eq!(why(&a, Some(&gone)), "The session it was to go below has ended.");
    assert_eq!(why(&gone, Some(&a)), "no session \"nope\"");
    assert_eq!(why(&gone, None), "no session \"nope\"");
    assert_eq!(d.list(), before);
}

/// claim: end.children
#[test]
fn exit_reparents_children_to_grandparent() {
    let d = Daemon::start();
    let g = d.created("g");
    let p = d.created_at("p", None, Some(&g.id), None);
    let c1 = d.created_at("c1", None, Some(&p.id), None);
    let c2 = d.created_at("c2", None, Some(&p.id), None);
    let mut sub = d.ctl();
    sub.subscribe();

    d.exit(&p);
    let to_g = |c: &SessionInfo| Event::SessionUpdated { session: SessionInfo { parent: Some(g.id.clone()), ..c.clone() } };
    assert_eq!(sub.event(), to_g(&c1));
    assert_eq!(sub.event(), to_g(&c2));
    assert_eq!(sub.event(), Event::SessionRemoved { id: p.id.clone() });
    let parents = |d: &Daemon| d.list().into_iter().map(|s| (s.name, s.parent)).collect::<Vec<_>>();
    assert_eq!(parents(&d), [("g".into(), None), ("c1".into(), Some(g.id.clone())), ("c2".into(), Some(g.id.clone()))]);

    d.exit(&g);
    let root = |c: &SessionInfo| Event::SessionUpdated { session: SessionInfo { parent: None, ..c.clone() } };
    assert_eq!(sub.event(), root(&c1));
    assert_eq!(sub.event(), root(&c2));
    assert_eq!(sub.event(), Event::SessionRemoved { id: g.id.clone() });
    assert_eq!(parents(&d), [("c1".into(), None), ("c2".into(), None)]);
    let store = d.store();
    let stored: Vec<_> = store["sessions"].as_array().unwrap().iter().map(|s| s["parent"].clone()).collect();
    assert_eq!(stored, [serde_json::Value::Null, serde_json::Value::Null]);
}

#[test]
fn agent_started_and_shell_events_through_rlyehd() {
    let mut d = Daemon::start_with(false);
    d.startup_ms = Some(200);
    d.kill9();
    d.restart();
    let s = d.created("s");
    let mut ev = d.ctl();
    ev.subscribe();
    let mut ctl = d.ctl();
    assert_eq!(ctl.request(&Request::AgentStarted { id: s.id.clone(), agent: Agent::Claude }), Response::Ok);
    assert_eq!(ev.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Unknown });
    let Event::SessionUpdated { session } = ev.event() else { panic!("want session_updated") };
    assert_eq!(session.running, Some(Agent::Claude));
    assert_eq!(ev.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::NeedsYou });
    let hook = |event: &str, cwd: Option<&str>| Request::Hook {
        id: s.id.clone(),
        agent: Some(Agent::Shell),
        payload: match cwd {
            Some(c) => serde_json::json!({"hook_event_name": event, "cwd": c}),
            None => serde_json::json!({"hook_event_name": event}),
        },
    };
    assert_eq!(ctl.request(&hook("precmd", Some("/tmp"))), Response::Ok);
    let now = || d.list().into_iter().find(|x| x.id == s.id).unwrap();
    let n = now();
    assert_eq!((n.running, n.state, n.agent_cwd.as_deref()), (Some(Agent::Shell), SessionState::Idle, Some(Path::new("/tmp"))));
    assert_eq!(ctl.request(&hook("preexec", None)), Response::Ok);
    assert_eq!(now().state, SessionState::Working);
    assert!(matches!(ctl.request(&Request::AgentStarted { id: "nope".into(), agent: Agent::Claude }), Response::Error { .. }));
    d.kill9();
    d.restart();
    assert_eq!(d.list().into_iter().find(|x| x.id == s.id).unwrap().running, Some(Agent::Shell));
    assert_eq!(d.request(&Request::AgentStarted { id: s.id.clone(), agent: Agent::Claude }), Response::Ok);
    d.kill9();
    d.restart();
    assert_eq!(d.list().into_iter().find(|x| x.id == s.id).unwrap().running, Some(Agent::Claude));
}

#[test]
fn status_lists_warnings() {
    let mut d = Daemon::start();
    assert_eq!(d.request(&Request::Status), Response::Status { warnings: vec![] });
    let s = d.created("a");
    d.kill9();
    let newer = serde_json::to_vec(&serde_json::json!({"version": 99, "future": true, "sessions": [
        {"id": s.id, "name": "a", "agent": "shell", "cwd": "/tmp", "state": "idle", "agent_session_id": null}
    ], "workspaces": []}))
    .unwrap();
    std::fs::write(d.layout().store_file(), &newer).unwrap();

    d.restart();
    let Response::Status { warnings } = d.request(&Request::Status) else { panic!("not a Status") };
    assert_eq!(warnings, ["The saved canvas is from a newer cthux. This one doesn't save over it."]);
    let pos = Pos { x: 5, y: 6 };
    assert_eq!(d.request(&Request::SetPosition { id: s.id.clone(), position: pos }), Response::Ok);
    assert_eq!(std::fs::read(d.layout().store_file()).unwrap(), newer, "byte-identical");
}

/// What a fake holder saw on one connection.
#[derive(Default)]
struct FakeConn {
    kinds: Vec<FrameKind>,
    closed: bool,
}

/// A holder that is only a socket and a meta in `run/`, speaking holder
/// protocol `proto`: it answers `Hello` and records, per connection, the
/// kinds of the frames it gets. Both pids in its meta are a `sleep` it
/// started, so liveness checks see a live holder and the Daemon's drop
/// kills only that.
struct FakeHolder {
    id: String,
    layout: Layout,
    conns: Arc<Mutex<Vec<FakeConn>>>,
    /// Write ends, in accept order.
    writers: Arc<Mutex<Vec<UnixStream>>>,
    stop: Arc<AtomicBool>,
    sleeper: Child,
}

impl FakeHolder {
    /// Before rlyehd starts: it finds the holder in `run/`. With
    /// `drop_first_watch`, the first connection is closed right after its
    /// `Watch`.
    fn start(layout: &Layout, id: &str, proto: u16, drop_first_watch: bool) -> FakeHolder {
        std::fs::create_dir_all(layout.run_dir()).unwrap();
        let sleeper = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let meta = HolderMeta {
            id: id.into(),
            name: format!("fake-{id}"),
            agent: Agent::Shell,
            cwd: "/tmp".into(),
            holder_pid: sleeper.id(),
            child_pid: sleeper.id(),
            created_at: "2026-12-22T10:00:00Z".into(),
            proto,
        };
        std::fs::write(layout.holder_meta(id), serde_json::to_vec(&meta).unwrap()).unwrap();
        let listener = UnixListener::bind(layout.holder_socket(id)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let fake = FakeHolder {
            id: id.into(),
            layout: layout.clone(),
            conns: Arc::default(),
            writers: Arc::default(),
            stop: Arc::default(),
            sleeper,
        };
        let (conns, writers, stop) = (fake.conns.clone(), fake.writers.clone(), fake.stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((s, _)) => {
                        // macOS: an accepted socket inherits O_NONBLOCK.
                        s.set_nonblocking(false).unwrap();
                        let n = {
                            let mut c = conns.lock().unwrap();
                            c.push(FakeConn::default());
                            c.len() - 1
                        };
                        writers.lock().unwrap().push(s.try_clone().unwrap());
                        let conns = conns.clone();
                        std::thread::spawn(move || fake_serve(s, n, proto, drop_first_watch && n == 0, &conns));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                    Err(e) => panic!("fake holder accept: {e}"),
                }
            }
        });
        fake
    }

    /// The frame kinds each connection sent, in accept order.
    fn kinds(&self) -> Vec<Vec<FrameKind>> {
        self.conns.lock().unwrap().iter().map(|c| c.kinds.clone()).collect()
    }

    fn closed(&self, conn: usize) -> bool {
        self.conns.lock().unwrap().get(conn).is_some_and(|c| c.closed)
    }

    /// Ends the process its meta names, as if the holder died.
    fn kill_process(&mut self) {
        self.sleeper.kill().unwrap();
        // Reaped: `kill(pid, 0)` on a zombie still succeeds.
        self.sleeper.wait().unwrap();
    }

    fn close(&self, conn: usize) {
        self.writers.lock().unwrap()[conn].shutdown(std::net::Shutdown::Both).unwrap();
    }

    fn send(&self, conn: usize, kind: FrameKind, payload: &[u8]) {
        let mut buf = vec![];
        encode(&Frame { kind, payload: payload.to_vec() }, &mut buf);
        self.writers.lock().unwrap()[conn].write_all(&buf).unwrap();
    }
}

impl Drop for FakeHolder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // First: the Daemon's drop must never signal the pid once it is free.
        let _ = std::fs::remove_file(self.layout.holder_meta(&self.id));
        let _ = self.sleeper.kill();
        let _ = self.sleeper.wait();
    }
}

fn fake_serve(mut s: UnixStream, n: usize, proto: u16, drop_after_watch: bool, conns: &Mutex<Vec<FakeConn>>) {
    let mut dec = FrameDecoder::new();
    let mut buf = [0u8; 4096];
    'conn: loop {
        while let Ok(Some(f)) = dec.next_frame() {
            conns.lock().unwrap()[n].kinds.push(f.kind);
            match f.kind {
                FrameKind::Hello => {
                    let mut out = vec![];
                    encode(&Frame { kind: FrameKind::Hello, payload: proto.to_be_bytes().to_vec() }, &mut out);
                    if s.write_all(&out).is_err() {
                        break 'conn;
                    }
                }
                FrameKind::Watch if drop_after_watch => {
                    let _ = s.shutdown(std::net::Shutdown::Both);
                    break 'conn;
                }
                _ => {}
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(k) => dec.push(&buf[..k]),
        }
    }
    conns.lock().unwrap()[n].closed = true;
}

fn ids(list: Vec<SessionInfo>) -> Vec<String> {
    list.into_iter().map(|s| s.id).collect()
}

#[test]
fn output_is_saved_while_running() {
    let mut d = Daemon::start();
    let s = d.created("s1");
    let file = d.layout().scrollback_file(&s.id);
    let saved = |needle: &[u8]| std::fs::read(&file).is_ok_and(|b| contains(&b, needle));
    let mut h = Holder::connect(&s.socket);
    let mut out = h.attach();
    h.send(FrameKind::Input, b"echo marker-1\n");
    h.output_until(&mut out, b"marker-1");
    wait_for("marker-1 in the scrollback", Duration::from_secs(2), || saved(b"marker-1"));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);

    d.kill9();
    d.restart();
    assert!(saved(b"marker-1"), "{:?}", String::from_utf8_lossy(&std::fs::read(&file).unwrap()));

    // The restarted rlyehd saves from its own watch connection.
    h.send(FrameKind::Input, b"echo marker-2\n");
    h.output_until(&mut out, b"marker-2");
    wait_for("marker-2 in the scrollback", Duration::from_secs(2), || saved(b"marker-2"));
    assert!(saved(b"marker-1"), "{:?}", String::from_utf8_lossy(&std::fs::read(&file).unwrap()));
}

#[test]
fn an_old_holder_gets_no_watch_frame() {
    let mut d = Daemon::start();
    d.kill9();
    let fake = FakeHolder::start(&d.layout(), "f1a2b3c4", 1, false);
    d.restart();
    assert_eq!(ids(d.list()), ["f1a2b3c4"]);
    assert_eq!(fake.kinds(), [[FrameKind::Hello]]);

    let mut sub = d.ctl();
    sub.subscribe();
    fake.send(0, FrameKind::Exited, &exited_payload(0));
    assert_eq!(sub.event(), Event::SessionRemoved { id: "f1a2b3c4".into() });
    // Everything rlyehd ever sent on it, up to its close.
    wait_for("rlyehd to close the watch connection", T, || fake.closed(0));
    assert_eq!(fake.kinds(), [[FrameKind::Hello]]);
    assert!(!d.layout().scrollback_file("f1a2b3c4").exists());
}

#[test]
fn a_dropped_watch_reconnects() {
    let mut d = Daemon::start();
    d.kill9();
    let fake = FakeHolder::start(&d.layout(), "f2a2b3c4", 2, true);
    d.restart();
    let watched = [FrameKind::Hello, FrameKind::Watch];
    wait_for("a second Hello and Watch", T, || fake.kinds().get(1).is_some_and(|k| k[..] == watched));
    assert_eq!(fake.kinds(), [watched, watched]);
    assert_eq!(ids(d.list()), ["f2a2b3c4"]);
}

#[test]
fn a_watch_ends_when_its_holder_is_gone() {
    let mut d = Daemon::start();
    d.kill9();
    let mut fake = FakeHolder::start(&d.layout(), "f3a2b3c4", 2, false);
    d.restart();
    let watched = [FrameKind::Hello, FrameKind::Watch];
    wait_for("the Watch", T, || fake.kinds().first().is_some_and(|k| k[..] == watched));
    let mut sub = d.ctl();
    sub.subscribe();
    // Its socket still answers, but its process is gone: no new connection.
    fake.kill_process();
    fake.close(0);
    assert_eq!(sub.event(), Event::SessionRemoved { id: "f3a2b3c4".into() });
    assert_eq!(fake.kinds(), [watched]);
}

#[test]
fn relative_cthux_home_survives_the_chdir() {
    // rlyehd changes to the user's home at startup; a relative CTHUX_HOME
    // must still point at the same folder.
    let name = format!("cxrel-{:x}", std::process::id());
    let abs = PathBuf::from("/tmp").join(&name);
    let _ = std::fs::remove_dir_all(&abs);
    std::fs::create_dir_all(abs.join("zdot")).unwrap();
    let mut p = Command::new(BIN)
        .current_dir("/tmp")
        .env("CTHUX_HOME", &name)
        .env("CTHUX_SHELL", "/bin/zsh")
        .env("ZDOTDIR", abs.join("zdot"))
        .env("CTHUX_HOLDER_BIN", holder_bin())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let sock = Layout { home: abs.clone() }.control_socket();
    wait_for("rlyehd to answer List", T, || {
        Ctl::connect(&sock).is_ok_and(|mut c| matches!(c.request(&Request::List), Response::Sessions { .. }))
    });
    p.kill().unwrap();
    p.wait().unwrap();
    let _ = std::fs::remove_dir_all(&abs);
}
