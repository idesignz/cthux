//! Sessions whose work would conflict, through a real rlyehd, real holders
//! and real worktrees.

mod common;

use common::*;
use cthux_proto::*;
use serde_json::json;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const FAST: &[(&str, &str)] = &[("CTHUX_CLASHES_MS", "100"), ("CTHUX_CLASH_LASTS_MS", "600")];
/// Long enough for several rounds.
const ROUNDS: Duration = Duration::from_millis(2500);

/// Prints what is typed into it, once it has said so.
const ECHOES: &str = "echo LISTENS; exec /bin/cat";

fn git(d: &Daemon, at: &str, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
    let out = Command::new("git").args(who).args(args).current_dir(d.home.0.join(at)).env("HOME", d.home.0.join("h")).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write(d: &Daemon, file: &str, text: &str) {
    std::fs::write(d.home.0.join(file), text).unwrap();
}

/// A daemon beside a repository `r` with worktrees `a` and `b`.
fn lab(env: &[(&str, &str)]) -> Daemon {
    let d = Daemon::start_prepared(env, |d| write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}{ECHOES}\n")));
    std::fs::create_dir_all(d.home.0.join("r")).unwrap();
    git(&d, "r", &["init", "-q", "-b", "main", "."]);
    write(&d, "r/f", "one\n");
    git(&d, "r", &["add", "-A"]);
    git(&d, "r", &["commit", "-qm", "base"]);
    for at in ["a", "b"] {
        git(&d, "r", &["worktree", "add", "-q", &format!("../{at}"), "-b", at]);
    }
    d
}

/// A new Claude in folder `at` that has had a turn and is idle.
fn claude(d: &Daemon, name: &str, at: &str, parent: Option<&str>, orchestrator: bool) -> SessionInfo {
    let cwd: PathBuf = d.home.0.join(at);
    let req = Request::Create { name: name.into(), agent: Agent::Claude, cwd, workspace: None, parent: parent.map(Into::into), position: None, orchestrator, answers: false, instructions: None };
    let Response::Created { session } = d.ctl().request(&req) else { panic!("create {name}") };
    turn(d, &session.id, "hi", "Done.");
    session
}

fn with(d: &Daemon, id: &str) -> Vec<(String, Vec<String>, u32)> {
    session(d, id).clashes.into_iter().map(|c| (c.with, c.files, c.count)).collect()
}

fn conflict(d: &Daemon) {
    write(d, "a/f", "A\n");
    write(d, "b/f", "B\n");
}

#[test]
fn two_sessions_that_change_one_line_get_the_clash() {
    let d = lab(FAST);
    let (a, b) = (claude(&d, "a", "a", None, false), claude(&d, "b", "b", None, false));
    let beside = claude(&d, "beside", "a", None, false);
    write(&d, "a/f", "A\n");
    std::thread::sleep(ROUNDS);
    assert_eq!(with(&d, &a.id), []);
    write(&d, "b/f", "B\n");
    let f = |id: &str| (id.to_string(), vec!["f".to_string()], 1);
    wait_for("the clash", || with(&d, &b.id) == [f(&a.id), f(&beside.id)]);
    assert_eq!(with(&d, &a.id), [f(&b.id)], "not with the one in its own worktree");
    write(&d, "b/f", "one\n");
    wait_for("its end", || with(&d, &a.id).is_empty() && with(&d, &b.id).is_empty());
}

#[test]
fn an_orchestrator_is_left_out() {
    let d = lab(FAST);
    let (a, b) = (claude(&d, "a", "a", None, false), claude(&d, "b", "b", None, false));
    conflict(&d);
    wait_for("the clash", || with(&d, &a.id).len() == 1);
    let on = Request::SetOrchestrator { id: b.id.clone(), on: true, answers: false, instructions: None };
    assert_eq!(d.ctl().request(&on), Response::Ok);
    wait_for("its end", || with(&d, &a.id).is_empty() && with(&d, &b.id).is_empty());
}

#[test]
fn the_clash_goes_with_the_worktree() {
    let d = lab(FAST);
    let (a, _b) = (claude(&d, "a", "a", None, false), claude(&d, "b", "b", None, false));
    conflict(&d);
    wait_for("the clash", || with(&d, &a.id).len() == 1);
    git(&d, "r", &["worktree", "remove", "--force", "../b"]);
    wait_for("its end", || with(&d, &a.id).is_empty());
}

#[test]
fn the_clash_goes_with_the_session_but_stays_while_git_fails() {
    let d = lab(FAST);
    let (a, b) = (claude(&d, "a", "a", None, false), claude(&d, "b", "b", None, false));
    conflict(&d);
    wait_for("the clash", || with(&d, &a.id).len() == 1);
    // Its index can't be read any more.
    let index = d.home.0.join("r/.git/worktrees/b/index");
    let good = std::fs::read(&index).unwrap();
    std::fs::write(&index, "x").unwrap();
    std::thread::sleep(ROUNDS);
    assert_eq!(with(&d, &a.id).len(), 1);
    std::fs::write(&index, good).unwrap();
    let meta: HolderMeta = serde_json::from_slice(&std::fs::read(d.layout().holder_meta(&b.id)).unwrap()).unwrap();
    let pid = i32::try_from(meta.child_pid).ok().filter(|&p| p > 1).unwrap();
    unsafe { libc::kill(pid, libc::SIGKILL) };
    wait_for("its end", || with(&d, &a.id).is_empty());
}

fn send(d: &Daemon, id: &str, unsent: bool) -> Response {
    d.ctl().request(&Request::SendNotice { id: id.into(), unsent })
}

const TOLD: &str = "cthux: a and b would conflict in f. Decide who goes first, and tell them.";

#[test]
fn the_orchestrator_is_told_once() {
    let mut d = lab(FAST);
    let lead = claude(&d, "lead", "r", None, true);
    let (a, _b) = (claude(&d, "a", "a", Some(&lead.id), false), claude(&d, "b", "b", Some(&lead.id), false));
    assert_eq!(send(&d, &lead.id, false), Response::Ok, "nothing to tell");
    conflict(&d);
    wait_for("the notice", || session(&d, &lead.id).notice);
    assert!(!session(&d, &a.id).notice);

    let blocked = |r: Response, why: Blocked| assert_eq!(r, Response::Blocked { blocked: why });
    blocked(send(&d, &lead.id, true), Blocked::UnsentText);
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    blocked(send(&d, &lead.id, false), Blocked::Working);
    hook(&d, &lead.id, json!({"hook_event_name": "Stop", "last_assistant_message": "Two ways.\n\nWhich one?"}));
    assert!(session(&d, &lead.id).question.is_some());
    blocked(send(&d, &lead.id, false), Blocked::NeedsYou);
    turn(&d, &lead.id, "the first", "Done.");
    assert!(session(&d, &lead.id).notice, "it waits");

    let mut screen = Holder::connect(&lead.socket);
    let mut out = screen.attach();
    screen.output_until(&mut out, b"LISTENS");
    assert!(!contains(&out, b"cthux: a and b"));
    assert_eq!(send(&d, &lead.id, false), Response::Ok);
    screen.output_until(&mut out, TOLD.as_bytes());
    assert!(!session(&d, &lead.id).notice);
    assert_eq!(store(&d)["told_clashes"].as_array().unwrap().len(), 1);

    d.kill_rlyehd();
    d.spawn(&[]);
    wait_for("the clash", || with(&d, &a.id).len() == 1);
    std::thread::sleep(ROUNDS);
    assert!(!session(&d, &lead.id).notice, "not again after a restart");
}

#[test]
fn what_cthux_types_leaves_the_users_questions_open() {
    let d = lab(FAST);
    let lead = claude(&d, "lead", "r", None, true);
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    let ask = Request::AskUser { by: lead.id.clone(), text: "Merge?".into(), about: None, anyway: false, steps: vec![] };
    assert!(matches!(d.ctl().request(&ask), Response::Asked { .. }));
    hook(&d, &lead.id, json!({"hook_event_name": "Stop", "last_assistant_message": "I asked."}));
    let stage = || session(&d, &lead.id).asked[0].stage;
    assert_eq!(stage(), AskedStage::Open);
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": TOLD}));
    assert_eq!(stage(), AskedStage::Open);
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "yes"}));
    assert_eq!(stage(), AskedStage::Replied);
}
