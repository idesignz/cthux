//! Sessions register their questions for the user and close them, through a
//! real rlyehd and real holders.

mod common;

use common::*;
use cthux_proto::*;
use serde_json::json;

fn asked(r: Response) -> (Option<u64>, Vec<AskedQuestion>) {
    match r {
        Response::Asked { number, open } => (number, open),
        r => panic!("no questions: {r:?}"),
    }
}

fn request_ask(d: &Daemon, by: &str, text: &str, about: Option<&str>, anyway: bool) -> Response {
    d.ctl().request(&Request::AskUser { by: by.into(), text: text.into(), about: about.map(Into::into), anyway, steps: vec![] })
}

/// The number of the new question.
fn ask(d: &Daemon, by: &str, text: &str) -> u64 {
    asked(request_ask(d, by, text, None, false)).0.expect("a number")
}

fn close(d: &Daemon, by: &str, numbers: &[u64]) -> Response {
    d.ctl().request(&Request::CloseAsked { by: by.into(), numbers: numbers.to_vec() })
}

fn list(d: &Daemon, by: &str) -> Vec<AskedQuestion> {
    asked(d.ctl().request(&Request::ListAsked { by: by.into() })).1
}

fn numbers(open: &[AskedQuestion]) -> Vec<u64> {
    open.iter().map(|q| q.number).collect()
}

fn dismiss(d: &Daemon, id: &str, number: Option<u64>) -> Response {
    d.ctl().request(&Request::DismissQuestion { id: id.into(), number })
}

#[test]
fn a_question_is_registered_listed_and_closed() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let mut sub = d.ctl();
    sub.subscribe();
    hook(&d, &lead.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}));
    let (number, open) = asked(request_ask(&d, &lead.id, "Which?", None, false));
    assert_eq!((number, numbers(&open)), (Some(1), vec![1]));
    assert_eq!((open[0].text.as_str(), open[0].about.as_deref(), open[0].stage), ("Which?", None, AskedStage::Writing));
    assert!(open[0].at > 1_700_000_000_000);
    loop {
        match sub.event_by(std::time::Instant::now() + T).expect("the question") {
            Event::SessionUpdated { session } if !session.asked.is_empty() => break assert_eq!(session.asked, open),
            _ => {}
        }
    }
    hook(&d, &lead.id, json!({"hook_event_name": "Stop", "last_assistant_message": "Done."}));
    let (number, open) = asked(request_ask(&d, &lead.id, "And then?", None, false));
    assert_eq!((number, numbers(&open)), (Some(2), vec![1, 2]));
    assert_eq!(open[1].stage, AskedStage::Open);
    assert_eq!(list(&d, &lead.id), open);
    assert_eq!(session(&d, &lead.id).asked, open);
    let (number, left) = asked(close(&d, &lead.id, &[1]));
    assert_eq!((number, numbers(&left)), (None, vec![2]));
    assert_eq!(list(&d, &lead.id), left);
    for r in [request_ask(&d, "nope", "Which?", None, false), close(&d, "nope", &[2]), d.ctl().request(&Request::ListAsked { by: "nope".into() })] {
        assert_eq!(refusal(r), "This session isn't one of cthux's.");
    }
}

#[test]
fn numbers_are_never_used_again() {
    let mut d = daemon(WAITS);
    let lead = lead(&d);
    assert_eq!(ask(&d, &lead.id, "Which?"), 1);
    asked(close(&d, &lead.id, &[1]));
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(ask(&d, &lead.id, "Which?"), 2);
}

#[test]
fn closing_one_that_the_user_ticked_off_is_fine() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    ask(&d, &lead.id, "One?");
    ask(&d, &lead.id, "Two?");
    assert_eq!(dismiss(&d, &lead.id, Some(1)), Response::Ok);
    assert_eq!(numbers(&list(&d, &lead.id)), [2]);
    assert_eq!(asked(close(&d, &lead.id, &[1, 2])), (None, vec![]));
    refusal(dismiss(&d, "nope", Some(1)));
}

#[test]
fn a_number_of_another_session_closes_nothing() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let other = create(&d, "other", Agent::Claude, false, None, None);
    ask(&d, &lead.id, "Mine?");
    ask(&d, &other.id, "Theirs?");
    assert_eq!(refusal(close(&d, &lead.id, &[1, 2])), "Question 2 isn't this session's.");
    assert_eq!(refusal(close(&d, &lead.id, &[1, 99])), "There is no question 99.");
    assert_eq!((numbers(&list(&d, &lead.id)), numbers(&list(&d, &other.id))), (vec![1], vec![2]));
}

