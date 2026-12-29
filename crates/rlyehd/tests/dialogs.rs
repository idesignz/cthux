//! Dialogs that wait for the user's decision in the app, through a real rlyehd.

mod common;

use common::*;
use cthux_proto::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A hook that waits: the connection of its own that `cthux-hook` keeps.
struct Hook(Ctl);

impl Hook {
    /// What it is to print, once it is told.
    fn output(&mut self) -> Option<Value> {
        let line = self.0.line_by(Instant::now() + T).expect("an answer for the hook");
        match serde_json::from_str(&line).unwrap() {
            Response::DialogOutput { output } => output.map(|o| serde_json::from_str(&o).unwrap()),
            r => panic!("not for a hook: {r:?}"),
        }
    }
    fn still_waits(&mut self) {
        assert_eq!(self.0.line_by(Instant::now() + Duration::from_millis(300)), None);
    }
}

fn hold(d: &Daemon, id: &str, payload: Value) -> Hook {
    let mut c = d.ctl();
    c.send(&Request::HoldDialog { id: id.into(), payload, agent: Some(Agent::Claude) });
    Hook(c)
}

fn wants(tool: &str, input: Value) -> Value {
    json!({"hook_event_name": "PermissionRequest", "tool_name": tool, "tool_input": input, "cthux_input": input.to_string()})
}

fn bash(command: &str) -> Value {
    wants("Bash", json!({"command": command}))
}

fn with(mut payload: Value, key: &str, value: Value) -> Value {
    payload[key] = value;
    payload
}

fn from_agent(payload: Value, agent: &str) -> Value {
    with(payload, "agent_id", agent.into())
}

fn after(event: &str, tool: &str, input: Value) -> Value {
    json!({"hook_event_name": event, "tool_name": tool, "tool_input": input, "cthux_input": input.to_string()})
}

/// A `Stop` while agents work in the background.
fn with_agents(payload: Value) -> Value {
    with(payload, "background_tasks", json!([{"id": "a1", "type": "agent", "status": "running"}]))
}

fn ask(questions: Value) -> Value {
    wants("AskUserQuestion", json!({"questions": questions}))
}

fn question(text: &str, multiple: bool) -> Value {
    json!({"question": text, "header": "Colour", "multiSelect": multiple, "options": [{"label": "Red", "description": "Warm"}, {"label": "Blue"}]})
}

fn list(d: &Daemon, id: &str) -> Vec<DialogInfo> {
    match d.ctl().request(&Request::ListDialogs) {
        Response::AllDialogs { sessions } => sessions.into_iter().find(|s| s.session == id).map(|s| s.dialogs).unwrap_or_default(),
        r => panic!("no dialogs: {r:?}"),
    }
}

/// The dialogs of a session, once there are `n`.
fn dialogs(d: &Daemon, id: &str, n: usize) -> Vec<DialogInfo> {
    wait_for("the dialogs", || list(d, id).len() == n);
    assert_eq!(session(d, id).dialogs as usize, n);
    list(d, id)
}

fn one(d: &Daemon, id: &str) -> DialogInfo {
    dialogs(d, id, 1).remove(0)
}

fn answer(d: &Daemon, id: &str, dialog: u64, decision: DialogDecision) -> Response {
    d.ctl().request(&Request::AnswerDialog { id: id.into(), dialog, decision })
}

fn command(command: &str) -> DialogAsk {
    DialogAsk::Permission { tool: "Bash".into(), note: None, warnings: vec![], detail: PermissionDetail::Command { command: command.into() } }
}

fn decision(d: Value) -> Option<Value> {
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": d}}))
}

/// A service, its session, and an app that listens.
fn start() -> (Daemon, String, Ctl) {
    let d = daemon(WAITS);
    let id = lead(&d).id;
    let mut app = d.ctl();
    app.subscribe();
    hook(&d, &id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}));
    (d, id, app)
}

const GONE: &str = "Already answered in the terminal.";

