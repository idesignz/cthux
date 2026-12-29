//! Removing a workspace, through a real `rlyehd` and real holders: its
//! sessions end for good, and nothing else does.

mod common;

use common::*;
use cthux_proto::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn alive(pid: u32) -> bool {
    let pid = i32::try_from(pid).ok().filter(|&p| p > 1).unwrap();
    unsafe { libc::kill(pid, 0) == 0 }
}

fn signal(pid: u32, signal: i32) {
    let pid = i32::try_from(pid).ok().filter(|&p| p > 1).unwrap();
    assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
}

fn dir(d: &Daemon, name: &str) -> PathBuf {
    let p = d.home.0.join(name);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn workspace(d: &Daemon, name: &str) -> String {
    match d.ctl().request(&Request::CreateWorkspace { name: name.into(), folder: dir(d, name) }) {
        Response::WorkspaceCreated { workspace } => workspace.id,
        r => panic!("create workspace {name}: {r:?}"),
    }
}

fn new_session(d: &Daemon, name: &str, agent: Agent, workspace: &str, parent: Option<&str>) -> Request {
    let (workspace, parent) = (Some(workspace.to_string()), parent.map(Into::into));
    Request::Create { name: name.into(), agent, cwd: d.home.0.join("h"), workspace, parent, position: None, orchestrator: false, answers: false, instructions: None }
}

fn create(d: &Daemon, name: &str, agent: Agent, workspace: &str, parent: Option<&str>) -> SessionInfo {
    match d.ctl().request(&new_session(d, name, agent, workspace, parent)) {
        Response::Created { session } => session,
        r => panic!("create {name}: {r:?}"),
    }
}

fn remove(d: &Daemon, id: &str) -> Response {
    d.ctl().request(&Request::RemoveWorkspace { id: id.into() })
}

fn sessions(d: &Daemon) -> Vec<String> {
    match d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions.into_iter().map(|s| s.id).collect(),
        r => panic!("list: {r:?}"),
    }
}

fn workspaces(d: &Daemon) -> Vec<String> {
    match d.ctl().request(&Request::ListWorkspaces) {
        Response::Workspaces { workspaces } => workspaces.into_iter().map(|w| w.id).collect(),
        r => panic!("list workspaces: {r:?}"),
    }
}

fn meta(d: &Daemon, id: &str) -> HolderMeta {
    serde_json::from_slice(&std::fs::read(d.layout().holder_meta(id)).unwrap()).unwrap()
}

fn store(d: &Daemon) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(d.layout().store_file()).unwrap()).unwrap()
}

/// Neither process nor file is left of the session, nor a note about it.
fn wait_until_gone(d: &Daemon, m: &HolderMeta) {
    wait_for(&format!("{} to be gone", m.name), || {
        !alive(m.holder_pid)
            && !alive(m.child_pid)
            && !d.layout().holder_meta(&m.id).exists()
            && !d.layout().holder_socket(&m.id).exists()
            && !d.layout().session_dir(&m.id).exists()
            && !store(d).to_string().contains(&m.id)
    });
}

/// Runs `script` in the session's shell; it writes its pid, which is returned.
fn run(d: &Daemon, s: &SessionInfo, script: &str, after: &str) -> u32 {
    let (path, pid) = (d.home.0.join(format!("{}.sh", s.name)), d.home.0.join(format!("{}.pid", s.name)));
    write_exec(&path, &format!("#!/bin/sh\n{script}\necho $$ > '{0}.tmp'; mv '{0}.tmp' '{0}'\nwhile :; do sleep 1; done\n", pid.display()));
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(format!("{}{after}\r", path.display()).as_bytes());
    wait_for("the script to run", || pid.exists());
    std::fs::read_to_string(&pid).unwrap().trim().parse().unwrap()
}

