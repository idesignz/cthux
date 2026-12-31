//! The app's Rust side against the real binaries: `term_bridge` against a
//! `cthux-holder`, `rlyeh_client` starting and talking to an `rlyehd`.

use cthux_app_lib::rlyeh_client::RlyehClient;
use cthux_app_lib::term_bridge::{Bridge, Chunk, StreamEnd};
use cthux_proto::*;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const T: Duration = Duration::from_secs(10);

/// Where cargo puts the service binaries, after building them (cargo says
/// where; the test executable itself may live elsewhere).
fn bin_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let out = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "--message-format=json", "-p", "rlyehd", "-p", "cthux-holder", "-p", "cthux-hook"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stderr(Stdio::inherit())
            .output()
            .expect("run cargo");
        assert!(out.status.success(), "cargo build: {}", out.status);
        let exe = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .find_map(|v| v["executable"].as_str().map(PathBuf::from))
            .expect("cargo reported no executable");
        exe.parent().unwrap().to_path_buf()
    })
    .clone()
}

/// A short, unique `/tmp/cxa-…` dir (socket paths must stay <= 103 bytes).
fn temp_home() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos();
    let p = PathBuf::from(format!("/tmp/cxa-{:x}-{}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), nanos));
    std::fs::create_dir_all(&p).unwrap();
    p
}

async fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + T;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn kill(pid: u32) {
    // Never 0, 1 or a negative pid (a group, or every process).
    if let Ok(pid @ 2..) = i32::try_from(pid) {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

struct Holder {
    home: PathBuf,
    proc_: Child,
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.proc_.kill();
        let _ = self.proc_.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

const ID: &str = "ab12cd34";

fn holder(script: &str) -> Holder {
    let home = temp_home();
    let proc_ = Command::new(bin_dir().join("cthux-holder"))
        .args(["--id", ID, "--name", "t", "--agent", "shell", "--cwd"])
        .arg(&home)
        .args(["--", "/bin/sh", "-c", script])
        .env("CTHUX_HOME", &home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let h = Holder { home, proc_ };
    let meta = Layout { home: h.home.clone() }.holder_meta(ID);
    let deadline = Instant::now() + T;
    while !meta.exists() {
        assert!(Instant::now() < deadline, "holder meta");
        std::thread::sleep(Duration::from_millis(20));
    }
    h
}

/// What an attachment delivered: all bytes so far, and its end, if any.
#[derive(Default)]
struct Got {
    bytes: Vec<u8>,
    ends: Vec<StreamEnd>,
    /// `bytes.len()` at each `Chunk::ReplayEnd`.
    replay_ends: Vec<usize>,
    /// Bytes chunks and markers in order: `Some(len)` or `None` for a replay end.
    order: Vec<Option<usize>>,
}

type Sink = Arc<Mutex<Got>>;

fn sink() -> (Sink, impl FnMut(Chunk) -> bool + Send + 'static) {
    let got: Sink = Arc::default();
    let g = got.clone();
    (got, move |c: Chunk| {
        let mut g = g.lock().unwrap();
        match c {
            Chunk::Bytes(b) => {
                g.order.push(Some(b.len()));
                g.bytes.extend_from_slice(&b);
            }
            Chunk::ReplayEnd => {
                g.order.push(None);
                let n = g.bytes.len();
                g.replay_ends.push(n);
            }
            Chunk::End(e) => g.ends.push(e),
        }
        true
    })
}

#[tokio::test]
async fn bridge_streams_output_input_and_replay() {
    let h = holder("printf 'ready\\n'; exec cat");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::default();

    let (out, on_bytes) = sink();
    let a = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_bytes).await.unwrap();
    wait_for("ready", || contains(&out.lock().unwrap().bytes, b"ready")).await;
    bridge.input(a, "héllo\n".as_bytes()).unwrap();
    bridge.resize(a, Size { cols: 100, rows: 30 }).unwrap();
    wait_for("echo", || contains(&out.lock().unwrap().bytes, "héllo".as_bytes())).await;

    // A second attachment gets everything so far as its replay.
    let (out2, on_bytes2) = sink();
    let b = bridge.attach(&sock, Size { cols: 100, rows: 30 }, on_bytes2).await.unwrap();
    assert_ne!(a, b);
    wait_for("replay", || {
        let o = &out2.lock().unwrap().bytes;
        contains(o, b"ready") && contains(o, "héllo".as_bytes())
    })
    .await;

    bridge.detach(a);
    assert!(bridge.input(a, b"x").is_err(), "detached handle still takes input");
    bridge.input(b, b"after\n").unwrap();
    wait_for("input on the other attachment", || contains(&out2.lock().unwrap().bytes, b"after")).await;
    bridge.detach_all();
    assert!(bridge.input(b, b"x").is_err());
}

#[tokio::test]
async fn replay_end_is_marked_between_replay_and_live_output() {
    // Output keeps coming, so the Replay frame and the first Output frames
    // tend to arrive in one socket read; the marker must still sit exactly
    // after the replay's bytes.
    let h = holder("printf 'before\\n'; i=0; while :; do i=$((i+1)); echo tick-$i; sleep 0.002; done");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::default();
    let (first, on_first) = sink();
    let a = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_first).await.unwrap();
    wait_for("before", || contains(&first.lock().unwrap().bytes, b"before")).await;
    bridge.detach(a);

    for _ in 0..5 {
        let (got, on_chunk) = sink();
        let b = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
        wait_for("ticks after the replay", || {
            let g = got.lock().unwrap();
            g.replay_ends.first().is_some_and(|&at| contains(&g.bytes[at..], b"tick-"))
        })
        .await;
        bridge.detach(b);
        let g = got.lock().unwrap();
        assert_eq!(g.replay_ends.len(), 1, "{:?}", g.order);
        // The replay is one chunk, then the marker, then live output.
        assert!(matches!(g.order[..2], [Some(n), None] if n == g.replay_ends[0]), "{:?}", g.order);
        assert!(contains(&g.bytes[..g.replay_ends[0]], b"before"));
        assert!(!contains(&g.bytes[g.replay_ends[0]..], b"before"));
    }
}

#[tokio::test]
async fn detach_flushes_queued_input() {
    // Keys queued on an attachment right before its detach (typed while a
    // re-attach was in flight) still reach the program.
    let h = holder("stty raw -echo; exec cat > \"$CTHUX_HOME/typed\"");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::default();
    let (_got, on_chunk) = sink();
    let a = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
    let mut typed = Vec::new();
    for i in 0..2000 {
        typed.extend_from_slice(format!("key-{i:05}\n").as_bytes());
    }
    typed.extend_from_slice(b"the-end\n");
    // Queued only: on this single-threaded runtime the writer has not run yet.
    bridge.input(a, &typed).unwrap();
    bridge.detach(a);
    assert!(bridge.input(a, b"x").is_err(), "detached handle still takes input");
    let file = h.home.join("typed");
    wait_for("the queued input", || std::fs::read(&file).is_ok_and(|b| contains(&b, b"the-end"))).await;
    assert_eq!(std::fs::read(&file).unwrap(), typed);
}

#[tokio::test]
async fn reader_pauses_above_high_watermark_until_acked() {
    const HIGH: usize = 256 * 1024;
    const LOW: usize = 64 * 1024;
    // ~1.6 MB/s: the pause is visible long before the holder's 8 MiB budget
    // for this client runs out.
    let h = holder("while :; do head -c 32768 /dev/zero | tr '\\0' x; sleep 0.02; done");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::with_watermarks(HIGH, LOW);
    let (got, on_chunk) = sink();
    let a = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
    let delivered = || got.lock().unwrap().bytes.len();

    wait_for("the high watermark", || delivered() > HIGH).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let paused = delivered();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(delivered(), paused, "kept reading without acks");
    // At most one socket read past the mark.
    assert!(paused <= HIGH + 64 * 1024 + 64, "delivered {paused} unacked bytes");
    assert!(got.lock().unwrap().ends.is_empty());

    // Acking below the low watermark resumes delivery.
    bridge.ack(a, paused).unwrap();
    wait_for("delivery to resume", || delivered() > paused + 64 * 1024).await;
    assert!(got.lock().unwrap().ends.is_empty());
    assert!(bridge.ack(a + 100, 1).is_err(), "ack for an unknown handle");
}

#[tokio::test]
async fn input_still_flows_after_the_holder_drops_the_output_stream() {
    // `yes` floods the output while `cat` writes what is typed to a file.
    let h = holder("yes flood-flood-flood-flood > /dev/tty & exec cat > \"$CTHUX_HOME/typed\"");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::with_watermarks(256 * 1024, 64 * 1024);
    let (got, on_chunk) = sink();
    let a = bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
    // Not acked: the reader pauses, the holder's 8 MiB budget for this
    // client runs out and it drops the output connection.
    wait_for("the high watermark", || got.lock().unwrap().bytes.len() > 256 * 1024).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    // Typing still reaches the program.
    bridge.input(a, b"still-here\n").unwrap();
    let typed = h.home.join("typed");
    wait_for("typed input", || std::fs::read(&typed).is_ok_and(|b| contains(&b, b"still-here"))).await;
    // Once the page catches up, the reader finds the dropped stream.
    let mut acked = 0;
    wait_for("the end of the dropped stream", || {
        let g = got.lock().unwrap();
        bridge.ack(a, g.bytes.len() - acked).unwrap();
        acked = g.bytes.len();
        !g.ends.is_empty()
    })
    .await;
    assert_eq!(got.lock().unwrap().ends, vec![StreamEnd::Disconnected]);
}

#[tokio::test]
async fn stream_end_is_signalled() {
    // The program exits: Exited with its code, after its output.
    let h = holder("printf 'bye\\n'; sleep 0.5; exit 3");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let bridge = Bridge::default();
    let (got, on_chunk) = sink();
    bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
    wait_for("exited", || !got.lock().unwrap().ends.is_empty()).await;
    {
        let g = got.lock().unwrap();
        assert_eq!(g.ends, vec![StreamEnd::Exited { code: 3 }]);
        assert!(contains(&g.bytes, b"bye"));
    }
    drop(h);

    // The holder goes away: Disconnected.
    let mut h = holder("exec cat");
    let sock = Layout { home: h.home.clone() }.holder_socket(ID);
    let (got, on_chunk) = sink();
    bridge.attach(&sock, Size { cols: 80, rows: 24 }, on_chunk).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    h.proc_.kill().unwrap();
    wait_for("disconnected", || !got.lock().unwrap().ends.is_empty()).await;
    assert_eq!(got.lock().unwrap().ends, vec![StreamEnd::Disconnected]);
    assert_eq!(serde_json::to_string(&StreamEnd::Exited { code: 0 }).unwrap(), r#"{"end":"exited","code":0}"#);
    assert_eq!(serde_json::to_string(&StreamEnd::Disconnected).unwrap(), r#"{"end":"disconnected"}"#);
}

#[tokio::test]
async fn bridge_attach_to_a_missing_holder_fails() {
    let home = temp_home();
    let r = Bridge::default().attach(&home.join("nope.sock"), Size { cols: 80, rows: 24 }, |_: Chunk| true).await;
    assert!(r.is_err());
    let _ = std::fs::remove_dir_all(&home);
}

/// Kills every rlyehd a test's clients started and every holder it left, then
/// removes the home.
struct Cleanup {
    home: PathBuf,
    /// Those the test started without a client.
    rlyehds: Vec<u32>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for pid in self.rlyehds.iter().copied().chain(started_rlyehds(&self.home)) {
            kill(pid);
        }
        for pid in holder_pids(&self.home.join("run")) {
            kill(pid);
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// The rlyehds on `home` that this process started. Asked of `ps`, because a
/// client knows only the last one it started, and a test that fails early
/// never gets to ask it.
fn started_rlyehds(home: &Path) -> Vec<u32> {
    let out = match Command::new("/bin/ps").args(["-AEwwo", "pid=,ppid=,command="]).output() {
        Ok(out) if out.status.success() => out,
        // Runs in a drop: a panic here could abort the whole test run.
        failed => {
            // Not its output: that has the environment of every process.
            eprintln!("can't look for rlyehds left on {}: {:?}", home.display(), failed.map(|out| out.status));
            return vec![];
        }
    };
    let on_home = format!("CTHUX_HOME={}", home.display());
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let parent: u32 = words.next()?.parse().ok()?;
            (parent == std::process::id() && words.any(|w| w == on_home)).then_some(pid)
        })
        .collect()
}

fn holder_pids(run: &Path) -> Vec<u32> {
    let Ok(rd) = std::fs::read_dir(run) else { return vec![] };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json") && !e.file_name().to_string_lossy().ends_with(".exit.json"))
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<HolderMeta>(&b).ok())
        .map(|m| m.holder_pid)
        .collect()
}

/// A client on `home` that starts `rlyehd` if none answers.
fn test_client(home: &Path, rlyehd: PathBuf) -> RlyehClient {
    std::fs::create_dir_all(home.join("zdot")).unwrap();
    let mut client = RlyehClient::new(Layout { home: home.to_path_buf() });
    client.rlyehd = Some(rlyehd);
    // Empty ZDOTDIR: the session shell never runs the user's dotfiles.
    client.env = vec![
        ("CTHUX_END_GRACE_MS".into(), "0".into()),
        ("CTHUX_SHELL".into(), "/bin/zsh".into()),
        ("ZDOTDIR".into(), home.join("zdot").display().to_string()),
        ("CTHUX_HOLDER_BIN".into(), bin_dir().join("cthux-holder").display().to_string()),
        // Never the user's Keychain.
        ("CTHUX_LINEAR_KEY_FILE".into(), home.join("linear-key").display().to_string()),
        ("CTHUX_LINEAR_BIN".into(), "/usr/bin/false".into()),
    ];
    client
}

fn alive(pid: u32) -> bool {
    i32::try_from(pid).is_ok_and(|p| p > 1 && unsafe { libc::kill(p, 0) } == 0)
}

#[tokio::test]
async fn cleanup_ends_an_rlyehd_that_never_answered() {
    let home = temp_home();
    let cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = test_client(&home, bin_dir().join("rlyehd"));
    // Given up right after the start, before the socket is there.
    assert!(tokio::time::timeout(Duration::ZERO, client.list()).await.is_err());
    let pid = client.started_pid().await.expect("client started rlyehd");
    assert!(alive(pid));
    drop(cleanup);
    wait_for("rlyehd to end", || !alive(pid)).await;
}

#[tokio::test]
async fn client_replaces_an_rlyehd_that_predates_version() {
    let home = temp_home();
    let mut cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let sock = Layout { home: home.clone() }.control_socket();
    // An rlyehd from before `version`: it answers bad_request to it, and
    // knows no `shutdown` either.
    let script = r#"
import socket, sys
s = socket.socket(socket.AF_UNIX)
s.bind(sys.argv[1])
s.listen(8)
while True:
    c, _ = s.accept()
    for line in c.makefile("rb"):
        c.sendall(b'{"type":"error","code":"bad_request","message":"bad request: unknown variant","suggestion":null}\n')
"#;
    let mut old = Command::new("python3").args(["-c", script]).arg(&sock).spawn().unwrap();
    let old_pid = old.id();
    cleanup.rlyehds.push(old_pid);
    wait_for("the old rlyehd's socket", || std::os::unix::net::UnixStream::connect(&sock).is_ok()).await;
    // Reaped as soon as it exits, as launchd would.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(old.wait().unwrap()));

    let client = test_client(&home, bin_dir().join("rlyehd"));
    assert_eq!(client.list().await.unwrap(), vec![]);
    let st = rx.recv_timeout(T).expect("the old rlyehd is still running");
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&st), Some(libc::SIGTERM));
    let pid = client.started_pid().await.expect("started its own rlyehd");
    assert_ne!(pid, old_pid);
}

#[tokio::test]
async fn client_replaces_another_build_and_sessions_survive() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let first = test_client(&home, bin_dir().join("rlyehd"));
    let Response::Created { session } =
        first.request(&Request::Create { name: "s1".into(), agent: Agent::Shell, cwd: home.clone(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None }).await.unwrap()
    else {
        panic!("create failed")
    };
    let old_pid = first.started_pid().await.unwrap();

    // Another build: the same program, other bytes (as after a reinstall).
    let other = home.join("rlyehd-other");
    let mut bytes = std::fs::read(bin_dir().join("rlyehd")).unwrap();
    bytes.push(0);
    std::fs::write(&other, bytes).unwrap();
    std::fs::set_permissions(&other, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let second = test_client(&home, other.clone());
    let ids: Vec<String> = second.list().await.unwrap().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, std::slice::from_ref(&session.id), "the session did not survive the replacement");
    let new_pid = second.started_pid().await.expect("started the other build");
    assert!(!alive(old_pid), "the old rlyehd is still running");
    match second.request(&Request::Version).await.unwrap() {
        Response::Version { build, pid, .. } => assert_eq!((build, pid), (file_build_id(&other).unwrap(), new_pid)),
        r => panic!("version: {r:?}"),
    }
}

#[tokio::test]
async fn client_starts_rlyehd_detached_and_follows_sessions() {
    let home = temp_home();
    std::fs::create_dir_all(home.join("zdot")).unwrap();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));

    assert_eq!(client.list().await.unwrap(), vec![]);
    let pid = client.started_pid().await.expect("client started rlyehd");
    // Detached: its own session, so quitting the app never signals it.
    assert_eq!(unsafe { libc::getsid(pid as i32) }, pid as i32);
    assert!(home.join("rlyehd.log").exists());

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });

    let created = client.request(&Request::Create { name: "s1".into(), agent: Agent::Shell, cwd: home.clone(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None }).await.unwrap();
    let Response::Created { session } = created else { panic!("create: {created:?}") };
    assert_eq!(session.name, "s1");
    wait_for("session_added s1", || {
        events.lock().unwrap().iter().any(|e| matches!(e, Event::SessionAdded { session: s } if s.id == session.id))
    })
    .await;

    let again = client.request(&Request::Create { name: "s1".into(), agent: Agent::Shell, cwd: home.clone(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None }).await.unwrap();
    assert_eq!(
        again,
        Response::Error {
            code: ErrorCode::NameTaken,
            message: "name \"s1\" is taken".into(),
            suggestion: Some("s1-2".into())
        }
    );

    // A second client on the same home finds the running rlyehd.
    let other = RlyehClient::new(Layout { home: home.clone() });
    assert_eq!(other.list().await.unwrap().len(), 1);
    assert_eq!(other.started_pid().await, None);

    sub.abort();
}

#[tokio::test]
async fn client_creates_workspaces_and_tree_sessions() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });

    let ws = client.create_workspace("proj", &home).await.unwrap();
    assert_eq!(ws.name, "proj");
    assert!(client.list_workspaces().await.unwrap().iter().any(|w| w.id == ws.id));

    let root = client
        .create_session("root".into(), Agent::Shell, home.clone(), Some(ws.id.clone()), None, Some(Pos { x: 10, y: 20 }), false, false, None)
        .await
        .unwrap();
    assert_eq!(root.workspace.as_deref(), Some(ws.id.as_str()));
    assert_eq!(root.position, Some(Pos { x: 10, y: 20 }));
    let child = client
        .create_session("child".into(), Agent::Shell, home.clone(), Some(ws.id.clone()), Some(root.id.clone()), None, false, false, None)
        .await
        .unwrap();
    assert_eq!(child.workspace.as_deref(), Some(ws.id.as_str()));
    assert_eq!(child.parent.as_deref(), Some(root.id.as_str()));

    client.set_position(&child.id, Pos { x: -5, y: 7 }).await.unwrap();
    client.set_done(&child.id, true).await.unwrap();
    client.set_title(&child.id, Some("My words".into())).await.unwrap();
    let listed = client.list().await.unwrap();
    let got = listed.iter().find(|s| s.id == child.id).unwrap();
    assert_eq!(got.position, Some(Pos { x: -5, y: 7 }));
    assert!(got.done);
    assert_eq!(got.title.as_deref(), Some("My words"));

    client.set_parent(&child.id, None).await.unwrap();
    let parent = |l: Vec<SessionInfo>| l.into_iter().find(|s| s.id == child.id).unwrap().parent;
    assert_eq!(parent(client.list().await.unwrap()), None);
    client.set_parent(&child.id, Some(root.id.clone())).await.unwrap();
    assert_eq!(parent(client.list().await.unwrap()), Some(root.id.clone()));

    // Errors keep their code and suggestion.
    let err = client
        .create_session("root".into(), Agent::Shell, home.clone(), Some(ws.id.clone()), None, None, false, false, None)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NameTaken);
    assert_eq!(err.suggestion.as_deref(), Some("root-2"));
    assert_eq!(client.set_done("nosuch", true).await.unwrap_err().code, ErrorCode::BadRequest);
    client.dismiss_question(&child.id, None).await.unwrap();
    assert_eq!(client.dismiss_question("nosuch", Some(1)).await.unwrap_err().code, ErrorCode::BadRequest);

    // The subscription carries the workspace and the session changes.
    wait_for("workspace_added and session_updated", || {
        let evs = events.lock().unwrap();
        evs.iter().any(|e| matches!(e, Event::WorkspaceAdded { workspace } if workspace.id == ws.id))
            && evs.iter().any(|e| matches!(e, Event::SessionUpdated { session } if session.id == child.id && session.done))
    })
    .await;
    sub.abort();
}

