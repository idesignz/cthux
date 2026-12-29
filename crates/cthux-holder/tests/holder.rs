//! Integration tests: spawn the built `cthux-holder` binary and talk to it
//! over its socket with the v1 frame protocol.

use cthux_proto::*;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_cthux-holder");
const ID: &str = "ab12cd34";
const T: Duration = Duration::from_secs(10);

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

/// Shell snippet that blocks until the test creates `$CTHUX_HOME/go`.
const GATE: &str = r#"while [ ! -e "$CTHUX_HOME/go" ]; do sleep 0.05; done"#;

fn holder_cmd(home: &Path, cmd: &[&str]) -> Command {
    holder_cmd_flags(home, &[], cmd)
}

fn holder_cmd_flags(home: &Path, flags: &[&str], cmd: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.args(flags)
        .args(["--id", ID, "--name", "test", "--agent", "shell", "--cwd"])
        .arg(home)
        .arg("--")
        .args(cmd)
        .env("CTHUX_HOME", home)
        .env_remove("ENV")
        .env_remove("BASH_ENV")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    c
}

struct Holder {
    home: PathBuf,
    proc_: Option<Child>,
}

impl Holder {
    fn spawn(cmd: &[&str]) -> Holder {
        Self::spawn_with(cmd, |_| {})
    }

    fn spawn_with(cmd: &[&str], tweak: impl FnOnce(&mut Command)) -> Holder {
        Self::spawn_flags(&[], cmd, tweak)
    }

    fn spawn_flags(flags: &[&str], cmd: &[&str], tweak: impl FnOnce(&mut Command)) -> Holder {
        let home = temp_home();
        let mut c = holder_cmd_flags(&home, flags, cmd);
        tweak(&mut c);
        let h = Holder { proc_: Some(c.spawn().unwrap()), home };
        wait_for("holder meta", T, || h.meta_path().exists());
        h
    }

    fn layout(&self) -> Layout {
        Layout { home: self.home.clone() }
    }
    fn sock(&self) -> PathBuf {
        self.layout().holder_socket(ID)
    }
    fn meta_path(&self) -> PathBuf {
        self.layout().holder_meta(ID)
    }
    fn exit_path(&self) -> PathBuf {
        self.layout().holder_exit(ID)
    }
    fn meta(&self) -> HolderMeta {
        serde_json::from_slice(&std::fs::read(self.meta_path()).unwrap()).unwrap()
    }
    fn connect(&self) -> Client {
        Client::connect(&self.sock())
    }
    fn go(&self) {
        std::fs::write(self.home.join("go"), b"").unwrap();
    }
    fn pid(&self) -> u32 {
        self.proc_.as_ref().unwrap().id()
    }

