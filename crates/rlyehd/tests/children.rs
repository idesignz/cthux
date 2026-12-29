//! An orchestrator marks its finished children as done and closes them,
//! through a real rlyehd and real holders.

mod common;

use common::*;
use cthux_proto::*;
use serde_json::json;
use std::path::Path;
use std::time::Instant;

/// Has to be killed, which takes three seconds; or ends with the test.
const IGNORES_THE_HANGUP: &str = "trap '' HUP; echo $$ > \"$CTHUX_HOME/$CTHUX_NAME.pid\"; while [ -d \"$CTHUX_HOME\" ]; do /bin/sleep 1; done";

fn mark(d: &Daemon, by: &str, name: &str, done: bool) -> Response {
    d.ctl().request(&Request::MarkChild { by: by.into(), name: name.into(), done })
}

#[test]
fn an_orchestrator_marks_its_child() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    let saved = || store(&d)["sessions"].as_array().unwrap().iter().find(|s| s["id"] == kid.id.as_str()).unwrap()["done"].clone();
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    assert!(session(&d, &kid.id).done && saved() == true);
    assert_eq!(mark(&d, &lead.id, "kid", false), Response::Ok);
    assert!(!session(&d, &kid.id).done && saved() == false);
}

#[test]
fn only_its_own_children() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = create(&d, "kid", Agent::Claude, false, Some(&lead.id), None);
    let mid = create(&d, "mid", Agent::Claude, true, Some(&lead.id), None);
    create(&d, "grandkid", Agent::Claude, false, Some(&mid.id), None);
    let other = create(&d, "other", Agent::Claude, true, None, None);
    for (by, name, why) in [
        ("nope", "kid", "This session isn't one of cthux's."),
        (&kid.id, "kid", "This session isn't an orchestrator."),
        (&lead.id, "nope", "There is no session \"nope\"."),
        (&lead.id, "grandkid", "This session isn't the orchestrator of \"grandkid\"."),
        (&lead.id, "lead", "This session isn't the orchestrator of \"lead\"."),
        (&mid.id, "lead", "This session isn't the orchestrator of \"lead\"."),
        (&other.id, "kid", "This session isn't the orchestrator of \"kid\"."),
    ] {
        assert_eq!(refusal(mark(&d, by, name, true)), why);
    }
    assert!(sessions(&d).iter().all(|s| !s.done));
    assert_eq!(mark(&d, &mid.id, "grandkid", true), Response::Ok);
}

#[test]
fn not_after_it_was_switched_off() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    assert_eq!(d.ctl().request(&Request::SetOrchestrator { id: lead.id.clone(), on: false, answers: false, instructions: None }), Response::Ok);
    assert_eq!(refusal(mark(&d, &lead.id, "kid", true)), "This session isn't an orchestrator.");
    assert!(!session(&d, &kid.id).done);
}

#[test]
fn an_open_question_stays_visible() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    turn(&d, &kid.id, "go on", "Two ways.\n\nWhich one?");
    assert!(session(&d, &kid.id).question.is_some());
    assert_eq!(refusal(mark(&d, &lead.id, "kid", true)), "kid has an open question.");
    let after = session(&d, &kid.id);
    assert!(after.question.is_some() && !after.done);
}

/// A daemon with a workspace in the repository of issue #858, which a stub
/// `gh` reads.
fn with_issue() -> (Daemon, String) {
    let d = Daemon::start_prepared(&[], |d| {
        write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}{WAITS}\n"));
        let gh = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs/gh");
        std::os::unix::fs::symlink(gh, d.stubs().join("gh")).unwrap();
        std::fs::create_dir_all(d.home.0.join("lab/gh")).unwrap();
        let issue = json!({"data": {"repository": {"issue": {
            "number": 858, "title": "Landing page", "url": "https://github.com/o/r/issues/858", "state": "OPEN", "body": "",
            "parent": null, "subIssuesSummary": {"completed": 0, "total": 0},
        }}}});
        std::fs::write(d.home.0.join("lab/gh/858.json"), issue.to_string()).unwrap();
    });
    let folder = d.home.0.join("repo");
    std::fs::create_dir_all(&folder).unwrap();
    for args in [&["init", "-q", "."][..], &["remote", "add", "origin", "git@github.com:o/r.git"]] {
        let git = std::process::Command::new("git").args(args).current_dir(&folder).env("HOME", d.home.0.join("h")).status();
        assert!(git.unwrap().success(), "git {args:?}");
    }
    match d.ctl().request(&Request::CreateWorkspace { name: "shop".into(), folder }) {
        Response::WorkspaceCreated { workspace } => (d, workspace.id),
        r => panic!("create workspace: {r:?}"),
    }
}

