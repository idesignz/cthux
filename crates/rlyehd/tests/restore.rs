//! Restore after a Mac restart, through a real `rlyehd`: a simulated reboot
//! kills rlyehd and every holder of the test's home, then starts rlyehd in
//! a boot that began after all their files were written.

mod common;

use common::{contains, wait_for, write_exec, CLAUDE_HELP, Daemon, Holder, T};
use cthux_proto::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A Claude session id, as `SessionStart` reports it.
const CLAUDE_ID: &str = "0b1c2d3e-0000-4000-8000-000000000001";

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// The holder and child pids the metas in `run/` name; never 0, 1 or a
/// negative one (a group, or every process).
fn meta_pids(layout: &Layout) -> Vec<i32> {
    let metas = std::fs::read_dir(layout.run_dir()).into_iter().flatten().flatten().filter(|e| {
        let f = e.file_name().to_string_lossy().into_owned();
        f.ends_with(".json") && !f.ends_with(".exit.json")
    });
    metas
        .filter_map(|e| serde_json::from_slice::<HolderMeta>(&std::fs::read(e.path()).ok()?).ok())
        .flat_map(|m| [m.holder_pid, m.child_pid])
        .filter_map(|p| i32::try_from(p).ok().filter(|&p| p > 1))
        .collect()
}

/// SIGKILLs rlyehd, then every holder and holder child its `run/` metas
/// name, and waits until they are gone.
fn kill_all(d: &mut Daemon) {
    d.kill_rlyehd();
    let pids = meta_pids(&d.layout());
    for &pid in &pids {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    wait_for("the killed processes to be gone", || pids.iter().all(|&p| unsafe { libc::kill(p, 0) } != 0));
}

/// A Mac restart, for `d`'s home only: `kill_all`, then starts rlyehd in a
/// boot two seconds from now, with `env` on top. The boot time.
fn reboot(d: &mut Daemon, env: &[(&str, &str)]) -> u64 {
    kill_all(d);
    let boot = now_secs() + 2;
    let boot_var = boot.to_string();
    let mut all = vec![("CTHUX_BOOT_TIME", boot_var.as_str())];
    all.extend_from_slice(env);
    d.spawn(&all);
    boot
}

fn list(d: &Daemon) -> Vec<SessionInfo> {
    match d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions,
        r => panic!("list: {r:?}"),
    }
}

fn session(d: &Daemon, id: &str) -> SessionInfo {
    list(d).into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no session {id}"))
}

fn create_in(d: &Daemon, name: &str, agent: Agent, cwd: &Path, workspace: Option<&str>, parent: Option<&str>) -> SessionInfo {
    let req = Request::Create {
        name: name.into(),
        agent,
        cwd: cwd.into(),
        workspace: workspace.map(Into::into),
        parent: parent.map(Into::into),
        position: None,
        orchestrator: false,
        answers: false,
        instructions: None,
    };
    match d.ctl().request(&req) {
        Response::Created { session } => session,
        r => panic!("create {name}: {r:?}"),
    }
}

fn workspace(d: &Daemon, name: &str, folder: &Path) -> WorkspaceInfo {
    std::fs::create_dir_all(folder).unwrap();
    match d.ctl().request(&Request::CreateWorkspace { name: name.into(), folder: folder.into() }) {
        Response::WorkspaceCreated { workspace } => workspace,
        r => panic!("create workspace {name}: {r:?}"),
    }
}