#[test]
fn a_question_is_one_clean_line() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let open = asked(request_ask(&d, &lead.id, "a\n\u{1b}[31mb\"ü", None, false)).1;
    assert_eq!(open[0].text, "a b\"ü");
    ask(&d, &lead.id, &"ü".repeat(500));
    let too_long = refusal(request_ask(&d, &lead.id, &"ü".repeat(501), None, false));
    assert_eq!(too_long, "The text has 501 characters; at most 500 are possible. Put the context in your answer.");
    assert_eq!(refusal(request_ask(&d, &lead.id, "  \n", None, false)), "The text is empty.");
    assert_eq!(numbers(&list(&d, &lead.id)), [1, 2]);
}

#[test]
fn ready_work_is_registered_with_its_steps() {
    let mut d = daemon(WAITS);
    let s = idle_child(&d, "s1", &lead(&d).id);
    let ready = |d: &Daemon, steps: &[String]| d.ctl().request(&Request::AskUser { by: s.id.clone(), text: "The list".into(), about: None, anyway: false, steps: steps.to_vec() });
    let (number, open) = asked(ready(&d, &["Open\n it".into(), "Press ✓".into()]));
    assert_eq!(open[0].steps, ["Open it", "Press ✓"]);
    assert_eq!(refusal(ready(&d, &[" ".into()])), "The text is empty.");
    assert_eq!(refusal(ready(&d, &vec!["x".to_string(); 21])), "There are 21 steps; at most 20 are possible.");
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(list(&d, &s.id)[0].steps, ["Open it", "Press ✓"]);
    assert_eq!(asked(close(&d, &s.id, &[number.unwrap()])).1, []);
}

#[test]
fn only_the_orchestrator_asks_about_a_session() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let kid = idle_child(&d, "kid", &lead.id);
    let other = create(&d, "other", Agent::Claude, true, None, None);
    for (by, name, why) in [
        (&other.id, "kid", "This session isn't the orchestrator of \"kid\"."),
        (&lead.id, "lead", "This session isn't the orchestrator of \"lead\"."),
        (&lead.id, "nope", "There is no session \"nope\"."),
        (&kid.id, "lead", "This session isn't an orchestrator."),
    ] {
        assert_eq!(refusal(request_ask(&d, by, "Which?", Some(name), true)), why);
    }
    let open = asked(request_ask(&d, &lead.id, "Which?", Some("kid"), false)).1;
    assert_eq!((open[0].about.as_deref(), open[0].about_name.as_deref()), (Some(kid.id.as_str()), Some("kid")));
    assert!(session(&d, &kid.id).asked.is_empty());
}

#[test]
fn a_question_open_in_the_session_itself_is_not_asked_again() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    let refused = |name: &str, open: &str| {
        let why = format!("{name} has an open question itself: \"{open}\". Leave it to that session, or use --anyway if yours is a different one.");
        assert_eq!(refusal(request_ask(&d, &lead.id, "Which?", Some(name), false)), why);
        asked(request_ask(&d, &lead.id, "Another?", Some(name), true));
    };
    let plain = idle_child(&d, "plain", &lead.id);
    turn(&d, &plain.id, "go on", "Two ways.\n\nWhich one?");
    refused("plain", "Which one?");

    let dialog = idle_child(&d, "dialog", &lead.id);
    hook(&d, &dialog.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "Write"}));
    refused("dialog", "wants to use Write");

    let silent = create(&d, "silent", Agent::Claude, false, Some(&lead.id), None);
    hook(&d, &silent.id, json!({"hook_event_name": "Elicitation", "message": "Your name?"}));
    refused("silent", "a dialog");

    let registered = idle_child(&d, "registered", &lead.id);
    ask(&d, &registered.id, "Mine?");
    refused("registered", "Mine?");
}

#[test]
fn the_user_ticks_off_a_plain_text_question() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    turn(&d, &lead.id, "go on", "Two ways.\n\nWhich one?");
    ask(&d, &lead.id, "Registered?");
    assert!(session(&d, &lead.id).question.is_some());
    assert_eq!(dismiss(&d, &lead.id, None), Response::Ok);
    let s = session(&d, &lead.id);
    assert_eq!((s.question, numbers(&s.asked)), (None, vec![1]));
}

#[test]
fn questions_survive_a_restart_of_the_service() {
    let mut d = daemon(WAITS);
    let lead = lead(&d);
    ask(&d, &lead.id, "Which?");
    let before = list(&d, &lead.id);
    assert_eq!(store(&d)["last_question"], 1);
    d.kill_rlyehd();
    // Also without the counter, no number is used again.
    let mut saved = store(&d);
    saved.as_object_mut().unwrap().remove("last_question");
    std::fs::write(d.layout().store_file(), saved.to_string()).unwrap();
    d.spawn(&[]);
    assert_eq!(list(&d, &lead.id), before);
    assert_eq!(ask(&d, &lead.id, "And?"), 2);
}

