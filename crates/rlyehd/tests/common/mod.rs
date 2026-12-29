//! Helpers for tests through a real `rlyehd` on a temp `CTHUX_HOME`: the
//! service, its control socket, and the holders it spawns.
// Each test crate uses a part of them.
#![allow(dead_code)]

use cthux_proto::*;
use serde_json::json;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const T: Duration = Duration::from_secs(10);

/// A short, unique `/tmp/cxt-…` dir (socket paths must stay <= 103 bytes),
/// removed on drop.
pub struct Home(pub PathBuf);

impl Home {
    pub fn new() -> Home {
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos();
        let p = PathBuf::from(format!("/tmp/cxt-{:x}-{}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), nanos));
        std::fs::create_dir_all(&p).unwrap();
        Home(p)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // A program that is just ending may still write into it.
        for _ in 0..10 {
            let _ = std::fs::remove_dir_all(&self.0);
            if !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub fn write_exec(p: &Path, body: &str) {
    std::fs::write(p, body).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The start of a stub `claude`: `--help` knows the flags cthux passes, as
/// the real one does. The shim asks before the first start.
pub const CLAUDE_HELP: &str = "#!/bin/sh\n[ \"$1\" = --help ] && echo ' --system-prompt-snapshot <mode>' && exit 0\n";

/// `cthux-holder` and `cthux-hook` from the same target dir; built once.
pub fn sibling(name: &str) -> PathBuf {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let st = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "-p", "cthux-holder", "-p", "cthux-hook"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo");
        assert!(st.success(), "cargo build helpers: {st}");
    });
    Path::new(env!("CARGO_BIN_EXE_rlyehd")).with_file_name(name)
}

pub fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + T;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

/// One `rlyehd` with the real `cthux-hook`, whose sessions run `/bin/zsh`
/// and never see the real user's files or a real `claude`:
/// - the user's `ZDOTDIR` is `zdot()`, empty until a test writes dotfiles
///   there (before it creates the session that should read them), and
///   `HOME` is `<home>/h`;
/// - `PATH` is `stubs()` and the system dirs; `zdot()/.zprofile` puts
///   `stubs()` first again after macOS's `path_helper` has reordered it.
///
/// Drop kills it and every holder (and holder child) it left.
pub struct Daemon {
    pub home: Home,
    proc_: Option<Child>,
    /// Extra environment for rlyehd at every start (test-only overrides).
    env: Vec<(String, String)>,
}

impl Daemon {
    pub fn start() -> Daemon {
        Daemon::start_with(&[])
    }

    /// `env`: extra environment for rlyehd, at this start and every later one.
    pub fn start_with(env: &[(&str, &str)]) -> Daemon {
        Daemon::start_prepared(env, |_| {})
    }

    /// `start_with`; `prepare` runs before rlyehd starts, for files it needs
    /// from the beginning.
    pub fn start_prepared(env: &[(&str, &str)], prepare: impl FnOnce(&Daemon)) -> Daemon {
        let env = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let mut d = Daemon { home: Home::new(), proc_: None, env };
        for dir in [d.zdot(), d.stubs(), d.home.0.join("h")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(d.zdot().join(".zprofile"), format!("path=('{}' $path)\n", d.stubs().display())).unwrap();
        prepare(&d);
        d.spawn(&[]);
        d
    }

    pub fn zdot(&self) -> PathBuf {
        self.home.0.join("zdot")
    }

    pub fn stubs(&self) -> PathBuf {
        self.home.0.join("stubs")
    }

    /// Starts rlyehd (again, after `kill_rlyehd`) and waits until it
    /// answers `List`. `env` goes on top of the daemon's own, for this start.
    pub fn spawn(&mut self, env: &[(&str, &str)]) {
        assert!(self.proc_.is_none(), "already running");
        let home = &self.home.0;
        // Appended: the log of every start shows on a failure.
        let log = std::fs::OpenOptions::new().create(true).append(true).open(home.join("rlyehd.log")).unwrap();
        let proc_ = Command::new(env!("CARGO_BIN_EXE_rlyehd"))
            .env("CTHUX_END_GRACE_MS", "0")
            .env("CTHUX_HOME", home)
            .env("CTHUX_SHELL", "/bin/zsh")
            .env("ZDOTDIR", self.zdot())
            .env("HOME", home.join("h"))
            .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", self.stubs().display()))
            .env("CTHUX_HOLDER_BIN", sibling("cthux-holder"))
            .env("CTHUX_HOOK_BIN", sibling("cthux-hook"))
            // Never the user's Keychain, nor Linear itself.
            .env("CTHUX_LINEAR_KEY_FILE", home.join("linear-key"))
            .env("CTHUX_LINEAR_BIN", Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs/linear"))
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        self.proc_ = Some(proc_);
        let sock = self.layout().control_socket();
        wait_for("rlyehd to answer List", || {
            // A child that the killed one was just starting can hold the old
            // socket for a moment: the connection then ends without an answer.
            Ctl::connect(&sock).is_ok_and(|mut c| matches!(c.answer(&Request::List), Some(Response::Sessions { .. })))
        });
    }

    /// Kills rlyehd only (SIGKILL); holders keep running.
    pub fn kill_rlyehd(&mut self) {
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }

    pub fn layout(&self) -> Layout {
        Layout { home: self.home.0.clone() }
    }

    pub fn ctl(&self) -> Ctl {
        Ctl::connect(&self.layout().control_socket()).unwrap()
    }

    pub fn create(&self, name: &str, agent: Agent, cwd: &Path) -> SessionInfo {
        let req = Request::Create { name: name.into(), agent, cwd: cwd.into(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None };
        match self.ctl().request(&req) {
            Response::Created { session } => session,
            r => panic!("create {name}: {r:?}"),
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        for e in std::fs::read_dir(self.layout().run_dir()).into_iter().flatten().flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if !f.ends_with(".json") || f.ends_with(".exit.json") {
                continue;
            }
            if let Some(m) = std::fs::read(e.path()).ok().and_then(|m| serde_json::from_slice::<HolderMeta>(&m).ok()) {
                // Never 0, 1 or a negative pid (a group, or every process).
                for pid in [m.child_pid, m.holder_pid] {
                    if let Ok(pid @ 2..) = i32::try_from(pid) {
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                }
            }
        }
        if std::thread::panicking() {
            if let Ok(log) = std::fs::read_to_string(self.home.0.join("rlyehd.log")) {
                eprintln!("--- rlyehd.log ---\n{log}--- end ---");
            }
        }
    }
}

/// A JSON-lines control-socket client.
pub struct Ctl {
    s: UnixStream,
    buf: Vec<u8>,
}

impl Ctl {
    pub fn connect(path: &Path) -> std::io::Result<Ctl> {
        Ok(Ctl { s: UnixStream::connect(path)?, buf: vec![] })
    }

    pub fn send(&mut self, r: &Request) {
        let mut line = serde_json::to_vec(r).unwrap();
        line.push(b'\n');
        self.s.write_all(&line).unwrap();
    }

    /// The next line, or `None` if none comes by `deadline`.
    pub fn line_by(&mut self, deadline: Instant) -> Option<String> {
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return Some(String::from_utf8(line).unwrap());
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let _ = self.s.set_read_timeout(Some(deadline - now));
            match self.s.read(&mut chunk) {
                Ok(0) => panic!("rlyehd closed the connection"),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => panic!("read: {e}"),
            }
        }
    }

    /// The response to `r`; events in between are skipped.
    /// `None`: the connection ended without an answer, or takes too long.
    fn answer(&mut self, r: &Request) -> Option<Response> {
        let mut line = serde_json::to_vec(r).unwrap();
        line.push(b'\n');
        self.s.write_all(&line).ok()?;
        self.s.set_read_timeout(Some(T)).ok()?;
        let mut answer = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(&self.s), &mut answer).ok()?;
        serde_json::from_str(&answer).ok()
    }

    pub fn request(&mut self, r: &Request) -> Response {
        self.send(r);
        let deadline = Instant::now() + T;
        loop {
            let l = self.line_by(deadline).unwrap_or_else(|| panic!("no response to {r:?} within {T:?}"));
            if let Ok(r) = serde_json::from_str::<Response>(&l) {
                return r;
            }
        }
    }

    pub fn subscribe(&mut self) {
        assert_eq!(self.request(&Request::Subscribe), Response::Ok);
    }

    /// The next event, or `None` if none comes by `deadline`.
    pub fn event_by(&mut self, deadline: Instant) -> Option<Event> {
        let l = self.line_by(deadline)?;
        Some(serde_json::from_str(&l).unwrap_or_else(|e| panic!("not an event ({e}): {l}")))
    }
}

/// A holder client speaking the v1 frame protocol.
pub struct Holder {
    s: UnixStream,
    dec: FrameDecoder,
}

impl Holder {
    pub fn connect(path: &Path) -> Holder {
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

    /// Hello + Attach at 80x24; returns the Replay payload.
    pub fn attach(&mut self) -> Vec<u8> {
        self.send(FrameKind::Hello, &hello_payload());
        let f = self.frame();
        assert_eq!(f.kind, FrameKind::Hello);
        self.send(FrameKind::Attach, &size_payload(Size { cols: 80, rows: 24 }));
        let f = self.frame();
        assert_eq!(f.kind, FrameKind::Replay);
        f.payload
    }

    /// Types `bytes` into the session.
    pub fn input(&mut self, bytes: &[u8]) {
        self.send(FrameKind::Input, bytes);
    }

    /// Collects Output into `acc` until it contains `needle`.
    pub fn output_until(&mut self, acc: &mut Vec<u8>, needle: &[u8]) {
        while !contains(acc, needle) {
            let f = self.frame();
            assert_eq!(f.kind, FrameKind::Output, "waiting for {:?}", String::from_utf8_lossy(needle));
            acc.extend_from_slice(&f.payload);
        }
    }
}

/// A daemon whose `claude` runs `then` (sh).
pub fn daemon(then: &str) -> Daemon {
    Daemon::start_prepared(&[], |d| write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}{then}\n")))
}

pub const WAITS: &str = "exec /bin/sleep 60";

pub fn create(d: &Daemon, name: &str, agent: Agent, orchestrator: bool, parent: Option<&str>, workspace: Option<&str>) -> SessionInfo {
    let (parent, workspace) = (parent.map(Into::into), workspace.map(Into::into));
    let req = Request::Create { name: name.into(), agent, cwd: "/tmp".into(), workspace, parent, position: None, orchestrator, answers: false, instructions: None };
    match d.ctl().request(&req) {
        Response::Created { session } => session,
        r => panic!("create {name}: {r:?}"),
    }
}

pub fn lead(d: &Daemon) -> SessionInfo {
    create(d, "lead", Agent::Claude, true, None, None)
}

/// A new Claude below `parent` that has had a turn and is idle.
pub fn idle_child(d: &Daemon, name: &str, parent: &str) -> SessionInfo {
    let s = create(d, name, Agent::Claude, false, Some(parent), None);
    turn(d, &s.id, "hi", "Done.");
    s
}

pub fn hook(d: &Daemon, id: &str, payload: serde_json::Value) {
    assert_eq!(d.ctl().request(&Request::Hook { id: id.into(), payload, agent: Some(Agent::Claude) }), Response::Ok);
}

pub fn turn(d: &Daemon, id: &str, prompt: &str, answer: &str) {
    hook(d, id, json!({"hook_event_name": "UserPromptSubmit", "prompt": prompt}));
    hook(d, id, json!({"hook_event_name": "Stop", "last_assistant_message": answer}));
}

pub fn sessions(d: &Daemon) -> Vec<SessionInfo> {
    match d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions,
        r => panic!("list: {r:?}"),
    }
}

pub fn session(d: &Daemon, id: &str) -> SessionInfo {
    sessions(d).into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no session {id}"))
}

/// Why it was refused.
pub fn refusal(r: Response) -> String {
    match r {
        Response::Error { code: ErrorCode::BadRequest, message, .. } => message,
        r => panic!("not refused: {r:?}"),
    }
}

pub fn store(d: &Daemon) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(d.layout().store_file()).unwrap()).unwrap()
}