fn dir(d: &Daemon, name: &str) -> PathBuf {
    let p = d.home.0.join(name);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Its first prompt has reported its folder.
fn wait_for_prompt(d: &Daemon, s: &SessionInfo) {
    wait_for("the first prompt", || session(d, &s.id).agent_cwd.is_some());
}

fn hook(d: &Daemon, id: &str, agent: Agent, payload: serde_json::Value) {
    assert_eq!(d.ctl().request(&Request::Hook { id: id.into(), payload, agent: Some(agent) }), Response::Ok);
}

/// Claude started in `cwd` and got a prompt: only then can it be resumed.
fn session_start(d: &Daemon, id: &str, cwd: &Path) {
    let payload = json!({"hook_event_name": "SessionStart", "session_id": CLAUDE_ID, "cwd": cwd, "source": "startup"});
    hook(d, id, Agent::Claude, payload);
    hook(d, id, Agent::Claude, json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"}));
}

/// Types `exit` into `s` and waits for its `session_removed`.
fn exit(d: &Daemon, s: &SessionInfo) {
    let mut sub = d.ctl();
    sub.subscribe();
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(b"exit\r");
    let deadline = Instant::now() + T;
    loop {
        match sub.event_by(deadline) {
            Some(Event::SessionRemoved { id }) if id == s.id => return,
            Some(_) => {}
            None => panic!("{} was not removed within {T:?}", s.name),
        }
    }
}

/// A `claude` on PATH that logs `<args> | <its folder>` to `log`; then it
/// waits, or with `exit_on_resume` ends at once when it resumes.
fn claude_stub(d: &Daemon, log: &Path, exit_on_resume: bool) {
    let resumed = if exit_on_resume { "case \"$*\" in *--resume*) exit 0 ;; esac\n" } else { "" };
    let body = format!("{CLAUDE_HELP}echo \"$* | $(pwd -P)\" >> '{}'\n{resumed}exec /bin/sleep 30\n", log.display());
    write_exec(&d.stubs().join("claude"), &body);
}

fn logged(log: &Path, line: &str) -> bool {
    std::fs::read_to_string(log).is_ok_and(|l| l.lines().any(|l| l == line))
}

fn settings(d: &Daemon) -> PathBuf {
    d.layout().bin_dir().join("claude-settings.json")
}

/// Attaches to `s` and reads until its restored output shows `needle`.
fn restored_output(s: &SessionInfo, needle: &[u8]) -> (Holder, Vec<u8>) {
    let mut h = Holder::connect(&s.socket);
    let mut out = h.attach();
    h.output_until(&mut out, needle);
    (h, out)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// claim: restart.canvas, restart.folder, restart.output
#[test]
fn reboot_restores_the_canvas() {
    let mut d = Daemon::start();
    let w = workspace(&d, "W", &d.home.0.join("w"));
    let req = Request::Create {
        name: "p".into(),
        agent: Agent::Shell,
        cwd: w.folder.clone(),
        workspace: Some(w.id.clone()),
        parent: None,
        position: Some(Pos { x: 40, y: 60 }),
        orchestrator: false,
        answers: false,
        instructions: None,
    };
    let Response::Created { session: p } = d.ctl().request(&req) else { panic!("create p") };
    let mut h = Holder::connect(&p.socket);
    let mut out = h.attach();
    h.input(b"cd /tmp\r");
    wait_for("p in /tmp", || session(&d, &p.id).agent_cwd.as_deref() == Some(Path::new("/tmp")));
    // Quoted: only the output, not the typed line, holds the marker.
    h.input(b"echo before-''reboot\r");
    h.output_until(&mut out, b"before-reboot");
    drop(h);
    let c = create_in(&d, "c", Agent::Shell, Path::new("/tmp"), None, Some(&p.id));
    assert_eq!(d.ctl().request(&Request::SetDone { id: c.id.clone(), done: true }), Response::Ok);
    assert_eq!(d.ctl().request(&Request::SetTitle { id: c.id.clone(), title: Some("My words".into()) }), Response::Ok);
    let saved = d.layout().scrollback_file(&p.id);
    wait_for("p's output to be saved", || std::fs::read(&saved).is_ok_and(|b| contains(&b, b"before-reboot")));

    let canvas = |l: Vec<SessionInfo>| {
        l.into_iter().map(|s| (s.id, s.name, s.workspace, s.parent, s.position, s.done, s.title)).collect::<Vec<_>>()
    };
    let before = canvas(list(&d));
    assert_eq!(before.len(), 2);
    reboot(&mut d, &[]);
    assert_eq!(canvas(list(&d)), before);
    let meta: HolderMeta = serde_json::from_slice(&std::fs::read(d.layout().holder_meta(&p.id)).unwrap()).unwrap();
    assert_eq!(meta.cwd, Path::new("/tmp"));

    let (mut h, out) = restored_output(&session(&d, &p.id), b"restored after a restart");
    assert!(contains(&out, b"before-reboot"), "{}", text(&out));
    h.input(b"echo af''ter-reboot\r");
    h.output_until(&mut vec![], b"after-reboot");
}

/// claim: restart.commands
#[test]
fn reboot_starts_no_command_again() {
    let mut d = Daemon::start();
    let s = create_in(&d, "s", Agent::Shell, Path::new("/tmp"), None, None);
    wait_for_prompt(&d, &s);
    let (script, log) = (d.home.0.join("job.sh"), d.home.0.join("job.log"));
    write_exec(&script, &format!("#!/bin/sh\necho started >> '{}'\nexec /bin/sleep 30\n", log.display()));
    let started = || std::fs::read_to_string(&log).unwrap_or_default();
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(format!("{}\r", script.display()).as_bytes());
    wait_for("the command to run", || started() == "started\n");
    drop(h);

    reboot(&mut d, &[]);
    // The shell takes the next command, so nothing runs in it.
    let (mut h, _) = restored_output(&session(&d, &s.id), b"restored after a restart");
    h.input(b"echo fr''ee\r");
    h.output_until(&mut vec![], b"free");
    assert_eq!(started(), "started\n");
}

/// claim: restart.claude
#[test]
fn reboot_resumes_a_claude_node() {
    let mut d = Daemon::start();
    let log = d.home.0.join("claude.log");
    claude_stub(&d, &log, false);
    let proj = dir(&d, "proj");
    let cl = create_in(&d, "cl", Agent::Claude, Path::new("/tmp"), None, None);
    let first = format!("--name cl --settings {} --system-prompt-snapshot off | /private/tmp", settings(&d).display());
    wait_for("claude to start", || logged(&log, &first));
    session_start(&d, &cl.id, &proj);

    reboot(&mut d, &[]);
    let proj = std::fs::canonicalize(&proj).unwrap();
    let resumed = format!("--name cl --settings {} --system-prompt-snapshot off --resume {CLAUDE_ID} | {}", settings(&d).display(), proj.display());
    wait_for("claude to resume", || logged(&log, &resumed));
    let s = session(&d, &cl.id);
    assert_eq!((s.agent, s.running, s.cwd.as_path()), (Agent::Claude, Some(Agent::Claude), d.home.0.join("proj").as_path()));
}

#[test]
fn reboot_keeps_the_registered_questions() {
    let mut d = Daemon::start();
    claude_stub(&d, &d.home.0.join("claude.log"), false);
    let cl = create_in(&d, "cl", Agent::Claude, Path::new("/tmp"), None, None);
    session_start(&d, &cl.id, Path::new("/tmp"));
    d.ctl().request(&Request::AskUser { by: cl.id.clone(), text: "Which?".into(), about: None, anyway: false, steps: vec![] });
    let asked = |d: &Daemon| session(d, &cl.id).asked.iter().map(|q| (q.number, q.stage)).collect::<Vec<_>>();
    hook(&d, &cl.id, Agent::Claude, json!({"hook_event_name": "PermissionRequest", "tool_name": "Write"}));
    assert_eq!(asked(&d), [(1, AskedStage::Writing)]);
    assert!(session(&d, &cl.id).waiting_since.is_some());
    reboot(&mut d, &[]);
    assert_eq!(asked(&d), [(1, AskedStage::Open)], "the turn went with its agent");
    assert_eq!(session(&d, &cl.id).waiting_since, None, "and so did the dialog");
}

/// claim: restart.claude-typed
#[test]
fn reboot_resumes_hand_typed_claude_in_its_shell() {
    let mut d = Daemon::start();
    let log = d.home.0.join("claude.log");
    claude_stub(&d, &log, true);
    let proj = dir(&d, "proj");
    let s = create_in(&d, "s", Agent::Shell, &proj, None, None);
    wait_for_prompt(&d, &s);
    let mut h = Holder::connect(&s.socket);
    h.attach();
    h.input(b"claude\r");
    wait_for("claude to run in s", || session(&d, &s.id).running == Some(Agent::Claude));
    session_start(&d, &s.id, &proj);
    drop(h);

    reboot(&mut d, &[]);
    let at = std::fs::canonicalize(&proj).unwrap();
    let resumed = format!("--name s --settings {} --system-prompt-snapshot off --resume {CLAUDE_ID} | {}", settings(&d).display(), at.display());
    wait_for("claude to resume in the shell", || logged(&log, &resumed));
    // It ended: the shell's prompt is back.
    let mut h = Holder::connect(&session(&d, &s.id).socket);
    h.attach();
    h.input(b"echo o''k\r");
    h.output_until(&mut vec![], b"ok");
    wait_for("running: shell", || session(&d, &s.id).running == Some(Agent::Shell));
    assert_eq!(session(&d, &s.id).cwd, proj);
}

/// claim: restart.folder-gone, restart.claude-folder-gone
#[test]
fn restore_falls_back_when_the_folder_is_gone() {
    let mut d = Daemon::start();
    claude_stub(&d, &d.home.0.join("claude.log"), false);
    let w = workspace(&d, "W", &d.home.0.join("w"));
    let (gone, gone_too) = (dir(&d, "D"), dir(&d, "E"));
    let sh = create_in(&d, "sh", Agent::Shell, &gone, Some(&w.id), None);
    wait_for_prompt(&d, &sh);
    // As its shell reported it.
    let last = session(&d, &sh.id).agent_cwd.unwrap();
    let cl = create_in(&d, "cl", Agent::Claude, &gone, Some(&w.id), None);
    session_start(&d, &cl.id, &gone_too);
    std::fs::remove_dir_all(&gone).unwrap();
    std::fs::remove_dir_all(&gone_too).unwrap();

    reboot(&mut d, &[]);
    let (sh, cl) = (session(&d, &sh.id), session(&d, &cl.id));
    assert_eq!((sh.cwd.as_path(), cl.cwd.as_path()), (w.folder.as_path(), w.folder.as_path()));
    // Their last folder is where they started now (or, once the shell's
    // prompt reported it, the same folder resolved), not the gone one.
    let at_w = |s: &SessionInfo| s.agent_cwd.as_deref().and_then(|p| std::fs::canonicalize(p).ok());
    let w_real = std::fs::canonicalize(&w.folder).ok();
    assert_eq!((at_w(&sh), at_w(&cl)), (w_real.clone(), w_real), "{:?} {:?}", sh.agent_cwd, cl.agent_cwd);
    let note = format!("{} is gone; started in", last.display());
    let (_h, out) = restored_output(&sh, note.as_bytes());
    assert!(contains(&out, b"restored after a restart"), "{}", text(&out));
    assert_eq!(cl.running, Some(Agent::Shell));
    let (_h, out) = restored_output(&cl, b"claude --resume");
    assert!(contains(&out, b"couldn't resume Claude"), "{}", text(&out));
}

/// claim: restart.logout
#[test]
fn a_killed_holder_comes_back_in_the_same_boot() {
    // A logout: the holder is killed before its child can exit, so it
    // leaves no exit file; the Mac doesn't restart.
    let mut d = Daemon::start();
    let s = create_in(&d, "s", Agent::Shell, Path::new("/tmp"), None, None);
    let mut h = Holder::connect(&s.socket);
    let mut out = h.attach();
    h.input(b"echo before-''logout\r");
    h.output_until(&mut out, b"before-logout");
    drop(h);
    let saved = d.layout().scrollback_file(&s.id);
    wait_for("s's output to be saved", || std::fs::read(&saved).is_ok_and(|b| contains(&b, b"before-logout")));
    kill_all(&mut d);
    assert!(!d.layout().holder_exit(&s.id).exists());
    d.spawn(&[]);
    assert_eq!(list(&d).into_iter().map(|s| s.id).collect::<Vec<_>>(), [s.id.clone()]);
    let (_h, out) = restored_output(&session(&d, &s.id), b"restored after a restart");
    assert!(contains(&out, b"before-logout"), "{}", text(&out));
}

#[test]
fn ended_during_shutdown_comes_back_with_its_children() {
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let p = create_in(&d, "p", Agent::Shell, Path::new("/tmp"), None, None);
    let c = create_in(&d, "c", Agent::Shell, Path::new("/tmp"), None, Some(&p.id));
    exit(&d, &p);
    reboot(&mut d, &[]);
    let (p2, c2) = (session(&d, &p.id), session(&d, &c.id));
    assert_eq!((p2.name.as_str(), p2.parent), ("p", None));
    assert_eq!(c2.parent.as_deref(), Some(p.id.as_str()));
}

/// claim: restart.arranged
#[test]
fn reboot_keeps_tidy_and_creation_order() {
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let w = workspace(&d, "W", &d.home.0.join("w"));
    assert_eq!(d.ctl().request(&Request::SetTidy { workspace: w.id.clone(), tidy: true }), Response::Ok);
    let p = create_in(&d, "p", Agent::Shell, Path::new("/tmp"), Some(&w.id), None);
    let kids: Vec<SessionInfo> =
        ["c1", "c2", "c3"].iter().map(|n| create_in(&d, n, Agent::Shell, Path::new("/tmp"), None, Some(&p.id))).collect();
    for (s, x) in [&p, &kids[0], &kids[1], &kids[2]].into_iter().zip([40, 80, 120, 160]) {
        assert_eq!(d.ctl().request(&Request::SetPosition { id: s.id.clone(), position: Pos { x, y: 60 } }), Response::Ok);
    }
    let places = |l: Vec<SessionInfo>| {
        let mut l: Vec<_> = l.into_iter().map(|s| (s.name, s.position, s.parent)).collect();
        l.sort_by(|a, b| a.0.cmp(&b.0));
        l
    };
    let placed = places(list(&d));
    assert!(placed.len() == 4 && placed.iter().all(|(_, at, _)| at.is_some()), "{placed:?}");
    // Ended sessions are saved after the live ones: the store's order changes.
    exit(&d, &kids[0]);
    exit(&d, &kids[1]);
    let before: Vec<(String, Option<u64>)> = [&p, &kids[2]].iter().map(|s| (s.id.clone(), s.created_at)).collect();
    assert!(before.iter().all(|(_, t)| t.is_some()));
    reboot(&mut d, &[]);
    let Response::Workspaces { workspaces } = d.ctl().request(&Request::ListWorkspaces) else { panic!("workspaces") };
    assert!(workspaces.iter().any(|x| x.id == w.id && x.tidy), "{workspaces:?}");
    assert_eq!(places(list(&d)), placed);
    let mut by_time: Vec<SessionInfo> = list(&d);
    assert_eq!(by_time.len(), 4);
    by_time.sort_by_key(|s| s.created_at);
    assert_eq!(by_time.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["p", "c1", "c2", "c3"]);
    for s in [&p, &kids[0], &kids[1], &kids[2]] {
        assert_eq!(session(&d, &s.id).created_at, s.created_at, "{}", s.name);
    }
}

#[test]
fn connected_within_the_grace_stays_so_after_a_reboot() {
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let p = create_in(&d, "p", Agent::Shell, Path::new("/tmp"), None, None);
    let c = create_in(&d, "c", Agent::Shell, Path::new("/tmp"), None, Some(&p.id));
    let x = create_in(&d, "x", Agent::Shell, Path::new("/tmp"), None, None);
    exit(&d, &p);
    assert_eq!(d.ctl().request(&Request::SetParent { id: c.id.clone(), parent: Some(x.id.clone()) }), Response::Ok);
    reboot(&mut d, &[]);
    assert_eq!(session(&d, &p.id).name, "p", "it came back");
    assert_eq!(session(&d, &c.id).parent, Some(x.id));
}

/// claim: end.stays-gone
#[test]
fn ended_this_boot_stays_gone() {
    // rlyehd restarts in the same boot, within the grace.
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let p = create_in(&d, "p", Agent::Shell, Path::new("/tmp"), None, None);
    let c = create_in(&d, "c", Agent::Shell, Path::new("/tmp"), None, Some(&p.id));
    exit(&d, &p);
    d.kill_rlyehd();
    d.spawn(&[]);
    let l = list(&d);
    assert_eq!(l.iter().map(|s| (s.id.as_str(), s.parent.as_deref())).collect::<Vec<_>>(), [(c.id.as_str(), None)]);
    assert!(!d.layout().session_dir(&p.id).exists());

    // A restart after the grace.
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "100")]);
    let p = create_in(&d, "p", Agent::Shell, Path::new("/tmp"), None, None);
    let c = create_in(&d, "c", Agent::Shell, Path::new("/tmp"), None, Some(&p.id));
    exit(&d, &p);
    let saved = |d: &Daemon| std::fs::read(d.layout().store_file()).is_ok_and(|b| contains(&b, p.id.as_bytes()));
    wait_for("the end to be committed", || !saved(&d));
    reboot(&mut d, &[]);
    let l = list(&d);
    assert_eq!(l.iter().map(|s| (s.id.as_str(), s.parent.as_deref())).collect::<Vec<_>>(), [(c.id.as_str(), None)]);
}