#[test]
fn a_new_issue_takes_the_mark_off() {
    let (d, ws) = with_issue();
    let lead = create(&d, "lead", Agent::Claude, true, None, Some(&ws));
    let kid = idle_child(&d, "kid", &lead.id);
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    let start = Request::StartIssue { id: kid.id.clone(), key: "#858".into(), unsent: false, replace: None };
    assert_eq!(d.ctl().request(&start), Response::Ok);
    assert!(!session(&d, &kid.id).done);
    // Typed, but its Claude hasn't said that it begins.
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    assert_eq!(refusal(close(&d, &lead.id, "kid")), "kid is still starting.");
    // Its issue being mentioned again is no new one.
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    turn(&d, &kid.id, "work on gh issue #858", "Done.");
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(session(&d, &kid.id).done);
}

#[test]
fn a_message_leaves_the_mark() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    turn(&d, &kid.id, "run the migrations", "They ran.");
    assert!(session(&d, &kid.id).done);
}

fn close(d: &Daemon, by: &str, name: &str) -> Response {
    d.ctl().request(&Request::CloseChild { by: by.into(), name: name.into() })
}

fn pids(d: &Daemon, id: &str) -> [i32; 2] {
    let meta: HolderMeta = serde_json::from_slice(&std::fs::read(d.layout().holder_meta(id)).unwrap()).unwrap();
    [meta.child_pid, meta.holder_pid].map(|p| i32::try_from(p).ok().filter(|&p| p > 1).expect("a pid"))
}

fn runs(pids: &[i32]) -> bool {
    pids.iter().any(|&p| unsafe { libc::kill(p, 0) } == 0)
}

fn done_child(d: &Daemon, name: &str, lead: &str) -> SessionInfo {
    let s = idle_child(d, name, lead);
    assert_eq!(mark(d, lead, name, true), Response::Ok);
    s
}

/// The process of its `claude`, which ignores the hang-up by now. The shell
/// that launched it doesn't.
fn stubborn(d: &Daemon, name: &str) -> i32 {
    let pid = || std::fs::read_to_string(d.home.0.join(format!("{name}.pid"))).ok()?.trim().parse().ok().filter(|&p| p > 1);
    wait_for("claude to run", || pid().is_some());
    pid().unwrap()
}

#[test]
fn a_finished_child_is_closed() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    let old = pids(&d, &kid.id);
    let mut sub = d.ctl();
    sub.subscribe();
    assert_eq!(close(&d, &lead.id, "kid"), Response::Ok);
    assert!(!runs(&old), "Ok came before its processes were gone");
    assert_eq!(sessions(&d).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [lead.id.as_str()]);
    loop {
        match sub.event_by(Instant::now() + T).expect("its removal") {
            Event::SessionRemoved { id } if id == kid.id => break,
            _ => {}
        }
    }
    assert!(!store(&d).to_string().contains(&kid.id));
    assert!(!d.layout().holder_meta(&kid.id).exists() && !d.layout().session_dir(&kid.id).exists());
    assert!(runs(&pids(&d, &lead.id)));
    idle_child(&d, "kid", &lead.id);
}