/// Kills the process at the end of a test, also a failed one.
struct Kill(u32);
impl Drop for Kill {
    fn drop(&mut self) {
        if let Ok(pid @ 2..) = i32::try_from(self.0) {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

/// claim: remove.ends, remove.keeps
#[test]
fn removes_the_sessions_and_nothing_else() {
    let d = Daemon::start();
    write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}exec /bin/sleep 60\n"));
    let ws = workspace(&d, "shop");
    std::fs::write(d.home.0.join("shop/file"), "x").unwrap();
    let other = workspace(&d, "other");
    let home = d.create("home", Agent::Shell, &d.home.0);
    let elsewhere = create(&d, "elsewhere", Agent::Shell, &other, None);
    let root = create(&d, "root", Agent::Shell, &ws, None);
    let child = create(&d, "child", Agent::Shell, &ws, Some(&root.id));
    let claude = create(&d, "claude", Agent::Claude, &ws, None);
    let metas = [&root, &child, &claude].map(|s| meta(&d, &s.id));
    let mut sub = d.ctl();
    sub.subscribe();

    assert_eq!(remove(&d, &ws), Response::Ok);
    assert_eq!(sessions(&d), [home.id.as_str(), elsewhere.id.as_str()], "at once");
    assert_eq!(workspaces(&d), [DEFAULT_WORKSPACE_ID, other.as_str()]);
    let (mut removed, deadline) = (vec![], Instant::now() + T);
    loop {
        match sub.event_by(deadline).expect("workspace_removed") {
            Event::SessionRemoved { id } => removed.push(id),
            Event::WorkspaceRemoved { id } => {
                assert_eq!(id, ws);
                break;
            }
            Event::SessionUpdated { session } => assert!([&home.id, &elsewhere.id].contains(&&session.id), "{session:?}"),
            _ => {}
        }
    }
    assert_eq!(removed, [root.id.clone(), child.id.clone(), claude.id.clone()]);
    for m in &metas {
        wait_until_gone(&d, m);
    }
    assert_eq!(std::fs::read_to_string(d.home.0.join("shop/file")).unwrap(), "x");
    for s in [&home, &elsewhere] {
        assert!(alive(meta(&d, &s.id).child_pid), "{} goes on", s.name);
    }
    assert_eq!(store(&d).get("removing"), None);
    // Its names are free again, and nothing can be made there.
    assert!(matches!(d.ctl().request(&new_session(&d, "root", Agent::Shell, &ws, None)), Response::Error { code: ErrorCode::BadRequest, .. }));
    create(&d, "root", Agent::Shell, &other, None);
}

#[test]
fn what_ignores_the_hangup_is_forced() {
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "stubborn", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    let script = run(&d, &s, "trap '' HUP TERM INT", "");
    let _kill = Kill(script);
    let began = Instant::now();
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_for("the script to end", || !alive(script));
    assert!(began.elapsed() >= Duration::from_secs(2), "it had time to end by itself");
    wait_until_gone(&d, &m);
}

#[test]
fn what_starts_after_the_hangup_is_forced_too() {
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "loop", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    // Each run is a foreground group of its own; the second one stays.
    let (script, pids) = (d.home.0.join("step.sh"), d.home.0.join("pids"));
    write_exec(&script, &format!("#!/bin/sh\necho $$ >> '{0}'\n[ $(wc -l < '{0}') -gt 1 ] && exec sleep 60\nexec sleep 2\n", pids.display()));
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(format!("trap '' HUP; while :; do {}; done\r", script.display()).as_bytes());
    let started = || -> Vec<u32> {
        std::fs::read_to_string(&pids).unwrap_or_default().lines().map(|l| l.parse().unwrap()).collect()
    };
    wait_for("the first run", || started().len() == 1);
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_for("the second run", || started().len() == 2);
    let second = started()[1];
    let _kill = Kill(second);
    wait_until_gone(&d, &m);
    assert!(!alive(second));
}

#[test]
fn a_background_job_goes_on() {
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "jobs", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    let job = run(&d, &s, "trap '' HUP", " &");
    let _kill = Kill(job);
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_until_gone(&d, &m);
    // Past the moment in which a leftover is forced.
    std::thread::sleep(Duration::from_secs(4));
    assert!(alive(job));
}

#[test]
fn a_holder_that_does_not_answer_is_ended() {
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "stuck", Agent::Shell, &ws, None);
    let other = d.create("other", Agent::Shell, &d.home.0);
    let m = meta(&d, &s.id);
    signal(m.holder_pid, libc::SIGSTOP);
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_until_gone(&d, &m);
    assert!(alive(meta(&d, &other.id).holder_pid), "another session's holder");
}

/// rlyehd is killed during a removal: right after the answer, or once the
/// shell has gone at the hang-up and only the script is left of the session.
fn restarted_during_the_removal(hung_up: bool) {
    let mut d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "stubborn", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    let script = run(&d, &s, "trap '' HUP TERM INT", "");
    let _kill = Kill(script);
    assert_eq!(remove(&d, &ws), Response::Ok);
    if hung_up {
        wait_for("the shell to end", || !alive(m.child_pid));
    }
    d.kill_rlyehd();
    assert!(alive(script), "rlyehd was gone before it could force it");
    assert_eq!(store(&d)["removing"][0]["id"], s.id.as_str());
    if hung_up {
        wait_for("the holder to end by itself", || !alive(m.holder_pid));
    }
    d.spawn(&[]);
    assert!(sessions(&d).is_empty(), "not in Home either");
    assert_eq!(workspaces(&d), [DEFAULT_WORKSPACE_ID]);
    wait_for("the script to end", || !alive(script));
    wait_until_gone(&d, &m);
}

#[test]
fn a_restart_finishes_the_removal() {
    restarted_during_the_removal(false);
}

#[test]
fn a_restart_ends_what_only_the_note_tells_of() {
    restarted_during_the_removal(true);
}

#[test]
fn a_shell_that_takes_the_terminal_back_hides_nothing() {
    // On a hang-up, bash is in the foreground itself before it exits.
    let d = Daemon::start_with(&[("CTHUX_SHELL", "/bin/bash")]);
    let ws = workspace(&d, "shop");
    let s = create(&d, "bash", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(b"trap 'sleep 0.5' EXIT\r");
    let script = run(&d, &s, "trap '' HUP TERM INT", "");
    let _kill = Kill(script);
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_for("the script to end", || !alive(script));
    wait_until_gone(&d, &m);
}

#[test]
fn a_holder_whose_file_is_gone_is_ended() {
    // As after an update that brought another build of it.
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "old", Agent::Shell, &ws, None);
    let m = meta(&d, &s.id);
    let copies: Vec<PathBuf> = std::fs::read_dir(d.layout().bin_dir()).unwrap().map(|e| e.unwrap().path()).collect();
    let mut deleted = 0;
    for p in copies.iter().filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("cthux-holder")) {
        std::fs::remove_file(p).unwrap();
        deleted += 1;
    }
    assert_eq!(deleted, 1);
    assert_eq!(remove(&d, &ws), Response::Ok);
    wait_until_gone(&d, &m);
}