#[tokio::test]
async fn client_creates_and_switches_an_orchestrator() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let mut client = test_client(&home, bin_dir().join("rlyehd"));
    // Its `claude` only waits: first on PATH, also after macOS's `path_helper`.
    let stubs = home.join("stubs");
    std::fs::create_dir_all(&stubs).unwrap();
    std::fs::write(stubs.join("claude"), "#!/bin/sh\n[ \"$1\" = --help ] && echo --system-prompt-snapshot && exit 0\nexec /bin/sleep 30\n").unwrap();
    std::fs::set_permissions(stubs.join("claude"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(home.join("zdot/.zprofile"), format!("path=('{}' $path)\n", stubs.display())).unwrap();
    client.env.push(("PATH".into(), format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", stubs.display())));

    client.list().await.unwrap();
    let lead = client
        .create_session("lead".into(), Agent::Claude, home.clone(), None, None, None, true, true, Some("Ask me.".into()))
        .await
        .unwrap();
    assert!(lead.orchestrator && lead.answers);
    assert_eq!(lead.instructions.as_deref(), Some("Ask me."));
    let text = client.orchestrator_text(None, Some(lead.id.clone()), true).await.unwrap();
    assert!(!text.fixed.is_empty() && !text.prefilled.is_empty());
    client.set_orchestrator(&lead.id, true, false, Some("Ask me twice.".into())).await.unwrap();
    let listed = client.list().await.unwrap();
    let lead = listed.iter().find(|s| s.id == lead.id).unwrap();
    assert_eq!((lead.answers, lead.instructions.as_deref()), (false, Some("Ask me twice.")));
    client.set_orchestrator(&lead.id, false, false, None).await.unwrap();
    assert!(client.list().await.unwrap().iter().all(|s| !s.orchestrator));
}

#[tokio::test]
async fn a_removed_workspace_is_reported_also_after_a_reconnect() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));
    let shop = client.create_workspace("shop", &home).await.unwrap().id;
    let first = client.started_pid().await;
    let away = client.create_workspace("away", &home).await.unwrap().id;
    let s = client.create_session("s".into(), Agent::Shell, home.clone(), Some(shop.clone()), None, None, false, false, None).await.unwrap();

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });
    let seen = |want: Event| events.lock().unwrap().contains(&want);
    wait_for("both workspaces", || {
        let evs = events.lock().unwrap();
        [&shop, &away].iter().all(|id| evs.iter().any(|e| matches!(e, Event::WorkspaceAdded { workspace } if &workspace.id == *id)))
    })
    .await;

    client.remove_workspace(&shop).await.unwrap();
    wait_for("the removal", || seen(Event::SessionRemoved { id: s.id.clone() }) && seen(Event::WorkspaceRemoved { id: shop.clone() })).await;
    let err = client.remove_workspace(DEFAULT_WORKSPACE_ID).await.unwrap_err();
    assert_eq!((err.code, err.message.as_str()), (ErrorCode::BadRequest, "Home can't be removed"));

    // One that goes while the app has no connection.
    let store = home.join("store.json");
    wait_for("the session to have ended", || !std::fs::read_to_string(&store).unwrap().contains("removing")).await;
    unsafe { libc::kill(first.unwrap() as i32, libc::SIGKILL) };
    let mut saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    saved["workspaces"].as_array_mut().unwrap().retain(|w| w["id"] != away.as_str());
    std::fs::write(&store, saved.to_string()).unwrap();
    wait_for("the removal after the reconnect", || seen(Event::WorkspaceRemoved { id: away.clone() })).await;
    sub.abort();
}