#[test]
fn name_reused_during_the_grace_comes_back_once() {
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let old = create_in(&d, "a", Agent::Shell, Path::new("/tmp"), None, None);
    exit(&d, &old);
    let new = create_in(&d, "a", Agent::Shell, Path::new("/tmp"), None, None);
    reboot(&mut d, &[]);
    let named_a: Vec<_> = list(&d).into_iter().filter(|s| s.name == "a").map(|s| s.id).collect();
    assert_eq!(named_a, [new.id]);
    assert!(!d.layout().session_dir(&old.id).exists());
}

#[test]
fn of_two_ended_with_one_name_the_newer_comes_back() {
    let mut d = Daemon::start_with(&[("CTHUX_END_GRACE_MS", "60000")]);
    let old = create_in(&d, "a", Agent::Shell, Path::new("/tmp"), None, None);
    exit(&d, &old);
    let new = create_in(&d, "a", Agent::Shell, Path::new("/tmp"), None, None);
    exit(&d, &new);
    reboot(&mut d, &[]);
    let named_a: Vec<_> = list(&d).into_iter().filter(|s| s.name == "a").map(|s| s.id).collect();
    assert_eq!(named_a, [new.id]);
    assert!(!d.layout().session_dir(&old.id).exists());
}

/// claim: restart.failed
#[test]
fn an_unrestorable_session_is_kept_for_next_time() {
    let mut d = Daemon::start();
    let s = create_in(&d, "s", Agent::Shell, Path::new("/tmp"), None, None);
    let boot = reboot(&mut d, &[("CTHUX_HOLDER_BIN", "/usr/bin/false")]);
    assert_eq!(list(&d), []);
    let Response::Status { warnings } = d.ctl().request(&Request::Status) else { panic!("not a Status") };
    assert!(
        warnings.iter().any(|w| w.starts_with("Couldn't restore s: ") && w.ends_with(". cthux tries again when it next starts.")),
        "{warnings:?}"
    );
    let store: serde_json::Value = serde_json::from_slice(&std::fs::read(d.layout().store_file()).unwrap()).unwrap();
    assert!(store["sessions"].as_array().unwrap().iter().any(|e| e["id"] == s.id.as_str()), "{store}");
    // Taken: a new session can't have its name.
    let r = d.ctl().request(&Request::Create {
        name: "s".into(),
        agent: Agent::Shell,
        cwd: "/tmp".into(),
        workspace: None,
        parent: None,
        position: None,
        orchestrator: false,
        answers: false,
        instructions: None,
    });
    assert!(matches!(r, Response::Error { code: ErrorCode::NameTaken, .. }), "{r:?}");

    d.kill_rlyehd();
    d.spawn(&[("CTHUX_BOOT_TIME", &boot.to_string())]);
    assert_eq!(list(&d).into_iter().map(|s| s.id).collect::<Vec<_>>(), [s.id]);
}