#[test]
fn a_permission_prompt_waits_and_takes_the_decision() {
    let (d, id, mut app) = start();
    let mut hook = hold(&d, &id, bash("ls -la"));
    let dialog = one(&d, &id);
    assert_eq!((&dialog.ask, dialog.background, dialog.cut), (&command("ls -la"), false, false));
    loop {
        match app.event_by(Instant::now() + T).expect("the dialog") {
            Event::Dialogs { session, dialogs } => break assert_eq!((session, dialogs), (id.clone(), vec![dialog.clone()])),
            _ => {}
        }
    }
    assert_eq!(session(&d, &id).state, SessionState::NeedsYou);
    hook.still_waits();
    assert_eq!(answer(&d, &id, dialog.id, DialogDecision::Deny { reason: Some("use the other folder".into()) }), Response::Ok);
    assert_eq!(hook.output(), decision(json!({"behavior": "deny", "message": "use the other folder"})));
    let s = session(&d, &id);
    assert_eq!((s.dialogs, s.state), (0, SessionState::Working));
    assert_eq!(refusal(answer(&d, &id, dialog.id, DialogDecision::Allow)), GONE);
}

#[test]
fn allow_and_a_deny_without_a_reason() {
    let (d, id, _app) = start();
    let mut hook = hold(&d, &id, bash("ls"));
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Allow), Response::Ok);
    assert_eq!(hook.output(), decision(json!({"behavior": "allow"})));
    let mut hook = hold(&d, &id, bash("ls"));
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Deny { reason: None }), Response::Ok);
    assert_eq!(hook.output(), decision(json!({"behavior": "deny", "message": "The user denied this."})));
}

#[test]
fn choices_go_back_by_their_question() {
    let (d, id, _app) = start();
    let questions = json!([question("Which?", false), question("Which else?", true)]);
    let mut hook = hold(&d, &id, ask(questions.clone()));
    let dialog = one(&d, &id);
    let option = |label: &str, description: Option<&str>| ChoiceOption { label: label.into(), description: description.map(Into::into) };
    let q = |text: &str, multiple| ChoiceQuestion {
        text: text.into(),
        header: Some("Colour".into()),
        multiple,
        options: vec![option("Red", Some("Warm")), option("Blue", None)],
    };
    assert_eq!(dialog.ask, DialogAsk::Choice { questions: vec![q("Which?", false), q("Which else?", true)] });
    let choose = |answers: &[&str]| answer(&d, &id, dialog.id, DialogDecision::Choose { answers: answers.iter().map(|a| a.to_string()).collect() });
    for wrong in [&["Red"][..], &["Red", "Blue", "Red"], &["Red", " "]] {
        assert!(matches!(choose(wrong), Response::Error { .. }), "{wrong:?}");
    }
    assert!(matches!(answer(&d, &id, dialog.id, DialogDecision::Allow), Response::Error { .. }), "nothing was chosen");
    hook.still_waits();
    assert_eq!(choose(&["Teal, my own", "Red, Blue"]), Response::Ok);
    let input = json!({"questions": questions, "answers": {"Which?": "Teal, my own", "Which else?": "Red, Blue"}});
    assert_eq!(hook.output(), decision(json!({"behavior": "allow", "updatedInput": input})));
}

#[test]
fn the_terminal_button_ends_the_wait() {
    let (d, id, _app) = start();
    let mut hook = hold(&d, &id, bash("ls"));
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Terminal), Response::Ok);
    assert_eq!(hook.output(), None);
    let s = session(&d, &id);
    assert_eq!((s.dialogs, s.state), (0, SessionState::NeedsYou), "it is still to be answered");
}

#[test]
fn the_tool_that_ran_ends_it() {
    let (d, id, _app) = start();
    for event in ["PostToolUse", "PostToolUseFailure"] {
        let mut waits = hold(&d, &id, bash("ls"));
        one(&d, &id);
        for other in [
            after(event, "Bash", json!({"command": "pwd"})),
            after(event, "Read", json!({"command": "ls"})),
            from_agent(after(event, "Bash", json!({"command": "ls"})), "a1"),
        ] {
            hook(&d, &id, other);
        }
        waits.still_waits();
        hook(&d, &id, after(event, "Bash", json!({"command": "ls"})));
        assert_eq!(waits.output(), None, "{event}");
        dialogs(&d, &id, 0);
    }
}