/// claim: remove.stays-gone
#[test]
fn a_mac_restart_brings_nothing_back() {
    // One that ended just before is still saved, for its grace.
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let ws = workspace(&d, "shop");
    let ended = create(&d, "ended", Agent::Shell, &ws, None);
    let running = create(&d, "running", Agent::Shell, &ws, None);
    let keep = d.create("keep", Agent::Shell, &d.home.0);
    let metas = [&ended, &running, &keep].map(|s| meta(&d, &s.id));
    let mut h = Holder::connect(&ended.socket);
    h.attach();
    h.input(b"exit\r");
    wait_for("the session to end", || !sessions(&d).contains(&ended.id));
    assert!(store(&d).to_string().contains(&ended.id));
    assert_eq!(remove(&d, &ws), Response::Ok);
    // Once they are ended, the store is saved again, still without them.
    for m in &metas[..2] {
        wait_until_gone(&d, m);
    }
    d.kill_rlyehd();
    for m in &metas {
        for pid in [m.child_pid, m.holder_pid].into_iter().filter(|&p| alive(p)) {
            signal(pid, libc::SIGKILL);
        }
    }
    wait_for("the killed processes to be gone", || metas.iter().all(|m| !alive(m.holder_pid) && !alive(m.child_pid)));
    let boot = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 2;
    d.spawn(&[("CTHUX_BOOT_TIME", &boot.to_string())]);
    assert_eq!(sessions(&d), [keep.id.as_str()]);
    for m in &metas[..2] {
        wait_until_gone(&d, m);
    }
}

/// A daemon whose holders take two seconds to start, and then run `then`,
/// and its workspace.
fn slow_daemon(then: &str) -> (Daemon, String) {
    let mut d = Daemon::start();
    let slow = d.home.0.join("slow-holder");
    write_exec(&slow, &format!("#!/bin/sh\n: > \"$CTHUX_HOME/begun\"\nsleep 2\n{then}\n"));
    d.kill_rlyehd();
    d.spawn(&[("CTHUX_HOLDER_BIN", slow.to_str().unwrap())]);
    let ws = workspace(&d, "shop");
    (d, ws)
}

fn real_holder() -> String {
    format!("exec '{}' \"$@\"", sibling("cthux-holder").display())
}

/// Until the slow holder's script runs, not only its process: macOS checks a
/// new script for some 100 ms before it runs, and kills it when its file is
/// deleted meanwhile. A restarted rlyehd deletes the copy of a holder that is
/// no longer the current one. (A program such as the real holder isn't killed.)
fn wait_until_begun(d: &Daemon) {
    wait_for("the holder to start", || d.home.0.join("begun").exists());
}