fn say(d: &Daemon, id: &str, event: &str) {
    hook(d, id, json!({"hook_event_name": event}));
}

fn prompt(d: &Daemon, id: &str, text: &str) {
    hook(d, id, json!({"hook_event_name": "UserPromptSubmit", "prompt": text}));
}

fn stop(d: &Daemon, id: &str, answer: &str) {
    hook(d, id, json!({"hook_event_name": "Stop", "last_assistant_message": answer}));
}

/// The numbers and stages of what session `by` has asked.
fn stages(d: &Daemon, by: &str) -> Vec<(u64, AskedStage)> {
    list(d, by).iter().map(|q| (q.number, q.stage)).collect()
}

/// A session with one question, whose turn is over.
fn with_question(d: &Daemon, name: &str) -> SessionInfo {
    let s = create(d, name, Agent::Claude, false, None, None);
    prompt(d, &s.id, "go");
    ask(d, &s.id, "Which?");
    stop(d, &s.id, "Done.");
    s
}

#[test]
fn a_question_counts_once_the_turn_is_over() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    prompt(&d, &lead.id, "go");
    ask(&d, &lead.id, "Which?");
    ask(&d, &lead.id, "And then?");
    say(&d, &lead.id, "PostToolUse");
    assert_eq!(stages(&d, &lead.id), [(1, AskedStage::Writing), (2, AskedStage::Writing)]);
    let mut sub = d.ctl();
    sub.subscribe();
    stop(&d, &lead.id, "Two things.\n\nWhich one?");
    // Not what it asks in its answer: that mostly repeats the registered ones.
    loop {
        if let Event::SessionUpdated { session } = sub.event_by(std::time::Instant::now() + T).expect("the update") {
            assert_eq!(session.question, None);
            assert!(session.asked.iter().all(|q| q.stage == AskedStage::Open), "{:?}", session.asked);
            break;
        }
    }
    assert_eq!(stages(&d, &lead.id), [(1, AskedStage::Open), (2, AskedStage::Open)]);
}

#[test]
fn a_registered_question_repeated_in_the_answer_is_one_question() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    for (name, by_user) in [("ticked", true), ("answered", false)] {
        let kid = idle_child(&d, name, &lead.id);
        prompt(&d, &kid.id, "go");
        let n = ask(&d, &kid.id, "Which one?");
        stop(&d, &kid.id, "Two ways.\n\nWhich one?");
        let s = session(&d, &kid.id);
        assert_eq!((s.question, numbers(&s.asked)), (None, vec![n]));
        if by_user {
            assert_eq!(dismiss(&d, &kid.id, Some(n)), Response::Ok);
        } else {
            asked(close(&d, &kid.id, &[n]));
        }
        let s = session(&d, &kid.id);
        assert_eq!((s.question, s.asked, s.waiting_since), (None, vec![], None));
        assert_eq!(d.ctl().request(&Request::MarkChild { by: lead.id.clone(), name: name.into(), done: true }), Response::Ok);
    }
}

#[test]
fn a_plain_question_from_before_stays_beside_a_registered_one() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    turn(&d, &lead.id, "go", "Two ways.\n\nWhich one?");
    prompt(&d, &lead.id, "<cross-session-message from=\"u\" from-name=\"x\">\nhi\n</cross-session-message>");
    let n = ask(&d, &lead.id, "And the icon?");
    stop(&d, &lead.id, "x is ready.\n\nAnd the icon?");
    let plain = || session(&d, &lead.id).question.map(|q| q.line);
    assert_eq!((plain().as_deref(), stages(&d, &lead.id)), (Some("Which one?"), vec![(n, AskedStage::Open)]));
    asked(close(&d, &lead.id, &[n]));
    assert_eq!((plain().as_deref(), stages(&d, &lead.id)), (Some("Which one?"), vec![]));
}

#[test]
fn a_plain_question_counts_once_the_registered_ones_are_closed() {
    let d = daemon(WAITS);
    let s = with_question(&d, "s");
    prompt(&d, &s.id, "the first");
    asked(close(&d, &s.id, &[1]));
    stop(&d, &s.id, "Done.\n\nShall I go on?");
    assert_eq!(session(&d, &s.id).question.map(|q| q.line).as_deref(), Some("Shall I go on?"));
}