#[test]
fn the_end_of_the_turn_ends_the_main_agents_but_not_a_background_ones() {
    let (d, id, _app) = start();
    for over in [with_agents(json!({"hook_event_name": "Stop", "last_assistant_message": "waiting"})), json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"})] {
        let mut main = hold(&d, &id, bash("ls"));
        one(&d, &id);
        let mut other = hold(&d, &id, from_agent(bash("ls"), "a1"));
        assert_eq!(dialogs(&d, &id, 2).iter().map(|x| x.background).collect::<Vec<_>>(), [false, true]);
        assert_eq!(session(&d, &id).dialogs_background, 1);
        hook(&d, &id, over);
        assert_eq!(main.output(), None);
        assert!(one(&d, &id).background);
        assert!(session(&d, &id).waiting_since.is_some(), "also while it is idle");
        other.still_waits();
        assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Allow), Response::Ok);
        assert_eq!(other.output(), decision(json!({"behavior": "allow"})));
    }
}

#[test]
fn a_key_ends_only_a_single_permission_prompt_of_the_main_agent() {
    let (d, id, _app) = start();
    let key = || assert_eq!(d.ctl().request(&Request::InputSeen { id: id.clone() }), Response::Ok);
    let mut a = hold(&d, &id, bash("ls"));
    one(&d, &id);
    let mut b = hold(&d, &id, from_agent(bash("pwd"), "a1"));
    let two = dialogs(&d, &id, 2);
    key();
    a.still_waits();
    assert_eq!(answer(&d, &id, two[0].id, DialogDecision::Allow), Response::Ok);
    a.output();
    key();
    b.still_waits();
    assert_eq!(answer(&d, &id, two[1].id, DialogDecision::Allow), Response::Ok);
    b.output();
    let mut choice = hold(&d, &id, ask(json!([question("Which?", false)])));
    one(&d, &id);
    key();
    choice.still_waits();
    hook(&d, &id, json!({"hook_event_name": "Stop"}));
    choice.output();
    let mut single = hold(&d, &id, bash("ls"));
    one(&d, &id);
    key();
    assert_eq!(single.output(), None);
}

#[test]
fn the_hook_that_goes_ends_it() {
    let (d, id, _app) = start();
    let hook = hold(&d, &id, bash("ls"));
    let dialog = one(&d, &id);
    drop(hook);
    dialogs(&d, &id, 0);
    assert_eq!(refusal(answer(&d, &id, dialog.id, DialogDecision::Allow)), GONE);
}

#[test]
fn nobody_there_answers_at_once() {
    let d = daemon(WAITS);
    let id = lead(&d).id;
    assert_eq!(hold(&d, &id, bash("ls")).output(), None);
    let s = session(&d, &id);
    assert_eq!((s.dialogs, s.state), (0, SessionState::NeedsYou), "it is reported all the same");
}

#[test]
fn an_app_that_goes_ends_all_but_not_one_that_comes_back_in_time() {
    let d = Daemon::start_prepared(&[("CTHUX_APP_GONE_MS", "600")], |d| write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}{WAITS}\n")));
    let id = lead(&d).id;
    let app = || {
        let mut c = d.ctl();
        c.subscribe();
        c
    };
    let first = app();
    let mut hook = hold(&d, &id, from_agent(bash("ls"), "a1"));
    one(&d, &id);
    drop(first);
    let second = app();
    std::thread::sleep(Duration::from_millis(900));
    hook.still_waits();
    drop(second);
    assert_eq!(hook.output(), None);
    dialogs(&d, &id, 0);
}

#[test]
fn some_are_left_to_the_terminal() {
    let (d, id, _app) = start();
    let none = json!({"question": "Which?", "options": []});
    for (what, payload) in [
        ("a plan", wants("ExitPlanMode", json!({"plan": "Do it"}))),
        ("equal questions", ask(json!([question("Which?", false), question("Which?", false)]))),
        ("nothing to choose", ask(json!([none]))),
        ("no question", ask(json!([]))),
    ] {
        assert_eq!(hold(&d, &id, payload).output(), None, "{what}");
    }
    assert_eq!(session(&d, &id).dialogs, 0);
}

