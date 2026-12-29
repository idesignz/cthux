use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_cthux-hook");

struct Home(PathBuf);
impl Home {
    fn new() -> Home {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = PathBuf::from(format!("/tmp/cxt-hook-{:x}-{:x}-{n}", std::process::id(), nanos));
        std::fs::create_dir_all(p.join("run")).unwrap();
        Home(p)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(home: &Home, stdin: &str) -> (std::process::Output, Duration) {
    let t = Instant::now();
    let mut c = Command::new(BIN)
        .env("CTHUX_HOME", &home.0)
        .env("CTHUX_SESSION_ID", "x")
        .env_remove("CTHUX_TOLD")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    (out, t.elapsed())
}

#[test]
fn hook_exits_fast_and_silent_without_rlyehd() {
    let home = Home::new();
    let (out, took) = run(&home, "{\"a\":1}\n");
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
    assert!(took < Duration::from_millis(600), "took {took:?}");
}

#[test]
fn hook_is_silent_on_garbage_and_without_session_id() {
    let home = Home::new();
    let (out, _) = run(&home, "not json");
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    let out = Command::new(BIN).env("CTHUX_HOME", &home.0).env_remove("CTHUX_SESSION_ID").output().unwrap();
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
}

#[test]
fn hook_forwards_one_line() {
    let home = Home::new();
    let l = UnixListener::bind(home.0.join("rlyehd.sock")).unwrap();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut got = String::new();
        s.read_to_string(&mut got).unwrap();
        got
    });
    let (out, _) = run(&home, "{\"a\":1}");
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    assert_eq!(h.join().unwrap(), "{\"op\":\"hook\",\"id\":\"x\",\"payload\":{\"a\":1}}\n");
}

fn listen(home: &Home) -> std::thread::JoinHandle<String> {
    let l = UnixListener::bind(home.0.join("rlyehd.sock")).unwrap();
    l.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        // Gives up after 5 s so a missing connection fails instead of hanging.
        let t = Instant::now();
        let mut s = loop {
            match l.accept() {
                Ok((s, _)) => break s,
                Err(_) if t.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => return String::new(),
            }
        };
        s.set_nonblocking(false).unwrap();
        let mut got = String::new();
        s.read_to_string(&mut got).unwrap();
        got
    })
}

fn run_args(home: &Home, args: &[&str], stdin: Option<&str>) -> (std::process::Output, Duration) {
    run_told(home, args, stdin, None)
}