#[test]
fn a_question_asked_beside_a_dialog_is_still_being_written() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    hook(&d, &lead.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "Write"}));
    assert_eq!(session(&d, &lead.id).state, SessionState::NeedsYou);
    ask(&d, &lead.id, "Which?");
    assert_eq!(stages(&d, &lead.id), [(1, AskedStage::Writing)]);
}

#[test]
fn a_turn_that_breaks_off_leaves_its_questions_open() {
    let d = daemon(WAITS);
    let ends = [
        json!({"hook_event_name": "Notification", "notification_type": "idle_prompt"}),
        json!({"hook_event_name": "StopFailure"}),
    ];
    for (i, end) in ends.into_iter().enumerate() {
        let s = create(&d, &format!("s{i}"), Agent::Claude, false, None, None);
        prompt(&d, &s.id, "go");
        let replied = ask(&d, &s.id, "Which?");
        stop(&d, &s.id, "Done.");
        prompt(&d, &s.id, "the first");
        let new = ask(&d, &s.id, "And then?");
        assert_eq!(stages(&d, &s.id), [(replied, AskedStage::Replied), (new, AskedStage::Writing)]);
        hook(&d, &s.id, end);
        assert_eq!(stages(&d, &s.id), [(replied, AskedStage::Open), (new, AskedStage::Open)]);
    }
}

#[test]
fn a_reply_leaves_the_questions_that_are_not_closed() {
    let d = daemon(WAITS);
    let lead = lead(&d);
    prompt(&d, &lead.id, "go");
    for q in ["One?", "Two?", "Three?"] {
        ask(&d, &lead.id, q);
    }
    stop(&d, &lead.id, "Done.");
    prompt(&d, &lead.id, "yes to the first");
    assert_eq!(stages(&d, &lead.id), [1, 2, 3].map(|n| (n, AskedStage::Replied)));
    asked(close(&d, &lead.id, &[1]));
    stop(&d, &lead.id, "Done.");
    assert_eq!(stages(&d, &lead.id), [2, 3].map(|n| (n, AskedStage::Open)));
}

#[test]
fn a_message_from_a_session_is_no_reply() {
    let d = daemon(WAITS);
    let s = with_question(&d, "s");
    for text in ["<cross-session-message from=\"u\" from-name=\"x\">\nhi\n</cross-session-message>", "<task-notification>\ndone\n</task-notification>"] {
        prompt(&d, &s.id, text);
        assert_eq!(stages(&d, &s.id), [(1, AskedStage::Open)], "{text}");
    }
}

/// claim: questions.cleared
#[test]
fn clear_and_quitting_forget_the_questions() {
    let d = daemon(WAITS);
    let start = |id: &str, source: &str, session: &str| {
        hook(&d, id, json!({"hook_event_name": "SessionStart", "source": source, "session_id": session, "cwd": "/tmp"}));
    };
    let s = with_question(&d, "s");
    start(&s.id, "resume", "u1");
    start(&s.id, "compact", "u1");
    assert_eq!(list(&d, &s.id).len(), 1);
    start(&s.id, "clear", "u1");
    assert!(list(&d, &s.id).is_empty());
    // Another conversation.
    ask(&d, &s.id, "Which?");
    start(&s.id, "resume", "u2");
    assert!(list(&d, &s.id).is_empty());
    ask(&d, &s.id, "Which?");
    assert_eq!(d.ctl().request(&Request::AgentStarted { id: s.id.clone(), agent: Agent::Shell }), Response::Ok);
    assert!(list(&d, &s.id).is_empty());
    assert!(store(&d)["sessions"][0]["asked"].as_array().unwrap().is_empty());
}

/// claim: questions.kept
#[test]
fn a_restart_of_the_session_keeps_them() {
    let d = daemon(WAITS);
    let s = create(&d, "s", Agent::Claude, false, None, None);
    hook(&d, &s.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "go", "session_id": "u1"}));
    ask(&d, &s.id, "Which?");
    hook(&d, &s.id, json!({"hook_event_name": "Stop", "last_assistant_message": "Done.", "session_id": "u1"}));
    assert_eq!(session(&d, &s.id).agent_session_id.as_deref(), Some("u1"));
    let before = list(&d, &s.id);
    assert_eq!(d.ctl().request(&Request::Restart { id: s.id.clone() }), Response::Ok);
    assert_eq!(session(&d, &s.id).run, 1);
    assert_eq!(list(&d, &s.id), before);
    hook(&d, &s.id, json!({"hook_event_name": "SessionStart", "source": "resume", "session_id": "u1", "cwd": "/tmp"}));
    assert_eq!(list(&d, &s.id), before);
}