#[test]
fn an_edit_a_write_and_any_other_tool() {
    let (d, id, _app) = start();
    let warned = std::cell::RefCell::new(vec![]);
    let detail = |tool: &str, input: Value| {
        let mut hook = hold(&d, &id, wants(tool, input));
        let dialog = one(&d, &id);
        answer(&d, &id, dialog.id, DialogDecision::Allow);
        hook.output();
        dialogs(&d, &id, 0);
        match dialog.ask {
            DialogAsk::Permission { note, warnings, detail, .. } => {
                *warned.borrow_mut() = warnings;
                (note, detail)
            }
            a => panic!("no permission: {a:?}"),
        }
    };
    let file = || "/w/a.txt".to_string();
    assert_eq!(detail("Write", json!({"file_path": "/w/a.txt", "content": "hi\n"})), (None, PermissionDetail::Write { file: file(), content: "hi\n".into() }));
    assert_eq!(
        detail("Edit", json!({"file_path": "/w/a.txt", "old_string": "a", "new_string": "b", "replace_all": true})),
        (None, PermissionDetail::Edit { file: file(), old: "a".into(), new: "b".into(), all: true })
    );
    let input = "{\n  \"url\": \"https://x.test\"\n}".to_string();
    assert_eq!(detail("WebFetch", json!({"url": "https://x.test"})), (None, PermissionDetail::Other { input }));
    let (note, _) = detail("Bash", json!({"command": "ls", "description": "List", "run_in_background": true, "timeout": 5000}));
    assert_eq!((note.as_deref(), warned.take()), (Some("List"), vec!["It runs in the background.".to_string()]));
    detail("Bash", json!({"command": "ls", "dangerouslyDisableSandbox": true}));
    assert_eq!(warned.take(), ["It runs without the sandbox."]);
    // What this build doesn't know is shown as it is.
    assert!(matches!(detail("Bash", json!({"command": "ls", "as_root": true})).1, PermissionDetail::Other { input } if input.contains("as_root")));
}

#[test]
fn hidden_characters_are_shown() {
    let (d, id, _app) = start();
    let _hook = hold(&d, &id, bash("echo\ta\u{200b}b \u{202e}x\u{1b}[8m\r\nls"));
    assert_eq!(one(&d, &id).ask, command("echo\ta\\u{200b}b \\u{202e}x\\u{1b}[8m\\u{d}\nls"));
    // Blank, or a line break that only some see.
    let _hook = hold(&d, &id, bash("a\u{2028}b\u{3164}c\u{a0}d\u{fe0f}"));
    assert_eq!(dialogs(&d, &id, 2)[1].ask, command("a\\u{2028}b\\u{3164}c\\u{a0}d\\u{fe0f}"));
}

#[test]
fn a_cut_one_can_only_go_to_the_terminal() {
    let (d, id, _app) = start();
    let mut hook = hold(&d, &id, with(bash("ls …"), "cthux_cut", true.into()));
    let dialog = one(&d, &id);
    assert!(dialog.cut);
    for no in [DialogDecision::Allow, DialogDecision::Deny { reason: None }] {
        assert!(matches!(answer(&d, &id, dialog.id, no), Response::Error { .. }));
    }
    assert_eq!(answer(&d, &id, dialog.id, DialogDecision::Terminal), Response::Ok);
    assert_eq!(hook.output(), None);
}

#[test]
fn what_it_said_before_comes_with_it() {
    let (d, id, _app) = start();
    let file = d.home.0.join("transcript.jsonl");
    let said = |text: &str| json!({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}}).to_string();
    let user = |content: Value| json!({"type": "user", "message": {"content": content}}).to_string();
    let result = json!([{"type": "tool_result", "content": "ok"}]);
    let turn = [said("From the turn before."), user("go".into())].join("\n");
    std::fs::write(&file, format!("{turn}\n")).unwrap();
    let payload = |p: Value| with(p, "transcript_path", file.to_str().unwrap().into());
    let mut hook = hold(&d, &id, payload(bash("ls")));
    let dialog = one(&d, &id);
    assert_eq!(dialog.said, None);
    // Claude writes it a moment later.
    std::fs::write(&file, format!("{turn}\n{}\n{}\n{}\n", said("First."), user(result), said("I look at \u{1b}[1mthe folder."))).unwrap();
    wait_for("what it said", || one(&d, &id).said.as_deref() == Some("I look at the folder."));
    answer(&d, &id, dialog.id, DialogDecision::Allow);
    hook.output();
    // A background agent's words are in another file.
    let _hook = hold(&d, &id, from_agent(payload(bash("ls")), "a1"));
    one(&d, &id);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(one(&d, &id).said, None);
}