/// The processes with this daemon's home in their command line, without
/// rlyehd: its holders, also those that are still starting.
fn holders(d: &Daemon) -> usize {
    let out = std::process::Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
    let home = d.home.0.display().to_string();
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(&home) && l.contains("--id")).count()
}

fn nothing_is_left(d: &Daemon) -> bool {
    let left = |p: &Path| std::fs::read_dir(p).map_or(0, |rd| rd.count());
    left(&d.layout().run_dir()) == 0
        && left(d.layout().session_dir("x").parent().unwrap()) == 0
        && store(d).get("removing").is_none()
        && holders(d) == 0
}

#[test]
fn a_session_in_the_making_ends_too() {
    let (d, ws) = slow_daemon(&real_holder());
    let request = new_session(&d, "late", Agent::Shell, &ws, None);
    let mut ctl = d.ctl();
    let creating = std::thread::spawn(move || ctl.request(&request));
    wait_until_begun(&d);
    assert_eq!(remove(&d, &ws), Response::Ok);
    match creating.join().unwrap() {
        Response::Error { code: ErrorCode::BadRequest, message, .. } => assert_eq!(message, "The workspace was removed."),
        r => panic!("{r:?}"),
    }
    assert!(sessions(&d).is_empty());
    wait_for("nothing to be left of it", || nothing_is_left(&d));
}

/// rlyehd is killed while the holder is starting, and started again when that
/// is up, or before.
fn restarted_during_the_create(up_first: bool) {
    let (mut d, ws) = slow_daemon(&real_holder());
    let request = new_session(&d, "late", Agent::Shell, &ws, None);
    let mut ctl = d.ctl();
    let creating = std::thread::spawn(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ctl.request(&request))));
    wait_until_begun(&d);
    assert_eq!(remove(&d, &ws), Response::Ok);
    d.kill_rlyehd();
    let _ = creating.join();
    if up_first {
        let meta = |e: std::fs::DirEntry| e.path().extension().is_some_and(|x| x == "json");
        wait_for("the holder to be up", || std::fs::read_dir(d.layout().run_dir()).into_iter().flatten().flatten().any(meta));
    }
    d.spawn(&[]);
    assert!(sessions(&d).is_empty(), "not in Home either");
    wait_for("nothing to be left of it", || nothing_is_left(&d));
}

#[test]
fn a_session_in_the_making_ends_after_a_restart_too() {
    restarted_during_the_create(true);
}

#[test]
fn a_holder_that_comes_up_after_the_restart_is_ended_too() {
    restarted_during_the_create(false);
}

#[test]
fn a_failed_create_leaves_no_note() {
    let (d, ws) = slow_daemon("exit 1");
    let request = new_session(&d, "fails", Agent::Shell, &ws, None);
    let mut ctl = d.ctl();
    let creating = std::thread::spawn(move || ctl.request(&request));
    wait_until_begun(&d);
    assert_eq!(remove(&d, &ws), Response::Ok);
    assert!(matches!(creating.join().unwrap(), Response::Error { .. }));
    assert!(nothing_is_left(&d));
}

#[test]
fn home_and_unknown_ones_are_refused() {
    let d = Daemon::start();
    let s = d.create("home", Agent::Shell, &d.home.0);
    for (id, why) in [(DEFAULT_WORKSPACE_ID, "Home can't be removed"), ("nope", "no workspace \"nope\"")] {
        match remove(&d, id) {
            Response::Error { code: ErrorCode::BadRequest, message, .. } => assert_eq!(message, why),
            r => panic!("{id}: {r:?}"),
        }
    }
    assert_eq!(sessions(&d), [s.id.as_str()]);
    assert_eq!(workspaces(&d), [DEFAULT_WORKSPACE_ID]);
}

#[test]
fn nothing_ends_when_it_cannot_be_saved() {
    let d = Daemon::start();
    let ws = workspace(&d, "shop");
    let s = create(&d, "s", Agent::Shell, &ws, None);
    // In the way of the temp file it is written as.
    let mut tmp = d.layout().store_file().into_os_string();
    tmp.push(".tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(matches!(remove(&d, &ws), Response::Error { .. }));
    assert_eq!(sessions(&d), [s.id.as_str()]);
    assert_eq!(workspaces(&d), [DEFAULT_WORKSPACE_ID, ws.as_str()]);
    std::thread::sleep(Duration::from_millis(500));
    assert!(alive(meta(&d, &s.id).child_pid));
    std::fs::remove_dir(&tmp).unwrap();
    assert_eq!(remove(&d, &ws), Response::Ok);
}