#[test]
fn questions_count_after_rlyehd_was_away() {
    let mut d = daemon(WAITS);
    let (idle, busy) = (with_question(&d, "idle"), with_question(&d, "busy"));
    ask(&d, &idle.id, "And then?");
    d.kill_rlyehd();
    let mut saved = store(&d);
    for s in saved["sessions"].as_array_mut().unwrap() {
        if s["id"] == idle.id.as_str() {
            s["asked"][0]["stage"] = "writing".into();
            s["asked"][1]["stage"] = "replied".into();
        } else {
            s["state"] = "working".into();
            s["asked"][0]["stage"] = "writing".into();
        }
    }
    std::fs::write(d.layout().store_file(), saved.to_string()).unwrap();
    d.spawn(&[]);
    assert_eq!(stages(&d, &idle.id), [(1, AskedStage::Open), (3, AskedStage::Open)]);
    assert_eq!(stages(&d, &busy.id), [(2, AskedStage::Writing)], "its turn goes on");
}

#[test]
fn marking_as_done_closes_them() {
    let d = daemon(WAITS);
    let s = with_question(&d, "s");
    let done = |done| assert_eq!(d.ctl().request(&Request::SetDone { id: s.id.clone(), done }), Response::Ok);
    done(false);
    assert_eq!(list(&d, &s.id).len(), 1);
    done(true);
    assert!(list(&d, &s.id).is_empty());
}

#[test]
fn since_when_a_session_waits() {
    let mut d = daemon(WAITS);
    let lead = lead(&d);
    let waits = |d: &Daemon| {
        let s = session(d, &lead.id);
        (s.waiting_since, s.dialog)
    };
    let q = |text: &str| json!({"question": text, "options": [{"label": "Yes"}, {"label": "No"}]});
    let dialog = |d: &Daemon| {
        let input = json!({"questions": [q("Now?"), q("Really?")]});
        hook(d, &lead.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion", "tool_input": input}));
    };
    prompt(&d, &lead.id, "go");
    assert_eq!(waits(&d), (None, 0));
    let mut sub = d.ctl();
    sub.subscribe();
    dialog(&d);
    let (since, count) = waits(&d);
    assert!(since.is_some_and(|t| t > 1_700_000_000_000));
    assert_eq!(count, 2);
    loop {
        if let Event::SessionUpdated { session } = sub.event_by(std::time::Instant::now() + T).expect("the update") {
            break assert_eq!((session.waiting_since, session.dialog), (since, 2));
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(5));
    hook(&d, &lead.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "Write"}));
    assert_eq!(waits(&d), (since, 1));
    for tool in ["AskUserQuestion", "Write"] {
        hook(&d, &lead.id, json!({"hook_event_name": "PostToolUse", "tool_name": tool}));
    }
    assert_eq!(waits(&d), (None, 0));
    dialog(&d);
    assert_eq!(d.ctl().request(&Request::InputSeen { id: lead.id.clone() }), Response::Ok);
    assert_eq!(waits(&d), (None, 0));

    // A plain-text question, too, also after a restart of the service.
    stop(&d, &lead.id, "Two ways.\n\nWhich one?");
    let (since, _) = waits(&d);
    assert!(since.is_some());
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(waits(&d), (since, 0));
    assert_eq!(dismiss(&d, &lead.id, None), Response::Ok);
    assert_eq!(waits(&d), (None, 0));
}

#[test]
fn a_question_keeps_the_message_of_its_turn() {
    let mut d = daemon(WAITS);
    let s = lead(&d);
    prompt(&d, &s.id, "go");
    ask(&d, &s.id, "Which?");
    assert_eq!(list(&d, &s.id)[0].context, None, "not written yet");
    stop(&d, &s.id, "Red is warm.\n\nBlue is calm.");
    let said = Some("Red is warm.\n\nBlue is calm.".to_string());
    assert_eq!(list(&d, &s.id)[0].context, said);
    prompt(&d, &s.id, "something else");
    stop(&d, &s.id, "Done with that.");
    assert_eq!(list(&d, &s.id)[0].context, said, "a later message is about something else");
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(list(&d, &s.id)[0].context, said);
}

#[test]
fn a_plain_question_keeps_its_whole_message() {
    let d = daemon(WAITS);
    let s = lead(&d);
    prompt(&d, &s.id, "go");
    stop(&d, &s.id, "Two ways.\n\nWhich one?");
    let q = session(&d, &s.id).question.expect("a question");
    assert_eq!((q.text.as_str(), q.context.as_deref()), ("Which one?", Some("Two ways.\n\nWhich one?")));
}