#[test]
fn not_while_something_is_open() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let refused = |name: &str, why: &str| assert_eq!(refusal(close(&d, &lead.id, name)), why);
    refused("nope", "There is no session \"nope\".");

    let kid = idle_child(&d, "kid", &lead.id);
    refused("kid", "kid isn't marked as done.");
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    hook(&d, &kid.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    refused("kid", "kid is working.");
    hook(&d, &kid.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "Write"}));
    refused("kid", "kid has an open question.");
    turn(&d, &kid.id, "go on", "Which one?");
    refused("kid", "kid has an open question.");
    turn(&d, &kid.id, "the first", "Done.");
    create(&d, "a", Agent::Shell, false, Some(&kid.id), None);
    create(&d, "b", Agent::Shell, false, Some(&kid.id), None);
    refused("kid", "kid has sessions below it: a, b.");

    create(&d, "new", Agent::Claude, false, Some(&lead.id), None);
    assert_eq!(mark(&d, &lead.id, "new", true), Response::Ok);
    refused("new", "new is still starting.");
    assert_eq!(sessions(&d).len(), 5);
    assert!(runs(&pids(&d, &kid.id)));
}

#[test]
fn unsent_text_holds_it() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    let unsent = |unsent| assert_eq!(d.ctl().request(&Request::SetUnsent { id: kid.id.clone(), unsent }), Response::Ok);
    unsent(true);
    assert_eq!(refusal(close(&d, &lead.id, "kid")), "kid has text in its prompt that isn't sent.");
    unsent(false);
    assert_eq!(close(&d, &lead.id, "kid"), Response::Ok);
    refusal(d.ctl().request(&Request::SetUnsent { id: kid.id.clone(), unsent: true }));
}

#[test]
fn one_that_ignores_the_hang_up() {
    let d = daemon(IGNORES_THE_HANGUP);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    let [child, holder] = pids(&d, &kid.id);
    let old = [child, holder, stubborn(&d, "kid")];
    assert_eq!(close(&d, &lead.id, "kid"), Response::Ok);
    assert!(!runs(&old));
}

#[test]
fn a_stop_in_between_brings_nothing_back() {
    let mut d = daemon(IGNORES_THE_HANGUP);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    let old = [stubborn(&d, "kid")];
    // Asked and not waited for: the answer never comes.
    let mut asking = std::os::unix::net::UnixStream::connect(d.layout().control_socket()).unwrap();
    let mut line = serde_json::to_vec(&Request::CloseChild { by: lead.id.clone(), name: "kid".into() }).unwrap();
    line.push(b'\n');
    std::io::Write::write_all(&mut asking, &line).unwrap();
    wait_for("the close to begin", || store(&d)["removing"].to_string().contains(&kid.id));
    d.kill_rlyehd();
    assert!(runs(&old), "too late to test anything");
    d.spawn(&[]);
    assert!(sessions(&d).iter().all(|s| s.id != kid.id));
    wait_for("its processes to be gone", || !runs(&old));
}

#[test]
fn an_idle_shell_can_be_closed() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = create(&d, "kid", Agent::Shell, false, Some(&lead.id), None);
    wait_for("its prompt", || session(&d, &kid.id).state == SessionState::Idle);
    assert_eq!(mark(&d, &lead.id, "kid", true), Response::Ok);
    assert_eq!(close(&d, &lead.id, "kid"), Response::Ok);
}

#[test]
fn the_command_works_in_a_session() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    let shell = create(&d, "shell", Agent::Shell, false, None, None);
    let mut h = Holder::connect(&shell.socket);
    let mut out = h.attach();
    h.input(b"cthux close kid\r");
    h.output_until(&mut out, b"cthux: This session isn't an orchestrator.");
    let cthux = |args: &[&str]| {
        let out = std::process::Command::new(d.home.0.join("bin/shim/cthux"))
            .args(args)
            .env("CTHUX_HOME", &d.home.0)
            .env("CTHUX_SESSION_ID", &lead.id)
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap())
    };
    assert_eq!(cthux(&["ask", "--for", "kid", "Merge it?"]), (Some(0), "Question 1 is registered, about kid.\n".into()));
    assert_eq!(cthux(&["ask", "Which?"]), (Some(0), "Question 2 is registered.\n  1 (kid) Merge it?\n".into()));
    assert_eq!(cthux(&["answered", "1"]), (Some(0), "Closed.\n  2 Which?\n".into()));
    assert_eq!(cthux(&["questions"]), (Some(0), "  2 Which?\n".into()));
    assert_eq!(cthux(&["done", "kid"]), (Some(0), "kid is marked as done.\n".into()));
    assert_eq!(cthux(&["close", "kid"]), (Some(0), "kid is closed.\n".into()));
    assert!(sessions(&d).iter().all(|s| s.id != kid.id));
}