/// `run_args` with `$CTHUX_TOLD` at `told`.
fn run_told(home: &Home, args: &[&str], stdin: Option<&str>, told: Option<&str>) -> (std::process::Output, Duration) {
    let t = Instant::now();
    let mut c = Command::new(BIN)
        .args(args)
        .env("CTHUX_HOME", &home.0)
        .env("CTHUX_SESSION_ID", "x")
        .env_remove("CTHUX_TOLD")
        .envs(told.map(|t| ("CTHUX_TOLD", t)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Without `stdin`, the pipe stays open and is never written to.
    let held = c.stdin.take().unwrap();
    if let Some(data) = stdin {
        let mut w = held;
        let data = data.to_string();
        std::thread::spawn(move || {
            let _ = w.write_all(data.as_bytes());
        });
    } else {
        std::mem::forget(held);
    }
    let out = c.wait_with_output().unwrap();
    (out, t.elapsed())
}

#[test]
fn legacy_mode_sends_hook_without_agent() {
    let home = Home::new();
    let h = listen(&home);
    run_args(&home, &[], Some("{\"a\":1}"));
    let got = h.join().unwrap();
    assert!(!got.contains("agent"), "{got}");
}

#[test]
fn hook_mode_names_agent() {
    let home = Home::new();
    let h = listen(&home);
    run_args(&home, &["hook", "claude"], Some("{\"a\":1}"));
    assert!(h.join().unwrap().contains("\"agent\":\"claude\""));
}

#[test]
fn what_claude_was_told_goes_along() {
    for (args, stdin, told, want) in [
        (&["hook", "claude"][..], Some("{\"a\":1}"), Some("0 ab lead -"), "{\"a\":1,\"cthux_told\":\"0 ab lead -\"}"),
        (&[], Some("{\"a\":1}"), Some(""), "{\"a\":1,\"cthux_told\":\"\"}"),
        (&["hook", "claude"], Some("{\"a\":1}"), None, "{\"a\":1}"),
        (&["hook", "claude"], Some("[1]"), Some("x"), "[1]"),
        (&["event", "shell", "precmd"], None, Some("x"), "{\"hook_event_name\":\"precmd\"}"),
    ] {
        let home = Home::new();
        let h = listen(&home);
        run_told(&home, args, stdin, told);
        let got = h.join().unwrap();
        assert!(got.contains(&format!("\"payload\":{want}")), "{args:?} {told:?}: {got}");
    }
}

#[test]
fn event_mode_builds_payload_without_stdin() {
    let home = Home::new();
    let h = listen(&home);
    let (out, took) = run_args(&home, &["event", "shell", "precmd", "/a b"], None);
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    assert!(took < Duration::from_millis(1000), "took {took:?}");
    let v: serde_json::Value = serde_json::from_str(h.join().unwrap().trim()).unwrap();
    assert_eq!(v["agent"], "shell");
    assert_eq!(v["payload"], serde_json::json!({"hook_event_name": "precmd", "cwd": "/a b"}));
}

#[test]
fn event_mode_without_cwd_has_no_cwd_key() {
    let home = Home::new();
    let h = listen(&home);
    run_args(&home, &["event", "shell", "preexec"], None);
    let v: serde_json::Value = serde_json::from_str(h.join().unwrap().trim()).unwrap();
    assert_eq!(v["payload"], serde_json::json!({"hook_event_name": "preexec"}));
}

#[test]
fn started_mode_sends_agent_started() {
    let home = Home::new();
    let h = listen(&home);
    run_args(&home, &["started", "claude"], None);
    assert_eq!(h.join().unwrap(), "{\"op\":\"agent_started\",\"id\":\"x\",\"agent\":\"claude\"}\n");
}

#[test]
fn large_payload_is_trimmed_not_dropped() {
    let home = Home::new();
    let h = listen(&home);
    let patch: Vec<i32> = (0..100_000).collect(); // ~ 600 KiB serialized
    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_input": {"to": "main"},
        "tool_response": {"content": "x".repeat(3 * 1024 * 1024), "structuredPatch": patch},
    });
    let (out, _) = run_args(&home, &["hook", "claude"], Some(&payload.to_string()));
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    let got = h.join().unwrap();
    assert!(got.len() < 1024 * 1024, "{} bytes", got.len());
    let v: serde_json::Value = serde_json::from_str(got.trim()).unwrap();
    assert_eq!(v["payload"]["hook_event_name"], "PostToolUse");
    assert_eq!(v["payload"]["tool_input"]["to"], "main");
    assert!(v["payload"]["tool_response"]["content"].as_str().unwrap().ends_with('…'));
}

#[test]
fn event_mode_is_fast_without_rlyehd() {
    let home = Home::new();
    // Best of three: the other tests run in parallel and may starve one spawn.
    let best = (0..3)
        .map(|_| {
            let (out, took) = run_args(&home, &["event", "shell", "precmd", "/tmp"], None);
            assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
            took
        })
        .min()
        .unwrap();
    assert!(best < Duration::from_millis(150), "took {best:?}");
}

#[test]
fn bad_args_exit_0_silently() {
    let home = Home::new();
    for args in [
        &["hook", "nope"][..],
        &["hook"],
        &["hook", "claude", "extra"],
        &["event", "shell"],
        &["event", "bad", "precmd"],
        &["started"],
        &["started", "claude", "x"],
        &["bogus"],
    ] {
        let (out, took) = run_args(&home, args, Some("{}"));
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(), "{args:?}");
        assert!(took < Duration::from_millis(500), "{args:?} took {took:?}");
    }
}

