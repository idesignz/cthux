//! The bridge against a real `rlyehd` and real shells, each test in its own
//! folder below `/tmp`.

use cthux_proto::{HolderMeta, Layout};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

const T: Duration = Duration::from_secs(10);
const TOKEN: &str = "0123456789abcdef";
const BRIDGE: &str = env!("CARGO_BIN_EXE_cthux-test-bridge");

/// Where cargo puts the service binaries, after building them.
fn bin_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let st = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "-p", "rlyehd", "-p", "cthux-holder", "-p", "cthux-hook"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo");
        assert!(st.success(), "cargo build: {st}");
        Path::new(BRIDGE).parent().unwrap().to_path_buf()
    })
    .clone()
}

/// A name below `/tmp` that nothing has yet, short enough for socket paths.
fn new_path() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos();
    PathBuf::from(format!("/tmp/cxb-{:x}-{}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), nanos))
}

fn bridge(home: Option<&Path>, user_home: &Path) -> Command {
    let mut cmd = Command::new(BRIDGE);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("HOME", user_home)
        .env("ZDOTDIR", user_home)
        .env("CTHUX_BRIDGE_TOKEN", TOKEN);
    if let Some(home) = home {
        cmd.env("CTHUX_HOME", home);
    }
    cmd
}

/// Its output, for one that has to refuse to start.
fn refused(cmd: &mut Command) -> Output {
    let out = cmd.stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    out
}

struct Running {
    child: Child,
    port: u64,
    home: PathBuf,
    user_home: PathBuf,
}

impl Running {
    fn start() -> Running {
        let bins = bin_dir();
        let home = new_path();
        let user_home = home.with_extension("h");
        std::fs::create_dir(&user_home).unwrap();
        let mut child = bridge(Some(&home), &user_home)
            .env("CTHUX_RLYEHD_BIN", bins.join("rlyehd"))
            .env("CTHUX_HOLDER_BIN", bins.join("cthux-holder"))
            .env("CTHUX_HOOK_BIN", bins.join("cthux-hook"))
            .env("CTHUX_SHELL", "/bin/zsh")
            .env("CTHUX_END_GRACE_MS", "0")
            // Never the user's Keychain.
            .env("CTHUX_LINEAR_KEY_FILE", user_home.join("linear-key"))
            .env("CTHUX_LINEAR_BIN", "/usr/bin/false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let ready: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
        Running { child, port: ready["port"].as_u64().unwrap(), home, user_home }
    }

    async fn page(&self) -> Page {
        let (ws, _) = connect_async(format!("ws://127.0.0.1:{}/?token={TOKEN}", self.port)).await.unwrap();
        Page { ws, next: 0, other: vec![] }
    }

    fn holder(&self, id: &str) -> HolderMeta {
        let file = Layout { home: self.home.clone() }.holder_meta(id);
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // It cleans up by itself when its stdin closes.
        drop(self.child.stdin.take());
        let deadline = Instant::now() + T;
        while self.child.try_wait().unwrap().is_none() {
            if Instant::now() > deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if std::thread::panicking() {
            eprintln!("{}", std::fs::read_to_string(self.home.join("rlyehd.log")).unwrap_or_default());
        }
        let _ = std::fs::remove_dir_all(&self.home);
        let _ = std::fs::remove_dir_all(&self.user_home);
    }
}

struct Page {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next: u64,
    /// What came while waiting for an answer.
    other: Vec<Message>,
}

impl Page {
    async fn send(&mut self, cmd: &str, args: Value) -> u64 {
        self.next += 1;
        self.ws.send(Message::text(json!({"id": self.next, "cmd": cmd, "args": args}).to_string())).await.unwrap();
        self.next
    }

    async fn message(&mut self) -> Message {
        tokio::time::timeout(T, self.ws.next()).await.expect("no message").expect("closed").unwrap()
    }

    async fn call(&mut self, cmd: &str, args: Value) -> Result<Value, Value> {
        let id = self.send(cmd, args).await;
        loop {
            let m = self.message().await;
            if let Message::Text(t) = &m {
                let mut v: Value = serde_json::from_str(t).unwrap();
                if v["id"] == id {
                    return if v.get("error").is_some() { Err(v["error"].take()) } else { Ok(v["ok"].take()) };
                }
            }
            self.other.push(m);
        }
    }

    /// The first state on channel 7 that `what` accepts; those before it are
    /// dropped.
    async fn state(&mut self, what: impl Fn(&Value) -> bool) {
        loop {
            let m = if self.other.is_empty() { self.message().await } else { self.other.remove(0) };
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            if v["channel"] == 7 && what(&v["message"]) {
                return;
            }
        }
    }

    async fn shell(&mut self, name: &str) -> String {
        let s = self.call("create_session", json!({"name": name, "agent": "shell", "cwd": "~"})).await.unwrap();
        s["id"].as_str().unwrap().to_string()
    }
}

fn alive(pid: u32) -> bool {
    assert!(pid > 1);
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[test]
fn refuses_a_home_that_is_not_new_below_tmp() {
    let user_home = new_path();
    let real = user_home.join(".local/state/cthux");
    std::fs::create_dir_all(&real).unwrap();
    let used = new_path();
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("store.json"), "{}").unwrap();
    let link = new_path();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let missing = user_home.join("missing");
    let deep = user_home.join("deep");
    std::fs::create_dir(&deep).unwrap();
    let up = PathBuf::from(format!("{}/../../etc", used.display()));
    let relative = PathBuf::from("tmp/x");
    let homes: [Option<&Path>; 10] = [
        None,
        Some(Path::new("")),
        Some(&real),
        Some(Path::new("/tmp")),
        Some(&used),
        Some(&link),
        Some(&up),
        Some(&relative),
        Some(&deep),
        Some(&missing),
    ];
    for home in homes {
        let out = refused(&mut bridge(home, &user_home));
        assert!(String::from_utf8_lossy(&out.stderr).contains("CTHUX_HOME"), "{home:?}: {out:?}");
    }
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&used).unwrap().count(), 1);
    assert!(!missing.exists());
    std::fs::remove_file(&link).unwrap();
    std::fs::remove_dir_all(&used).unwrap();
    std::fs::remove_dir_all(&user_home).unwrap();
}

#[test]
fn refuses_an_unknown_cthux_variable() {
    let home = new_path();
    let out = refused(bridge(Some(&home), Path::new("/var/empty")).env("CTHUX_SESSION_ID", "x"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("CTHUX_SESSION_ID"), "{out:?}");
    assert!(!home.exists());
}

#[test]
fn refuses_to_run_without_a_token() {
    let home = new_path();
    for token in [None, Some("")] {
        let mut cmd = bridge(Some(&home), Path::new("/var/empty"));
        match token {
            None => cmd.env_remove("CTHUX_BRIDGE_TOKEN"),
            Some(t) => cmd.env("CTHUX_BRIDGE_TOKEN", t),
        };
        assert!(String::from_utf8_lossy(&refused(&mut cmd).stderr).contains("CTHUX_BRIDGE_TOKEN"));
    }
    assert!(!home.exists());
}

#[tokio::test]
async fn refuses_a_wrong_token() {
    let b = Running::start();
    for query in ["", "?token=", "?token=wrong", "?token=0123456789abcdefg", "?x=0123456789abcdef"] {
        match connect_async(format!("ws://127.0.0.1:{}/{query}", b.port)).await {
            Err(Error::Http(r)) => assert_eq!(r.status(), 401, "{query}"),
            r => panic!("{query}: {r:?}"),
        }
    }
}

#[tokio::test]
async fn runs_the_apps_commands() {
    let b = Running::start();
    let mut p = b.page().await;
    let ws = p.call("list_workspaces", json!({})).await.unwrap();
    assert_eq!(ws.as_array().unwrap().len(), 1);
    assert_eq!(ws[0]["id"], "default");
    let bad = p.call("create_session", json!({"name": "bad/name!", "agent": "shell", "cwd": "~"})).await.unwrap_err();
    assert_eq!(bad["code"], "name_invalid");
    p.call("no_such_command", json!({})).await.unwrap_err();
}

#[tokio::test]
async fn runs_no_new_program_files() {
    use std::os::unix::fs::MetadataExt;
    let b = Running::start();
    b.page().await.shell("sh").await;
    let ino = |p: PathBuf| std::fs::metadata(p).unwrap().ino();
    let holder = std::fs::read_dir(b.home.join("bin")).unwrap().map(|e| e.unwrap().path());
    let holders: Vec<u64> = holder.filter(|p| p.to_string_lossy().contains("cthux-holder-")).map(ino).collect();
    assert_eq!(holders, [ino(bin_dir().join("cthux-holder"))]);
    assert_eq!(ino(b.home.join("bin/cthux-hook")), ino(bin_dir().join("cthux-hook")));
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rlyehd/assets");
    for (command, script) in [("claude", "claude-shim.zsh"), ("cthux", "cthux.zsh")] {
        assert_eq!(ino(b.home.join("bin/shim").join(command)), ino(assets.join(script)), "{command}");
    }
}

#[tokio::test]
async fn updates_from_the_stand_in() {
    let b = Running::start();
    let mut page = b.page().await;
    std::fs::write(b.home.join("update.json"), r#"{"version":"0.2.0","notes":"- new"}"#).unwrap();
    page.call("check_for_update", json!({})).await.unwrap();
    page.send("watch_update", json!({"onState": "__CHANNEL__:7"})).await;
    page.state(|s| s["current"] == "0.1.0" && s["available"]["version"] == "0.2.0").await;
    page.send("install_update", json!({})).await;
    page.state(|s| s["install"] == json!({"state": "loading", "percent": 40})).await;
    std::fs::write(b.home.join("update-go"), "").unwrap();
    page.state(|s| s["install"]["state"] == "installing").await;
    let end = Instant::now() + T;
    while !b.home.join("update-restarted").exists() {
        assert!(Instant::now() < end, "no restart");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn streams_a_terminal() {
    let b = Running::start();
    let mut p = b.page().await;
    let id = p.shell("sh").await;
    let handle = p.call("attach", json!({"id": id, "cols": 80, "rows": 24, "onBytes": "__CHANNEL__:7"})).await.unwrap();
    p.send("term_input", json!({"handle": handle, "data": "echo a$((1+1))b\r"})).await;
    let (mut out, mut next) = (vec![], 0);
    let mut early = std::mem::take(&mut p.other).into_iter();
    while !out.windows(3).any(|w| w == b"a2b") {
        let m = match early.next() {
            Some(m) => m,
            None => p.message().await,
        };
        let index = match &m {
            Message::Binary(b) => {
                assert_eq!(b[..4], 7u32.to_le_bytes());
                out.extend_from_slice(&b[8..]);
                u32::from_le_bytes(b[4..8].try_into().unwrap())
            }
            Message::Text(t) => {
                let v: Value = serde_json::from_str(t).unwrap();
                if v["channel"] != 7 {
                    continue;
                }
                v["index"].as_u64().unwrap() as u32
            }
            _ => continue,
        };
        assert_eq!(index, next);
        next += 1;
    }
}

#[tokio::test]
async fn a_new_page_takes_over() {
    let b = Running::start();
    let mut old = b.page().await;
    old.call("list_workspaces", json!({})).await.unwrap();
    let mut new = b.page().await;
    new.call("subscribe", json!({"onEvent": "__CHANNEL__:3"})).await.unwrap();
    new.shell("sh").await;
    while !new.other.iter().any(|m| m.to_text().is_ok_and(|t| t.contains("session_added"))) {
        let m = new.message().await;
        new.other.push(m);
    }
    // The old page is cut off, and got nothing of the new one's.
    while let Ok(Some(Ok(m))) = tokio::time::timeout(T, old.ws.next()).await {
        assert!(!m.is_text() && !m.is_binary(), "{m:?}");
    }
}

#[tokio::test]
async fn refuses_what_leaves_the_test() {
    let b = Running::start();
    let mut p = b.page().await;
    for (cmd, args) in [
        ("open_link", json!({"url": "https://example.com"})),
        ("clipboard_write", json!({"text": "x"})),
        ("plugin:notification|notify", json!({})),
        ("plugin:dialog|open", json!({})),
    ] {
        let e = p.call(cmd, args).await.unwrap_err();
        assert!(e.as_str().unwrap().contains("not in a test"), "{cmd}: {e}");
    }
}

#[tokio::test]
async fn ends_everything_when_stdin_closes() {
    ends_everything(|b| drop(b.child.stdin.take())).await;
}

/// Ctrl-C in a terminal, and closing it, reach the bridge directly.
#[tokio::test]
async fn ends_everything_on_a_signal() {
    for signal in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
        ends_everything(|b| assert_eq!(unsafe { libc::kill(b.child.id() as i32, signal) }, 0)).await;
    }
}

async fn ends_everything(end: impl Fn(&mut Running)) {
    let mut b = Running::start();
    let mut p = b.page().await;
    let id = p.shell("sh").await;
    let m = b.holder(&id);
    let service: u32 = {
        let out = Command::new("/bin/ps").args(["-o", "ppid=", "-p", &m.holder_pid.to_string()]).output().unwrap();
        assert!(out.status.success());
        // The holder is detached: the service is the bridge's only child.
        let out = Command::new("/usr/bin/pgrep").args(["-P", &b.child.id().to_string()]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().parse().unwrap()
    };
    let pids = [service, m.holder_pid, m.child_pid];
    assert!(pids.iter().all(|&p| alive(p)), "{pids:?}");
    end(&mut b);
    let deadline = Instant::now() + Duration::from_secs(5);
    while b.child.try_wait().unwrap().is_none() || pids.iter().any(|&p| alive(p)) {
        assert!(Instant::now() < deadline, "left: {:?}", pids.iter().filter(|&&p| alive(p)).collect::<Vec<_>>());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Whether something of the run in `home` is still there: its service answers,
/// or a program runs from its folder.
fn left(home: &Path) -> Option<String> {
    if std::os::unix::net::UnixStream::connect(home.join("rlyehd.sock")).is_ok() {
        return Some("the service".into());
    }
    let out = Command::new("/bin/ps").args(["-axww", "-o", "pid=,comm="]).output().unwrap();
    let home = home.to_string_lossy().into_owned();
    String::from_utf8_lossy(&out.stdout).lines().find(|l| l.contains(&home)).map(str::to_string)
}

#[tokio::test]
async fn ends_what_is_still_starting() {
    for ms in [0, 5, 10, 15, 20, 30, 40, 60] {
        let mut b = Running::start();
        let mut p = b.page().await;
        p.call("list_workspaces", json!({})).await.unwrap();
        for n in 0..6 {
            p.send("create_session", json!({"name": format!("s{n}"), "agent": "shell", "cwd": "~"})).await;
            p.send("list_workspaces", json!({})).await;
        }
        tokio::time::sleep(Duration::from_millis(ms)).await;
        drop(b.child.stdin.take());
        b.child.wait().unwrap();
        // Something that is only starting shows up a moment later.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(left(&b.home), None, "after {ms} ms");
    }
}