    /// Waits for the holder process to exit; `on_tick` runs while waiting.
    fn wait_exit(&mut self, timeout: Duration, mut on_tick: impl FnMut()) -> ExitStatus {
        let p = self.proc_.as_mut().unwrap();
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(st) = p.try_wait().unwrap() {
                return st;
            }
            assert!(Instant::now() < deadline, "holder did not exit within {timeout:?}");
            on_tick();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let running = match self.proc_.as_mut() {
            Some(p) => p.try_wait().ok().flatten().is_none(),
            None => true,
        };
        if running {
            if let Ok(m) = std::fs::read(self.meta_path()) {
                if let Ok(m) = serde_json::from_slice::<HolderMeta>(&m) {
                    // Never 0, 1 or a negative pid (a group, or every process).
                    for pid in [m.child_pid, m.holder_pid] {
                        if let Ok(pid @ 2..) = i32::try_from(pid) {
                            unsafe { libc::kill(pid, libc::SIGKILL) };
                        }
                    }
                }
            }
        }
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[derive(Debug)]
enum Recv {
    Frame(Frame),
    Eof,
    Timeout,
}

struct Client {
    s: UnixStream,
    dec: FrameDecoder,
}

impl Client {
    fn connect(path: &Path) -> Client {
        Client { s: UnixStream::connect(path).unwrap(), dec: FrameDecoder::new() }
    }

    fn send(&mut self, kind: FrameKind, payload: &[u8]) {
        let mut buf = vec![];
        encode(&Frame { kind, payload: payload.to_vec() }, &mut buf);
        self.s.write_all(&buf).unwrap();
    }

    fn recv(&mut self, timeout: Duration) -> Recv {
        let deadline = Instant::now() + timeout;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if let Some(f) = self.dec.next_frame().unwrap() {
                return Recv::Frame(f);
            }
            let now = Instant::now();
            if now >= deadline {
                return Recv::Timeout;
            }
            // macOS: EINVAL once the peer has closed; the read then returns at once.
            let _ = self.s.set_read_timeout(Some(deadline - now));
            match self.s.read(&mut buf) {
                Ok(0) => return Recv::Eof,
                Ok(n) => self.dec.push(&buf[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    return Recv::Timeout
                }
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => return Recv::Eof,
                Err(e) => panic!("read: {e}"),
            }
        }
    }

    fn frame(&mut self) -> Frame {
        match self.recv(T) {
            Recv::Frame(f) => f,
            other => panic!("expected a frame, got {other:?}"),
        }
    }

    fn hello(&mut self) -> u16 {
        self.send(FrameKind::Hello, &hello_payload());
        loop {
            let f = self.frame();
            if f.kind == FrameKind::Hello {
                return parse_hello(&f.payload).unwrap();
            }
        }
    }

    /// Hello + Attach; returns the Replay payload.
    fn attach(&mut self, cols: u16, rows: u16) -> Vec<u8> {
        assert_eq!(self.hello(), 2);
        self.send(FrameKind::Attach, &size_payload(Size { cols, rows }));
        loop {
            let f = self.frame();
            match f.kind {
                FrameKind::Replay => return f.payload,
                FrameKind::Hello => {}
                k => panic!("unexpected {k:?} before Replay"),
            }
        }
    }

    /// Collects Output payloads into `acc` until it contains `needle`.
    fn output_until(&mut self, acc: &mut Vec<u8>, needle: &[u8]) {
        let deadline = Instant::now() + T;
        // Only rescan the new tail, so large outputs stay linear.
        let mut from = 0;
        while !contains(&acc[from..], needle) {
            from = acc.len().saturating_sub(needle.len().saturating_sub(1));
            let left = deadline.saturating_duration_since(Instant::now());
            match self.recv(left) {
                Recv::Frame(f) if f.kind == FrameKind::Output => acc.extend_from_slice(&f.payload),
                Recv::Frame(f) => panic!("unexpected {:?} while waiting for output", f.kind),
                other => panic!(
                    "{other:?} waiting for {:?}; got {:?}",
                    String::from_utf8_lossy(needle),
                    String::from_utf8_lossy(acc)
                ),
            }
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

/// Re-attaches until the Replay contains `needle` (the child may not have
/// written it yet when the holder comes up).
fn attach_until_replay_contains(h: &Holder, needle: &[u8]) -> (Client, Vec<u8>) {
    let deadline = Instant::now() + T;
    loop {
        let mut c = h.connect();
        let replay = c.attach(80, 24);
        if contains(&replay, needle) {
            return (c, replay);
        }
        assert!(Instant::now() < deadline, "replay never contained {:?}", String::from_utf8_lossy(needle));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn attach_replays_then_streams() {
    let h = Holder::spawn(&["/bin/sh", "-c", "echo first; cat"]);
    let m = h.meta();
    assert_eq!(m.id, ID);
    assert_eq!(m.name, "test");
    assert_eq!(m.agent, Agent::Shell);
    assert_eq!(m.proto, 2);
    assert_eq!(m.holder_pid, h.pid());
    assert!(m.child_pid > 0);
    assert!(m.created_at.ends_with('Z') && m.created_at.contains('T'), "{}", m.created_at);

    let (mut c, _) = attach_until_replay_contains(&h, b"first");
    c.send(FrameKind::Input, b"ping\n");
    let mut out = vec![];
    c.output_until(&mut out, b"ping");
}

#[test]
fn replay_after_the_ring_wraps_restores_terminal_modes() {
    // Claude turns bracketed paste on once, at startup; after enough
    // redraws the ring no longer holds that, but every attach must still
    // get it (or a multi-line paste would run line by line).
    let h = Holder::spawn_flags(
        &["--ring-bytes", "4096"],
        &["/bin/sh", "-c", "printf '\\033[?2004h'; seq 1 3000; echo flood-done; exec sleep 30"],
        |_| {},
    );
    let (_c, replay) = attach_until_replay_contains(&h, b"flood-done");
    assert!(
        replay.starts_with(b"\x1b[?2004h"),
        "replay starts with {:?}",
        String::from_utf8_lossy(&replay[..replay.len().min(40)])
    );
    // The startup bytes themselves are long gone from the ring.
    assert!(!contains(&replay, b"h1\r\n2\r\n"), "the ring never wrapped");
    assert_eq!(replay.windows(8).filter(|w| w == b"\x1b[?2004h").count(), 1);
}

#[test]
fn resize_reaches_child() {
    // Waits (instead of a fixed sleep) until the size differs from 80x24.
    let h = Holder::spawn(&[
        "/bin/sh",
        "-c",
        r#"while [ "$(stty size)" = "24 80" ]; do sleep 0.05; done; stty size; sleep 5"#,
    ]);
    let mut c = h.connect();
    let mut out = c.attach(120, 40);
    c.output_until(&mut out, b"40 120");
}

#[test]
fn two_clients_both_receive_output() {
    let h = Holder::spawn(&["/bin/cat"]);
    let mut a = h.connect();
    let mut b = h.connect();
    let mut out_a = a.attach(80, 24);
    let mut out_b = b.attach(80, 24);
    a.send(FrameKind::Input, b"hello-both\n");
    a.output_until(&mut out_a, b"hello-both");
    b.output_until(&mut out_b, b"hello-both");
}

#[test]
fn reattach_gets_replay() {
    let h = Holder::spawn(&["/bin/sh"]);
    let mut c = h.connect();
    let mut out = c.attach(80, 24);
    // The tty echoes the typed line; only the shell's output says marker-1.
    c.send(FrameKind::Input, b"echo marker-$((0+1))\n");
    c.output_until(&mut out, b"marker-1");
    drop(c);
    let mut c = h.connect();
    let replay = c.attach(80, 24);
    assert!(contains(&replay, b"marker-1"), "{:?}", String::from_utf8_lossy(&replay));
}

#[test]
fn bytes_pass_through_unmodified() {
    // `stty -onlcr` so the tty itself does not turn \n into \r\n.
    let h = Holder::spawn(&[
        "/bin/sh",
        "-c",
        r"stty -onlcr; printf '\303'; sleep 0.2; printf '\274\n'; sleep 5",
    ]);
    let mut c = h.connect();
    let mut out = c.attach(80, 24);
    c.output_until(&mut out, &[0xc3, 0xbc, 0x0a]);
}

#[test]
fn slow_client_is_dropped_child_never_blocks() {
    let script = format!("{GATE}; head -c 52428800 /dev/zero | base64");
    let mut h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut slow = h.connect();
    // Attach, then never read.
    slow.send(FrameKind::Hello, &hello_payload());
    slow.send(FrameKind::Attach, &size_payload(Size { cols: 80, rows: 24 }));
    // A second client's Hello reply proves the slow client's frames were handled.
    let mut probe = h.connect();
    assert_eq!(probe.hello(), 2);
    drop(probe);
    h.go();

    let pid = h.pid();
    let mut max_rss_kb = 0u64;
    let st = h.wait_exit(Duration::from_secs(20), || {
        let out = Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().unwrap();
        if let Ok(kb) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
            max_rss_kb = max_rss_kb.max(kb);
        }
    });
    assert!(st.success(), "{st:?}");
    assert!(max_rss_kb > 0, "never sampled RSS");
    assert!(max_rss_kb < 100 * 1024, "holder RSS reached {max_rss_kb} KiB");
    let exit: serde_json::Value = serde_json::from_slice(&std::fs::read(h.exit_path()).unwrap()).unwrap();
    assert_eq!(exit, serde_json::json!({"code": 0}));
    drop(slow);
}

#[test]
fn slow_client_is_disconnected_holder_keeps_serving() {
    // 20 MiB of zeros is ~27 MiB of base64, well over the 8 MiB queue cap.
    let script = format!("{GATE}; head -c 20971520 /dev/zero | base64; echo flood-done; sleep 30");
    let h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut slow = h.connect();
    slow.send(FrameKind::Hello, &hello_payload());
    slow.send(FrameKind::Attach, &size_payload(Size { cols: 80, rows: 24 }));
    let mut probe = h.connect();
    assert_eq!(probe.hello(), 2);
    drop(probe);
    h.go();
    // The child is never blocked: its output completes.
    attach_until_replay_contains(&h, b"flood-done");
    // The slow client was cut off: draining it now ends in EOF, long before
    // it could have received everything.
    let mut got = 0usize;
    let mut buf = vec![0u8; 64 * 1024];
    let deadline = Instant::now() + T;
    loop {
        assert!(Instant::now() < deadline, "slow client still connected after {got} bytes");
        let _ = slow.s.set_read_timeout(Some(Duration::from_secs(1)));
        match slow.s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => panic!("read: {e}"),
        }
    }
    assert!(got < 8 * 1024 * 1024, "slow client received {got} bytes");
}

fn rss_kb(pid: u32) -> u64 {
    let out = Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
}

#[test]
fn repeated_attach_from_non_reading_client_stays_bounded() {
    // Fill (and wrap) the default 4 MiB ring, then go idle, reporting each
    // size change so the test can tell when the holder has handled a Resize.
    // macOS base64 does not wrap; fold gives the ring lines to cut at.
    let script = r#"head -c 4000000 /dev/zero | base64 | fold -w 76; echo filled
        last=; while :; do s=$(stty size); [ "$s" != "$last" ] && echo "size:$s"; last=$s; sleep 0.05; done"#;
    let h = Holder::spawn(&["/bin/sh", "-c", script]);
    let mut probe = h.connect();
    let mut seen = probe.attach(80, 24);
    probe.output_until(&mut seen, b"filled");
    // One legitimate Attach with a full ring still gets the whole replay.
    let (_full, replay) = attach_until_replay_contains(&h, b"filled");
    assert!(replay.len() > 3 * 1024 * 1024, "replay only {} bytes", replay.len());

    let base_kb = rss_kb(h.pid());
    let mut slow = h.connect();
    slow.send(FrameKind::Hello, &hello_payload());
    for _ in 0..40 {
        slow.send(FrameKind::Attach, &size_payload(Size { cols: 80, rows: 24 }));
    }
    // Frames on one connection are handled in order: once this resize shows
    // up, all 40 Attaches have been processed.
    slow.send(FrameKind::Resize, &size_payload(Size { cols: 133, rows: 37 }));
    probe.output_until(&mut seen, b"size:37 133");
    let kb = rss_kb(h.pid());
    assert!(kb > 0, "no RSS sample");
    assert!(kb < 50 * 1024, "holder RSS {kb} KiB (was {base_kb} KiB before the attaches)");
    drop(slow);
}

#[test]
fn second_attach_only_resizes() {
    let script = r#"echo hi; last=; while :; do s=$(stty size); [ "$s" != "$last" ] && echo "size:$s"; last=$s; sleep 0.05; done"#;
    let h = Holder::spawn(&["/bin/sh", "-c", script]);
    let (mut c, _) = attach_until_replay_contains(&h, b"size:24 80");
    c.send(FrameKind::Attach, &size_payload(Size { cols: 100, rows: 30 }));
    // output_until panics on any non-Output frame, i.e. a second Replay,
    // which would be queued before the child could report the new size.
    let mut out = vec![];
    c.output_until(&mut out, b"size:30 100");
}

#[test]
fn replay_counts_against_queue_cap() {
    // ~4.1 MB in the ring; then, once the slow client is attached, ~5.3 MB
    // more. Replay + output > 8 MiB > output alone, so the client is cut off
    // only if the Replay counts against its budget.
    let script = r#"head -c 3000000 /dev/zero | base64 | fold -w 76; echo filled
        last=; while [ ! -e "$CTHUX_HOME/go" ]; do s=$(stty size); [ "$s" != "$last" ] && echo "size:$s"; last=$s; sleep 0.05; done
        head -c 3900000 /dev/zero | base64 | fold -w 76; echo flood-done; sleep 30"#;
    let h = Holder::spawn(&["/bin/sh", "-c", script]);
    let mut probe = h.connect();
    let mut seen = probe.attach(80, 24);
    probe.output_until(&mut seen, b"filled");
    let mut slow = h.connect();
    slow.send(FrameKind::Hello, &hello_payload());
    slow.send(FrameKind::Attach, &size_payload(Size { cols: 133, rows: 37 }));
    // The child reporting the new size means the slow Attach (and its
    // Replay) has been handled.
    probe.output_until(&mut seen, b"size:37 133");
    h.go();
    probe.output_until(&mut seen, b"flood-done");
    let mut got = 0usize;
    let mut buf = vec![0u8; 64 * 1024];
    let deadline = Instant::now() + T;
    loop {
        assert!(Instant::now() < deadline, "slow client still connected after {got} bytes");
        let _ = slow.s.set_read_timeout(Some(Duration::from_secs(1)));
        match slow.s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => panic!("read: {e}"),
        }
    }
    assert!(got < 8 * 1024 * 1024, "slow client received {got} bytes");
}

#[test]
fn exit_writes_code_and_cleans_up() {
    let script = format!("{GATE}; exit 3");
    let mut h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut w = h.connect();
    assert_eq!(w.hello(), 2);
    h.go();
    // A watcher gets nothing but Exited.
    let f = w.frame();
    assert_eq!(f.kind, FrameKind::Exited, "watcher got {:?}", f.kind);
    assert_eq!(parse_exited(&f.payload).unwrap(), 3);
    let exit: serde_json::Value = serde_json::from_slice(&std::fs::read(h.exit_path()).unwrap()).unwrap();
    assert_eq!(exit, serde_json::json!({"code": 3}));
    let st = h.wait_exit(T, || {});
    assert!(st.success(), "{st:?}");
    assert!(!h.sock().exists(), "socket left behind");
    assert!(!h.meta_path().exists(), "meta left behind");
}

#[test]
fn signal_exit_code_is_negative() {
    let script = format!("{GATE}; kill -TERM $$");
    let mut h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut w = h.connect();
    assert_eq!(w.hello(), 2);
    h.go();
    let f = w.frame();
    assert_eq!(f.kind, FrameKind::Exited);
    assert_eq!(parse_exited(&f.payload).unwrap(), -libc::SIGTERM);
    assert!(h.wait_exit(T, || {}).success());
    let exit: serde_json::Value = serde_json::from_slice(&std::fs::read(h.exit_path()).unwrap()).unwrap();
    assert_eq!(exit, serde_json::json!({"code": -libc::SIGTERM}));
}

#[test]
fn child_does_not_inherit_ignored_signals() {
    // The holder ignores SIGHUP and SIGPIPE; the child must get defaults,
    // or `kill -PIPE` is a no-op (exit 9) and `kill -HUP` too (exit 7).
    let script = format!(r#"{GATE}; /bin/sh -c 'kill -PIPE $$'; [ $? = 141 ] || exit 9; kill -HUP $$; exit 7"#);
    let mut h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut w = h.connect();
    assert_eq!(w.hello(), 2);
    h.go();
    let f = w.frame();
    assert_eq!(f.kind, FrameKind::Exited);
    assert_eq!(parse_exited(&f.payload).unwrap(), -libc::SIGHUP);
    assert!(h.wait_exit(T, || {}).success());
}

#[test]
fn survives_parent_exit() {
    let home = temp_home();
    let guard = Holder { home: home.clone(), proc_: None };
    let script = format!(
        "'{BIN}' --id {ID} --name test --agent shell --cwd /tmp -- /bin/sleep 30 \
         </dev/null >/dev/null 2>&1 & exit"
    );
    let mut sh = Command::new("/bin/sh");
    sh.arg("-c").arg(script).env("CTHUX_HOME", &home).stdin(Stdio::null()).stdout(Stdio::null());
    unsafe {
        sh.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let st = sh.spawn().unwrap().wait().unwrap();
    assert!(st.success());
    wait_for("holder meta", T, || guard.meta_path().exists());
    std::thread::sleep(Duration::from_secs(1));
    let mut c = guard.connect();
    assert_eq!(c.hello(), 2);
}

#[test]
fn hello_is_always_current_version_and_unknown_kinds_are_ignored() {
    let h = Holder::spawn(&["/bin/sleep", "30"]);
    let mut c = h.connect();
    // An unknown frame kind first: must be skipped, not fatal.
    c.s.write_all(&[200, 0, 0, 0, 2, 9, 9]).unwrap();
    c.send(FrameKind::Hello, &7u16.to_be_bytes());
    let f = c.frame();
    assert_eq!(f.kind, FrameKind::Hello);
    assert_eq!(parse_hello(&f.payload).unwrap(), 2);
}

#[test]
fn malformed_frame_gets_error_and_disconnect() {
    let h = Holder::spawn(&["/bin/sleep", "30"]);
    let mut c = h.connect();
    assert_eq!(c.hello(), 2);
    c.send(FrameKind::Resize, &[0, 80, 0]);
    let f = c.frame();
    assert_eq!(f.kind, FrameKind::Error);
    assert!(!String::from_utf8(f.payload).unwrap().is_empty());
    assert!(matches!(c.recv(T), Recv::Eof));
    // The holder keeps serving others.
    let mut d = h.connect();
    assert_eq!(d.hello(), 2);
}

#[test]
fn attach_sends_sigwinch_to_foreground_group() {
    // The trap runs in a grandchild (same process group, not the child pid),
    // and the size never changes, so only the holder's explicit SIGWINCH
    // can trigger it.
    let h = Holder::spawn(&[
        "/bin/sh",
        "-c",
        r#"/bin/sh -c 'trap "echo got-winch" WINCH; echo ready; while :; do sleep 0.05; done'; true"#,
    ]);
    let (_a, _) = attach_until_replay_contains(&h, b"ready");
    let mut b = h.connect();
    let mut out = b.attach(80, 24);
    b.output_until(&mut out, b"got-winch");
}

#[test]
fn child_env_and_cwd() {
    let h = Holder::spawn_with(
        &[
            "/bin/sh",
            "-c",
            r#"echo "env:$CTHUX_SESSION_ID:$CTHUX_NAME:$TERM:$COLORTERM:$TERM_PROGRAM:${CLAUDECODE-unset}:${CLAUDE_CODE_X-unset}:${CMUX_X-unset}:$(pwd -P):end"; sleep 5"#,
        ],
        |c| {
            c.env("CLAUDECODE", "1").env("CLAUDE_CODE_X", "1").env("CMUX_X", "1");
        },
    );
    let cwd = std::fs::canonicalize(&h.home).unwrap();
    let want = format!("env:{ID}:test:xterm-256color:truecolor:cthux:unset:unset:unset:{}:end", cwd.display());
    attach_until_replay_contains(&h, want.as_bytes());
}

#[test]
fn rejects_too_long_socket_path() {
    let home = PathBuf::from(format!("/tmp/cxt-{}", "x".repeat(100)));
    let st = holder_cmd(&home, &["/bin/sleep", "30"]).stderr(Stdio::null()).status().unwrap();
    assert!(!st.success());
    assert!(!home.exists());
}

#[test]
fn missing_cwd_fails_without_leftovers() {
    let home = temp_home();
    let guard = Holder { home: home.clone(), proc_: None };
    let st = Command::new(BIN)
        .args(["--id", ID, "--name", "test", "--agent", "shell", "--cwd", "/nonexistent-cthux-dir", "--", "/bin/sleep", "30"])
        .env("CTHUX_HOME", &home)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!st.success());
    assert!(!guard.sock().exists());
    assert!(!guard.meta_path().exists());
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// Reads Output for `dur`, returns it; panics on any other frame.
fn output_for(c: &mut Client, dur: Duration) -> Vec<u8> {
    let deadline = Instant::now() + dur;
    let mut acc = vec![];
    loop {
        match c.recv(deadline.saturating_duration_since(Instant::now())) {
            Recv::Frame(f) if f.kind == FrameKind::Output => acc.extend_from_slice(&f.payload),
            Recv::Frame(f) => panic!("unexpected {:?}", f.kind),
            Recv::Timeout => return acc,
            Recv::Eof => panic!("eof"),
        }
    }
}

#[test]
fn watch_streams_without_resize_or_signal() {
    let h = Holder::spawn(&[
        "/bin/sh",
        "-c",
        r#"trap "echo WINCH" WINCH; echo ready; while read l; do echo "got $l"; stty size; done"#,
    ]);
    // The trap is installed before "ready" is printed. Wait for it before any
    // resize, or the WINCH signals are lost. A separate Watch client does this
    // and is dropped again.
    {
        let mut w = h.connect();
        assert_eq!(w.hello(), 2);
        w.send(FrameKind::Watch, &[]);
        let mut w_out = w.frame().payload;
        if !contains(&w_out, b"ready") {
            w.output_until(&mut w_out, b"ready");
        }
    }
    let mut a = h.connect();
    let mut a_out = vec![];
    let replay = a.attach(100, 30);
    a_out.extend_from_slice(&replay);
    if !contains(&a_out, b"WINCH") {
        a.output_until(&mut a_out, b"WINCH");
    }
    // Attach signals twice (the kernel on the size change, then the holder);
    // let both land before counting. Two pending signals can merge into one,
    // so after `T` the count is taken as it is.
    let deadline = Instant::now() + T;
    while count(&a_out, b"WINCH") < 2 && Instant::now() < deadline {
        a_out.extend(output_for(&mut a, Duration::from_millis(50)));
    }
    let winches = count(&a_out, b"WINCH");

    let mut b = h.connect();
    assert_eq!(b.hello(), 2);
    b.send(FrameKind::Watch, &[]);
    let f = b.frame();
    assert_eq!(f.kind, FrameKind::Replay);
    assert!(contains(&f.payload, b"ready"), "{:?}", String::from_utf8_lossy(&f.payload));

    // The watch caused no further resize or signal (the size is still 100x30
    // below).
    a_out.extend(output_for(&mut a, Duration::from_millis(300)));
    assert_eq!(count(&a_out, b"WINCH"), winches, "{:?}", String::from_utf8_lossy(&a_out));

    a.send(FrameKind::Input, b"x\n");
    let mut b_out = vec![];
    a.output_until(&mut a_out, b"30 100");
    b.output_until(&mut b_out, b"got x");
    b.output_until(&mut b_out, b"30 100");

    // A second Watch does nothing.
    b.send(FrameKind::Watch, &[]);
    assert!(matches!(b.recv(Duration::from_millis(200)), Recv::Timeout));
}

#[test]
fn attach_after_watch_resizes_without_second_replay() {
    let h = Holder::spawn(&["/bin/sh", "-c", r#"trap "echo WINCH" WINCH; echo ready; while :; do sleep 0.05; done"#]);
    let mut b = h.connect();
    assert_eq!(b.hello(), 2);
    b.send(FrameKind::Watch, &[]);
    let mut out = b.frame().payload;
    // The trap is installed before "ready" is printed.
    if !contains(&out, b"ready") {
        b.output_until(&mut out, b"ready");
    }
    b.send(FrameKind::Attach, &size_payload(Size { cols: 90, rows: 20 }));
    b.output_until(&mut out, b"WINCH");
}

#[test]
fn watch_then_exit() {
    let script = format!("{GATE}; echo bye; exit 4");
    let mut h = Holder::spawn(&["/bin/sh", "-c", &script]);
    let mut b = h.connect();
    assert_eq!(b.hello(), 2);
    b.send(FrameKind::Watch, &[]);
    assert_eq!(b.frame().kind, FrameKind::Replay);
    h.go();
    let code = loop {
        let f = b.frame();
        match f.kind {
            FrameKind::Output => {}
            FrameKind::Exited => break parse_exited(&f.payload).unwrap(),
            k => panic!("unexpected {k:?}"),
        }
    };
    assert_eq!(code, 4);
    h.wait_exit(T, || {});
}