#[tokio::test]
async fn subscription_replays_messages() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));
    let a = client.create_session("spike-a".into(), Agent::Shell, home.clone(), None, None, None, false, false, None).await.unwrap();
    let b = client.create_session("spike-b".into(), Agent::Shell, home.clone(), None, None, None, false, false, None).await.unwrap();

    let payload: serde_json::Value = serde_json::from_str(include_str!("../../../crates/rlyehd/tests/fixtures/hooks/PostToolUse-SendMessage.json")).unwrap();
    let answer = client.request(&Request::Hook { id: b.id.clone(), agent: Some(Agent::Claude), payload }).await.unwrap();
    assert_eq!(answer, Response::Ok);

    // A subscription made afterwards still gets the message.
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });
    wait_for("replayed message", || {
        events.lock().unwrap().iter().any(|e| {
            matches!(e, Event::Message { message } if message.from.as_deref() == Some(b.id.as_str())
                && message.to.as_deref() == Some(a.id.as_str()) && message.text == "ping from b")
        })
    })
    .await;
    sub.abort();
}

#[tokio::test]
async fn subscribe_replays_briefs() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));
    let a = client.create_session("spike-a".into(), Agent::Shell, home.clone(), None, None, None, false, false, None).await.unwrap();

    // A turn that ends gives the session a brief with its report.
    assert_eq!(client.request(&Request::AgentStarted { id: a.id.clone(), agent: Agent::Claude }).await.unwrap(), Response::Ok);
    for hook in [
        include_str!("../../../crates/rlyehd/tests/fixtures/hooks/UserPromptSubmit.json"),
        include_str!("../../../crates/rlyehd/tests/fixtures/hooks/Stop.json"),
    ] {
        let payload: serde_json::Value = serde_json::from_str(hook).unwrap();
        let answer = client.request(&Request::Hook { id: a.id.clone(), agent: Some(Agent::Claude), payload }).await.unwrap();
        assert_eq!(answer, Response::Ok);
    }

    // A subscription made afterwards still gets the brief and the settings,
    // and the sessions too.
    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });
    wait_for("replayed brief and settings", || {
        let seen = events.lock().unwrap();
        seen.iter().any(|e| matches!(e, Event::Brief { brief } if brief.session == a.id && brief.report.is_some()))
            && seen.iter().any(|e| matches!(e, Event::BriefSettingsChanged { .. }))
            && seen.iter().any(|e| matches!(e, Event::SessionAdded { session } if session.id == a.id))
    })
    .await;
    sub.abort();

    // A session that has no brief (any more) is announced as an empty one, so a
    // brief that went away while the app was away goes from the app too.
    let b = client.create_session("spike-b".into(), Agent::Shell, home.clone(), None, None, None, false, false, None).await.unwrap();
    let again: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = again.clone();
    let c = client.clone();
    let sub2 = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });
    wait_for("an empty brief for the session without one", || {
        again.lock().unwrap().iter().any(|e| matches!(e, Event::Brief { brief } if *brief == BriefInfo { session: b.id.clone(), ..Default::default() }))
    })
    .await;
    assert!(!again.lock().unwrap().iter().any(|e| matches!(e, Event::Brief { brief } if brief.session == a.id && brief == &BriefInfo { session: a.id.clone(), ..Default::default() })));
    sub2.abort();

    // create_for_issue passes on why there is no session.
    let err = client.create_for_issue("nope", "#858", None, None, false, vec![]).await.unwrap_err();
    assert_eq!(err.message, "no workspace \"nope\"");
    let err = client.list_sub_issues("nope", "#858").await.unwrap_err();
    assert_eq!(err.message, "no workspace \"nope\"");
    client.drop_sub_briefs("nope").await.unwrap();
    client.set_unsent(&b.id, true).await.unwrap();
    // start_issue's answers: blocked is `Some`, and a shell can't take an issue.
    assert_eq!(client.start_issue(&b.id, "#858", false, None).await.unwrap(), Some(cthux_proto::Blocked::NoAgent));

    // The settings and the issue requests answer through the client.
    assert!(client.brief_settings().await.is_ok());
    let list = client.list_issues("no-such-workspace", false).await.unwrap();
    assert_eq!(list.problem, Some(cthux_proto::IssueProblem::NoProject));
    assert!(client.unlink_issue("nope").await.is_err());
}

#[tokio::test]
async fn subscription_replays_warnings() {
    let home = temp_home();
    let _cleanup = Cleanup { home: home.clone(), rlyehds: vec![] };
    std::fs::write(home.join("store.json"), r#"{"version": 99, "sessions": [], "workspaces": []}"#).unwrap();
    let client = Arc::new(test_client(&home, bin_dir().join("rlyehd")));
    client.list().await.unwrap();

    let events: Arc<Mutex<Vec<Event>>> = Arc::default();
    let ev = events.clone();
    let c = client.clone();
    let sub = tokio::spawn(async move {
        c.subscribe(move |e| {
            ev.lock().unwrap().push(e);
            true
        })
        .await
    });
    wait_for("replayed warnings", || {
        events.lock().unwrap().iter().any(|e| {
            matches!(e, Event::Warnings { warnings } if warnings.iter().any(|w| w.contains("The saved canvas is from a newer cthux")))
        })
    })
    .await;
    sub.abort();
}