#[test]
fn nothing_of_it_is_saved_or_logged() {
    let (d, id, _app) = start();
    // At the end: the line that lists show is cut before it.
    let mut hook = hold(&d, &id, bash(&format!("echo {} SECRETMARK", "x".repeat(300))));
    let dialog = one(&d, &id);
    answer(&d, &id, dialog.id, DialogDecision::Deny { reason: Some("SECRETMARK".into()) });
    hook.output();
    let out = std::process::Command::new("/usr/bin/grep").args(["-rl", "SECRETMARK"]).arg(&d.home.0).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
}

/// The real `cthux-hook`, as Claude runs it.
fn run_hook(d: &Daemon, id: &str, payload: &Value) -> std::process::Child {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(sibling("cthux-hook"))
        .args(["hook", "claude"])
        .env("CTHUX_HOME", &d.home.0)
        .env("CTHUX_SESSION_ID", id)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
    c
}

#[test]
fn the_real_hook_prints_the_decision_or_nothing_when_rlyehd_dies() {
    let (mut d, id, app) = start();
    let mut payload = bash("ls");
    payload.as_object_mut().unwrap().remove("cthux_input");
    let c = run_hook(&d, &id, &payload);
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Allow), Response::Ok);
    let out = c.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(serde_json::from_slice::<Value>(&out.stdout).ok(), decision(json!({"behavior": "allow"})));

    let c = run_hook(&d, &id, &payload);
    one(&d, &id);
    drop(app);
    d.kill_rlyehd();
    let out = c.wait_with_output().unwrap();
    assert!(out.status.success() && out.stdout.is_empty());
}

#[test]
fn the_settings_give_a_dialog_a_day() {
    let d = daemon(WAITS);
    let settings: Value = serde_json::from_slice(&std::fs::read(d.home.0.join("bin/claude-settings.json")).unwrap()).unwrap();
    let hook = |event: &str| settings["hooks"][event][0]["hooks"][0]["timeout"].clone();
    assert_eq!((hook("PermissionRequest"), hook("PostToolUse")), (86400.into(), Value::Null));
}

fn in_terminal(d: &Daemon, id: &str) -> u32 {
    session(d, id).dialogs_in_terminal
}

/// Has a question of session `id` answered, which types into it.
fn send_answer(d: &Daemon, id: &str) -> Response {
    let r = d.ctl().request(&Request::AskUser { by: id.into(), text: "Which?".into(), about: None, anyway: true, steps: vec![] });
    let Response::Asked { number: Some(n), .. } = r else { panic!("not asked: {r:?}") };
    d.ctl().request(&Request::SendAnswer { id: id.into(), numbers: vec![n], asked: None, text: "1".into(), unsent: false })
}

const NEEDS_YOU: Response = Response::Blocked { blocked: Blocked::NeedsYou };

#[test]
fn nothing_is_typed_into_a_dialog_that_moved_to_the_terminal() {
    let mut d = Daemon::start_prepared(&[("CTHUX_APP_GONE_MS", "100")], |d| write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}{WAITS}\n")));
    let id = lead(&d).id;
    let mut app = d.ctl();
    app.subscribe();
    let mut waits = hold(&d, &id, from_agent(bash("ls"), "a1"));
    one(&d, &id);
    // The main agent goes on: nothing but the dialog itself tells that it is open.
    hook(&d, &id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go on"}));
    hook(&d, &id, with_agents(json!({"hook_event_name": "Stop", "last_assistant_message": "Done."})));
    assert_eq!(session(&d, &id).state, SessionState::Idle);
    assert_eq!(send_answer(&d, &id), NEEDS_YOU, "it may move there at any moment");
    drop(app);
    assert_eq!(waits.output(), None);
    wait_for("the dialog to move", || in_terminal(&d, &id) == 1);
    assert_eq!(send_answer(&d, &id), NEEDS_YOU);
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(in_terminal(&d, &id), 1);
    assert_eq!(send_answer(&d, &id), NEEDS_YOU);
    assert_eq!(d.ctl().request(&Request::InputSeen { id: id.clone() }), Response::Ok);
    assert_eq!(in_terminal(&d, &id), 0);
    assert_eq!(send_answer(&d, &id), Response::Ok);
}

#[test]
fn a_dialog_held_at_a_restart_of_rlyehd_is_in_the_terminal_then() {
    let (mut d, id, _app) = start();
    let _waits = hold(&d, &id, from_agent(bash("ls"), "a1"));
    one(&d, &id);
    hook(&d, &id, with_agents(json!({"hook_event_name": "Stop"})));
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!((session(&d, &id).dialogs, in_terminal(&d, &id)), (0, 1));
    hook(&d, &id, json!({"hook_event_name": "Stop", "background_tasks": []}));
    assert_eq!(in_terminal(&d, &id), 0, "no agent is left that could ask");
}

#[test]
fn an_answer_here_leaves_one_in_the_terminal_open() {
    let (d, id, _app) = start();
    assert_eq!(hold(&d, &id, wants("ExitPlanMode", json!({"plan": "Do it"}))).output(), None);
    assert_eq!(in_terminal(&d, &id), 1);
    let mut other = hold(&d, &id, from_agent(bash("ls"), "a1"));
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Allow), Response::Ok);
    other.output();
    let s = session(&d, &id);
    assert_eq!((s.state, s.dialogs, s.dialogs_in_terminal), (SessionState::NeedsYou, 0, 1));
    hook(&d, &id, after("PostToolUse", "ExitPlanMode", json!({"plan": "Do it"})));
    assert_eq!(in_terminal(&d, &id), 0);
}