#[test]
fn a_dialog_that_may_be_open_counts_as_a_question() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    // Two questions in one hook: the first is answered, then Claude waits.
    hook(&d, &kid.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    let q = |text: &str| json!({"question": text, "options": [{"label": "Yes"}, {"label": "No"}]});
    let input = json!({"questions": [q("Now?"), q("Really?")]});
    hook(&d, &kid.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion", "tool_input": input}));
    assert_eq!(d.ctl().request(&Request::InputSeen { id: kid.id.clone() }), Response::Ok);
    hook(&d, &kid.id, json!({"hook_event_name": "Notification", "notification_type": "idle_prompt"}));
    assert_eq!(session(&d, &kid.id).state, SessionState::Idle);
    assert_eq!(refusal(close(&d, &lead.id, "kid")), "kid has an open question.");
    assert_eq!(mark(&d, &lead.id, "kid", false), Response::Ok);
    assert_eq!(refusal(mark(&d, &lead.id, "kid", true)), "kid has an open question.");
}

#[test]
fn a_restart_that_does_not_happen_keeps_the_unsent_text() {
    use std::os::unix::fs::PermissionsExt;
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    assert_eq!(d.ctl().request(&Request::SetUnsent { id: kid.id.clone(), unsent: true }), Response::Ok);
    // The store can't be written.
    let writable = |mode| std::fs::set_permissions(&d.home.0, std::fs::Permissions::from_mode(mode)).unwrap();
    writable(0o500);
    let r = d.ctl().request(&Request::Restart { id: kid.id.clone() });
    writable(0o700);
    assert_eq!(refusal(r), "the change can't be saved");
    assert_eq!(refusal(close(&d, &lead.id, "kid")), "kid has text in its prompt that isn't sent.");
    // One that does happen empties the prompt.
    assert_eq!(d.ctl().request(&Request::Restart { id: kid.id.clone() }), Response::Ok);
    turn(&d, &kid.id, "hi", "Done.");
    assert_eq!(close(&d, &lead.id, "kid"), Response::Ok);
}

#[test]
fn a_registered_question_keeps_a_child_open() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = done_child(&d, "kid", &lead.id);
    let ask = |by: &str, about: Option<&str>| {
        let r = d.ctl().request(&Request::AskUser { by: by.into(), text: "Which?".into(), about: about.map(Into::into), anyway: false, steps: vec![] });
        assert!(matches!(r, Response::Asked { .. }), "{r:?}");
    };
    let answered = |by: &str, n| {
        let r = d.ctl().request(&Request::CloseAsked { by: by.into(), numbers: vec![n] });
        assert!(matches!(r, Response::Asked { .. }), "{r:?}");
    };
    let refused = |by: &str, why: &str| {
        assert_eq!(refusal(close(&d, by, "kid")), why);
        assert_eq!(mark(&d, by, "kid", false), Response::Ok);
        assert_eq!(refusal(mark(&d, by, "kid", true)), why);
        assert!(!session(&d, &kid.id).done);
    };
    // As the user marks it, which no question holds up.
    let done = || assert_eq!(d.ctl().request(&Request::SetDone { id: kid.id.clone(), done: true }), Response::Ok);

    ask(&kid.id, None);
    refused(&lead.id, "kid has an open question.");
    answered(&kid.id, 1);
    done();

    ask(&lead.id, Some("kid"));
    let why = "You asked the user about kid: \"Which?\" (2). Run cthux answered 2 once that is settled.";
    refused(&lead.id, why);
    done();
    // Replied to, but not closed.
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "the first"}));
    refused(&lead.id, why);
    done();

    // It has another orchestrator since.
    let other = create(&d, "other", Agent::Claude, true, None, None);
    assert_eq!(d.ctl().request(&Request::SetParent { id: kid.id.clone(), parent: Some(other.id.clone()) }), Response::Ok);
    refused(&other.id, "lead asked the user about kid: \"Which?\" (2).");
    answered(&lead.id, 2);
    assert_eq!(mark(&d, &other.id, "kid", true), Response::Ok);
    assert_eq!(close(&d, &other.id, "kid"), Response::Ok);
}