/// Runs `ask` with `args` against an rlyehd that answers `answer` (none: it
/// isn't there); its output, and the request it got.
fn ask(args: &[&str], answer: Option<&str>) -> (std::process::Output, Option<String>) {
    use std::io::{BufRead, BufReader};
    let home = Home::new();
    let served = answer.map(|answer| {
        let l = UnixListener::bind(home.0.join("rlyehd.sock")).unwrap();
        l.set_nonblocking(true).unwrap();
        let answer = answer.to_string();
        std::thread::spawn(move || {
            let t = Instant::now();
            let mut s = loop {
                match l.accept() {
                    Ok((s, _)) => break s,
                    Err(_) if t.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(5)),
                    Err(_) => return String::new(),
                }
            };
            s.set_nonblocking(false).unwrap();
            let mut line = String::new();
            BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
            writeln!(s, "{answer}").unwrap();
            line
        })
    });
    let out = Command::new(BIN).arg("ask").args(args).env("CTHUX_HOME", &home.0).env("CTHUX_SESSION_ID", "x").output().unwrap();
    (out, served.map(|h| h.join().unwrap()))
}

fn said(out: &std::process::Output) -> (i32, String, String) {
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
    (out.status.code().unwrap(), text(&out.stdout), text(&out.stderr))
}

const OK: &str = r#"{"type":"ok"}"#;