#[test]
fn after_the_last_answer_the_session_can_be_typed_into() {
    let (d, id, _app) = start();
    let mut waits = hold(&d, &id, from_agent(bash("ls"), "a1"));
    one(&d, &id);
    hook(&d, &id, with_agents(json!({"hook_event_name": "Stop"})));
    assert_eq!(answer(&d, &id, one(&d, &id).id, DialogDecision::Allow), Response::Ok);
    waits.output();
    assert_eq!(send_answer(&d, &id), Response::Ok);
}

#[test]
fn a_hook_that_goes_without_a_key_leaves_its_dialog_in_the_terminal() {
    let (d, id, _app) = start();
    let choice = || ask(json!([question("Which?", false)]));
    let hook_ = hold(&d, &id, choice());
    one(&d, &id);
    drop(hook_);
    wait_for("the dialog to move", || in_terminal(&d, &id) == 1);
    hook(&d, &id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}));
    assert_eq!(in_terminal(&d, &id), 0);
    // An Esc: Claude ends the hook itself.
    let hook_ = hold(&d, &id, choice());
    one(&d, &id);
    d.ctl().request(&Request::InputSeen { id: id.clone() });
    drop(hook_);
    dialogs(&d, &id, 0);
    assert_eq!(in_terminal(&d, &id), 0);
}

#[test]
fn dialogs_end_with_their_agent() {
    let (d, id, _app) = start();
    let ends: [&dyn Fn(); 3] = [
        &|| hook(&d, &id, json!({"hook_event_name": "SessionStart", "source": "startup", "session_id": "new"})),
        &|| hook(&d, &id, json!({"hook_event_name": "Stop", "background_tasks": []})),
        &|| assert_eq!(d.ctl().request(&Request::AgentStarted { id: id.clone(), agent: Agent::Shell }), Response::Ok),
    ];
    for end in ends {
        assert_eq!(hold(&d, &id, wants("ExitPlanMode", json!({}))).output(), None);
        let mut a = hold(&d, &id, bash("ls"));
        one(&d, &id);
        let mut b = hold(&d, &id, from_agent(bash("ls"), "a1"));
        dialogs(&d, &id, 2);
        end();
        assert_eq!((a.output(), b.output()), (None, None));
        assert_eq!((session(&d, &id).dialogs, in_terminal(&d, &id)), (0, 0));
    }
}

#[test]
fn a_number_is_never_used_again_also_after_a_restart() {
    let (mut d, id, _app) = start();
    let _a = hold(&d, &id, bash("ls"));
    let first = one(&d, &id).id;
    let _b = hold(&d, &id, bash("ls"));
    let second = dialogs(&d, &id, 2)[1].id;
    d.kill_rlyehd();
    d.spawn(&[]);
    let mut app = d.ctl();
    app.subscribe();
    let _c = hold(&d, &id, bash("ls"));
    let third = one(&d, &id).id;
    assert!(first < second && second < third, "{first} {second} {third}");
}