#[test]
fn ask_sends_the_request_and_says_that_it_was_done() {
    for (args, request, line) in [
        (&["done", "kid"][..], r#"{"op":"mark_child","by":"x","name":"kid","done":true}"#, "kid is marked as done."),
        (&["done", "--off", "kid"], r#"{"op":"mark_child","by":"x","name":"kid","done":false}"#, "kid isn't marked as done any more."),
        (&["close", "kid"], r#"{"op":"close_child","by":"x","name":"kid"}"#, "kid is closed."),
    ] {
        let (out, got) = ask(args, Some(OK));
        assert_eq!(got.unwrap(), format!("{request}\n"));
        assert_eq!(said(&out), (0, format!("{line}\n"), String::new()));
    }
}

#[test]
fn ask_says_why_it_was_refused() {
    for args in [&["close", "kid"][..], &["ask", "Which?"], &["answered", "1"], &["questions"]] {
        let (out, _) = ask(args, Some(r#"{"type":"error","code":"bad_request","message":"kid is working.","suggestion":null}"#));
        assert_eq!(said(&out), (1, String::new(), "cthux: kid is working.\n".into()), "{args:?}");
    }
}

#[test]
fn ask_without_rlyehd_or_session() {
    let (out, _) = ask(&["close", "kid"], None);
    assert_eq!(said(&out), (1, String::new(), "cthux: The service of cthux doesn't answer.\n".into()));
    let out = Command::new(BIN).args(["ask", "close", "kid"]).env_remove("CTHUX_SESSION_ID").output().unwrap();
    assert_eq!(said(&out), (1, String::new(), "cthux: This works only in a session of cthux.\n".into()));
}

/// `Response::Asked` with these as (number, the session it is about, text).
fn asked(number: Option<u64>, open: &[(u64, Option<&str>, &str)]) -> String {
    let open: Vec<_> = open
        .iter()
        .map(|&(number, about, text)| {
            serde_json::json!({"number": number, "text": text, "about": about.map(|_| "id"), "about_name": about, "at": 0, "stage": "open"})
        })
        .collect();
    serde_json::json!({"type": "asked", "number": number, "open": open}).to_string()
}

#[test]
fn ask_registers_closes_and_lists_questions() {
    let new = (3, None, "Which?");
    let merge = (1, None, "Merge #125 first?");
    let theirs = (2, Some("gh-131"), "Merge #125 first?");
    let both = "  1 Merge #125 first?\n  2 (gh-131) Merge #125 first?\n";
    for (args, request, answer, output) in [
        (&["ask", "Which?"][..], r#"{"op":"ask_user","by":"x","text":"Which?"}"#, asked(Some(3), &[new]), "Question 3 is registered.\n".to_string()),
        (&["ask", "Which?"], r#"{"op":"ask_user","by":"x","text":"Which?"}"#, asked(Some(3), &[merge, theirs, new]), format!("Question 3 is registered.\n{both}")),
        (
            &["ask", "--for", "gh-131", "Which?"],
            r#"{"op":"ask_user","by":"x","text":"Which?","about":"gh-131"}"#,
            asked(Some(3), &[(3, Some("gh-131"), "Which?")]),
            "Question 3 is registered, about gh-131.\n".into(),
        ),
        (
            &["ask", "--for", "gh-131", "--anyway", "Which?"],
            r#"{"op":"ask_user","by":"x","text":"Which?","about":"gh-131","anyway":true}"#,
            asked(Some(3), &[theirs, (3, Some("gh-131"), "Which?")]),
            "Question 3 is registered, about gh-131.\n  2 (gh-131) Merge #125 first?\n".into(),
        ),
        (
            &["ready", "The list", "Open it", "Press ✓"],
            r#"{"op":"ask_user","by":"x","text":"The list","steps":["Open it","Press ✓"]}"#,
            asked(Some(3), &[merge]),
            "Ready to try: 3 is registered.\n  1 Merge #125 first?\n".into(),
        ),
        (&["answered", "1", "2"], r#"{"op":"close_asked","by":"x","numbers":[1,2]}"#, asked(None, &[]), "Closed.\n".into()),
        (&["answered", "3"], r#"{"op":"close_asked","by":"x","numbers":[3]}"#, asked(None, &[merge, theirs]), format!("Closed.\n{both}")),
        (&["questions"], r#"{"op":"list_asked","by":"x"}"#, asked(None, &[merge, theirs]), both.into()),
        (&["questions"], r#"{"op":"list_asked","by":"x"}"#, asked(None, &[]), "No open questions.\n".into()),
    ] {
        let (out, got) = ask(args, Some(&answer));
        assert_eq!(got.unwrap(), format!("{request}\n"));
        assert_eq!(said(&out), (0, output, String::new()), "{args:?}");
    }
}

#[test]
fn ask_usage() {
    for args in [
        &[][..],
        &["close"],
        &["close", "a", "b"],
        &["done", "--of", "a"],
        &["done", "--off"],
        &["open", "a"],
        &["ask"],
        &["ask", "Which", "one?"],
        &["ask", "--help"],
        &["ask", "--anyway", "Which?"],
        &["ask", "--for", "kid"],
        &["ask", "--for", "", "Which?"],
        &["ask", "--for", "--anyway", "Which?"],
        &["ask", "--for", "kid", "--anyway"],
        &["ask", "--for", "kid", "-x"],
        &["ask", "--for", "kid", "Which", "one?"],
        &["ready"],
        &["ready", "The list"],
        &["ready", "--help", "x"],
        &["answered"],
        &["answered", "one"],
        &["answered", "1", "-2"],
        &["questions", "1"],
    ] {
        let (out, _) = ask(args, None);
        let usage = concat!(
            "Usage:\n",
            "  cthux done NAME\n",
            "  cthux done --off NAME\n",
            "  cthux close NAME\n",
            "  cthux ask \"QUESTION\"\n",
            "  cthux ask --for NAME [--anyway] \"QUESTION\"\n",
            "  cthux ready \"WHAT\" \"STEP\"…\n",
            "  cthux answered NUMBER…\n",
            "  cthux questions\n",
        );
        assert_eq!(said(&out), (2, String::new(), usage.into()), "{args:?}");
    }
}

/// Runs `hook claude` against a service that answers each connection's line
/// with what `answer` makes of it; `None`: it hangs up. The output, the
/// requests, and how long it took.
fn held(stdin: &str, answer: impl Fn(&serde_json::Value) -> Option<String> + Send + 'static) -> (std::process::Output, Vec<serde_json::Value>, Duration) {
    let home = Home::new();
    let l = UnixListener::bind(home.0.join("rlyehd.sock")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(&s), &mut line).unwrap();
            let req: serde_json::Value = serde_json::from_str(&line).unwrap();
            let answer = answer(&req);
            tx.send(req).unwrap();
            if let Some(a) = answer {
                let _ = s.write_all(format!("{a}\n").as_bytes());
            }
        }
    });
    let (out, took) = run_args(&home, &["hook", "claude"], Some(stdin));
    // The plain report is sent without waiting for an answer.
    let first = rx.recv_timeout(Duration::from_secs(2)).ok();
    let rest = std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(200)).ok());
    (out, first.into_iter().chain(rest).collect(), took)
}

fn permission(input: serde_json::Value) -> String {
    serde_json::json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": input}).to_string()
}

fn silent(out: &std::process::Output) {
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
}

#[test]
fn a_permission_request_waits_and_prints_the_decision() {
    let (out, reqs, took) = held(&permission(serde_json::json!({"command": "ls"})), |_| {
        // Longer than any other report may take.
        std::thread::sleep(Duration::from_secs(1));
        Some(r#"{"type":"dialog_output","output":"{\"yes\":1}"}"#.into())
    });
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "{\"yes\":1}\n");
    assert!(took >= Duration::from_secs(1));
    assert_eq!(reqs.len(), 1);
    assert_eq!((&reqs[0]["op"], &reqs[0]["id"], &reqs[0]["agent"]), (&"hold_dialog".into(), &"x".into(), &"claude".into()));
    assert_eq!(reqs[0]["payload"]["tool_input"]["command"], "ls");
    assert!(reqs[0]["payload"].get("cthux_cut").is_none());
}

#[test]
fn it_prints_nothing_without_a_decision() {
    let ask = permission(serde_json::json!({"command": "ls"}));
    silent(&held(&ask, |_| Some(r#"{"type":"dialog_output","output":null}"#.into())).0);
    silent(&held(&ask, |_| None).0);
    silent(&held(&ask, |_| Some("not json".into())).0);
    let (out, took) = run_args(&Home::new(), &["hook", "claude"], Some(&ask));
    silent(&out);
    assert!(took < Duration::from_millis(600), "took {took:?}");
}

#[test]
fn an_older_service_gets_the_plain_report() {
    let (out, reqs, _) = held(&permission(serde_json::json!({"command": "ls"})), |r| {
        (r["op"] == "hold_dialog").then(|| r#"{"type":"error","code":"bad_request","message":"bad request: unknown variant `hold_dialog`","suggestion":null}"#.into())
    });
    silent(&out);
    assert_eq!(reqs.iter().map(|r| r["op"].as_str().unwrap()).collect::<Vec<_>>(), ["hold_dialog", "hook"]);
    assert_eq!(reqs[0]["payload"], reqs[1]["payload"]);
}

#[test]
fn a_big_input_goes_whole_and_a_huge_one_is_marked() {
    let none = |_: &serde_json::Value| Some(r#"{"type":"dialog_output","output":null}"#.to_string());
    let sent = |len: usize| held(&permission(serde_json::json!({"command": "x".repeat(len)})), none).1.remove(0)["payload"].clone();
    let big = sent(600 * 1024);
    assert_eq!((big["tool_input"]["command"].as_str().unwrap().len(), big.get("cthux_cut")), (600 * 1024, None));
    let huge = sent(1100 * 1024);
    assert!(huge["tool_input"]["command"].as_str().unwrap().len() < 20 * 1024);
    assert_eq!(huge["cthux_cut"], true);
}

#[test]
fn both_reports_of_one_call_have_the_same_mark() {
    let mark = |event: &str, tool: &str, input: serde_json::Value| {
        let payload = serde_json::json!({"hook_event_name": event, "tool_name": tool, "tool_input": input}).to_string();
        held(&payload, |r| (r["op"] == "hold_dialog").then(|| r#"{"type":"dialog_output","output":null}"#.into())).1.remove(0)["payload"]["cthux_input"].clone()
    };
    // Longer than what a plain report keeps of a string.
    let long = |end: &str| serde_json::json!({"command": format!("{}{end}", "x".repeat(20_000))});
    let one = mark("PermissionRequest", "Bash", long("a"));
    assert!(one.is_string());
    assert_eq!(one, mark("PostToolUse", "Bash", long("a")));
    assert_eq!(one, mark("PostToolUseFailure", "Bash", long("a")));
    assert_ne!(one, mark("PostToolUse", "Bash", long("b")));
    let questions = serde_json::json!([{"question": "Which?"}]);
    assert_eq!(
        mark("PermissionRequest", "AskUserQuestion", serde_json::json!({"questions": questions})),
        mark("PostToolUse", "AskUserQuestion", serde_json::json!({"questions": questions, "answers": {"Which?": "Red"}}))
    );
    assert!(mark("Stop", "Bash", long("a")).is_null());
}
