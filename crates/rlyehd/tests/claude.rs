//! Claude adapter tests: hook -> state mapping, generated settings, the
//! launch script, and hooks through a real `rlyehd`.

mod common;

use common::CLAUDE_HELP;
use cthux_proto::*;
use rlyehd::agent::claude::{hook_command, settings_file, ClaudeAdapter, HOOK_EVENTS};
use rlyehd::messages::Seen;
use rlyehd::agent::{input_seen_outcome, AgentAdapter, HookOutcome, LaunchCtx};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const T: Duration = Duration::from_secs(10);

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooks").join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn hook(current: SessionState, payload: &Value) -> HookOutcome {
    ClaudeAdapter.on_hook(current, payload)
}

fn state_of(o: HookOutcome) -> Option<SessionState> {
    o.state
}

/// A real fixture's common fields, with the event replaced.
fn synthetic(event: &str) -> Value {
    let mut v = fixture("Stop");
    let o = v.as_object_mut().unwrap();
    for k in ["last_assistant_message", "stop_hook_active", "background_tasks", "session_crons"] {
        o.remove(k);
    }
    o.insert("hook_event_name".into(), event.into());
    v
}

#[test]
fn hook_states_from_fixtures() {
    use SessionState::*;
    let cases = [
        ("SessionStart", Some(Idle)),
        ("UserPromptSubmit", Some(Working)),
        ("PostToolUse", Some(Working)),
        ("PermissionRequest", Some(NeedsYou)),
        ("Notification-permission_prompt", Some(NeedsYou)),
        ("Notification-idle_prompt", Some(Idle)),
        ("Stop", Some(Idle)),
        ("PreToolUse", None),
        ("SessionEnd", None),
        ("CwdChanged", None),
    ];
    for (name, want) in cases {
        let f = fixture(name);
        // Start from a state that differs from every target.
        let out = hook(Unknown, &f);
        assert_eq!(out.state, want, "{name}");
        if name == "SessionStart" {
            assert_eq!(out.agent_session_id.as_deref(), f["session_id"].as_str());
        } else {
            assert_eq!(out.agent_session_id, None, "{name}");
        }
    }
}

#[test]
fn other_notification_types_leave_state_unchanged() {
    let mut f = fixture("Notification-idle_prompt");
    f["notification_type"] = "auth_success".into();
    assert_eq!(hook(SessionState::Working, &f), HookOutcome::default());
    f.as_object_mut().unwrap().remove("notification_type");
    assert_eq!(hook(SessionState::Working, &f), HookOutcome::default());
}

#[test]
fn asking_until_the_turn_is_over() {
    let started = |source: &str| {
        let mut f = fixture("SessionStart");
        f["source"] = source.into();
        f
    };
    let cases = [
        (fixture("PermissionRequest"), Some(true)),
        (fixture("PermissionRequest-AskUserQuestion"), Some(true)),
        (synthetic("Elicitation"), Some(true)),
        (fixture("Stop"), Some(false)),
        (synthetic("StopFailure"), Some(false)),
        (fixture("UserPromptSubmit"), Some(false)),
        (fixture("UserPromptSubmit-cross-session"), Some(false)),
        (fixture("UserPromptSubmit-task-notification"), Some(false)),
        (started("startup"), Some(false)),
        (started("resume"), Some(false)),
        (started("clear"), None),
        (started("compact"), None),
        // Another tool may finish while the dialog is open.
        (fixture("PostToolUse"), None),
        (fixture("PostToolUse-SendMessage"), None),
        (fixture("Notification-idle_prompt"), None),
        (fixture("Notification-permission_prompt"), None),
        (fixture("CwdChanged"), None),
    ];
    for (payload, want) in cases {
        for current in [SessionState::Idle, SessionState::Working, SessionState::NeedsYou] {
            let event = &payload["hook_event_name"];
            assert_eq!(hook(current, &payload).asking, want, "{event} from {current:?}");
        }
    }
    assert_eq!(input_seen_outcome(SessionState::NeedsYou).asking, None);
}

/// `Some(Some(line))`: a question opened; `Some(None)`: closed; `None`: as it was.
fn question(payload: &Value) -> Option<Option<String>> {
    hook(SessionState::Working, payload).question.map(|q| q.map(|q| q.line))
}

#[test]
fn a_stop_opens_the_question_in_its_text() {
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!("Two ways.\n\n\u{1b}[1mWhich\u{1b}[0m one?\n\nOr say so.");
    assert_eq!(question(&f), Some(Some("Which one?".into())));
    assert_eq!(hook(SessionState::Working, &f).state, Some(SessionState::Idle));
    // Without one, an older question stays: another session may have started the turn.
    f["last_assistant_message"] = json!("Done.");
    assert_eq!(question(&f), None);
    f.as_object_mut().unwrap().remove("last_assistant_message");
    assert_eq!(question(&f), None);
}

#[test]
fn what_closes_a_plain_question() {
    let mut p = fixture("UserPromptSubmit");
    assert_eq!(question(&p), Some(None));
    // Nothing but an image.
    p["prompt"] = json!("");
    assert_eq!(question(&p), Some(None));
    for name in ["UserPromptSubmit-cross-session", "UserPromptSubmit-task-notification", "PostToolUse", "PermissionRequest", "Notification-idle_prompt", "CwdChanged"] {
        assert_eq!(question(&fixture(name)), None, "{name}");
    }
    // A message without its sender's name is still no prompt of the user's.
    assert_eq!(question(&cross("<cross-session-message from=\"u\">\nhi\n</cross-session-message>")), None);
    assert_eq!(question(&synthetic("StopFailure")), None);
    for (source, want) in [("startup", Some(None)), ("clear", Some(None)), ("resume", None), ("compact", None)] {
        let mut f = fixture("SessionStart");
        f["source"] = source.into();
        assert_eq!(question(&f), want, "{source}");
    }
}

#[test]
fn a_stop_with_background_agents_may_still_ask() {
    let real = fixture("Stop-background_tasks");
    let with = |tasks: Option<Value>| {
        let mut f = real.clone();
        match tasks {
            Some(t) => f["background_tasks"] = t,
            None => {
                f.as_object_mut().unwrap().remove("background_tasks");
            }
        }
        f
    };
    let tasks = real["background_tasks"].as_array().unwrap().clone();
    let (shell, subagent) = (tasks[0].clone(), tasks[1].clone());
    assert_eq!((shell["type"].as_str(), subagent["type"].as_str()), (Some("shell"), Some("subagent")));
    let mut unknown = subagent.clone();
    unknown.as_object_mut().unwrap().remove("type");
    for current in [SessionState::Idle, SessionState::Working, SessionState::NeedsYou] {
        let asking = |f: &Value| hook(current, f).asking;
        // A background agent's permission dialog may still be open: unknown.
        assert_eq!(asking(&real), None, "as it is, from {current:?}");
        assert_eq!(asking(&with(Some(Value::Array(vec![subagent.clone()])))), None);
        assert_eq!(asking(&with(Some(Value::Array(vec![unknown.clone()])))), None, "no type");
        // A shell can't open a dialog.
        assert_eq!(asking(&with(Some(Value::Array(vec![shell.clone()])))), Some(false), "only a shell");
        assert_eq!(asking(&with(Some(Value::Array(vec![])))), Some(false), "empty");
        assert_eq!(asking(&with(None)), Some(false), "missing");
    }
}

#[test]
fn stop_failure_is_idle_synthetic() {
    assert_eq!(state_of(hook(SessionState::Working, &synthetic("StopFailure"))), Some(SessionState::Idle));
}

#[test]
fn elicitation_needs_you_synthetic() {
    assert_eq!(state_of(hook(SessionState::Working, &synthetic("Elicitation"))), Some(SessionState::NeedsYou));
}

#[test]
fn unexpected_payloads_never_panic_and_change_nothing() {
    for p in [json!(null), json!(7), json!("x"), json!([1]), json!({}), json!({"hook_event_name": 5}), json!({"hook_event_name": "Nope"})] {
        assert_eq!(hook(SessionState::Working, &p), HookOutcome::default(), "{p}");
    }
    // Nor do payloads of the right event with the wrong shapes.
    for ev in ["UserPromptSubmit", "Stop", "PermissionRequest", "Elicitation"] {
        for field in [json!(null), json!(5), json!([1]), json!({"a": 1})] {
            let p = json!({"hook_event_name": ev, "prompt": field, "last_assistant_message": field, "tool_name": field, "tool_input": field, "message": field});
            let o = hook(SessionState::Working, &p);
            assert_eq!((o.prompt, o.report), (None, None), "{ev} {field}");
            if ev == "PermissionRequest" || ev == "Elicitation" {
                let q = o.questions.unwrap_or_default();
                assert!(q.len() <= 1, "{ev} {field}");
            }
        }
    }
    // SessionStart without a session id still goes Idle.
    let out = hook(SessionState::Unknown, &json!({"hook_event_name": "SessionStart"}));
    assert_eq!(out, HookOutcome { state: Some(SessionState::Idle), ..HookOutcome::default() });
}

#[test]
fn realistic_sequence() {
    let mut state = SessionState::Unknown;
    let mut seen = vec![];
    for ev in ["SessionStart", "UserPromptSubmit", "PermissionRequest", "PostToolUse", "Stop"] {
        if let Some(s) = hook(state, &fixture(ev)).state {
            state = s;
        }
        seen.push(state);
    }
    use SessionState::*;
    assert_eq!(seen, [Idle, Working, NeedsYou, Working, Idle]);
}

#[test]
fn input_seen_clears_needs_you() {
    assert_eq!(input_seen_outcome(SessionState::NeedsYou).state, Some(SessionState::Working));
    for s in [SessionState::Idle, SessionState::Working, SessionState::Unknown] {
        assert_eq!(input_seen_outcome(s), HookOutcome::default(), "{s:?}");
    }
}

#[test]
fn late_permission_notification_after_approval_keeps_working() {
    let mut state = SessionState::Unknown;
    for ev in ["SessionStart", "UserPromptSubmit", "PermissionRequest", "PostToolUse", "Notification-permission_prompt"] {
        if let Some(s) = hook(state, &fixture(ev)).state {
            state = s;
        }
    }
    assert_eq!(state, SessionState::Working);
}

#[test]
fn idle_prompt_recovers_from_interrupted_turn() {
    // Esc interrupts a turn without a Stop hook; Claude's idle_prompt
    // notification is then the only sign that it is waiting again.
    let mut state = SessionState::Unknown;
    for ev in ["SessionStart", "UserPromptSubmit", "Notification-idle_prompt"] {
        if let Some(s) = hook(state, &fixture(ev)).state {
            state = s;
        }
    }
    assert_eq!(state, SessionState::Idle);
    for from in [SessionState::Working, SessionState::Idle, SessionState::Unknown] {
        assert_eq!(state_of(hook(from, &fixture("Notification-idle_prompt"))), Some(SessionState::Idle), "{from:?}");
    }
}

#[test]
fn idle_prompt_never_clears_needs_you() {
    // A permission prompt left unanswered for a minute also fires
    // idle_prompt: the session still needs you until you answer.
    let mut state = SessionState::Unknown;
    for ev in ["SessionStart", "UserPromptSubmit", "PermissionRequest", "Notification-idle_prompt"] {
        if let Some(s) = hook(state, &fixture(ev)).state {
            state = s;
        }
    }
    assert_eq!(state, SessionState::NeedsYou);
    assert_eq!(hook(SessionState::NeedsYou, &fixture("Notification-idle_prompt")), HookOutcome::default());
}

#[test]
fn session_start_compact_mid_turn_keeps_working() {
    let mut f = fixture("SessionStart");
    f["source"] = "compact".into();
    let out = hook(SessionState::Working, &f);
    assert_eq!(out.state, None);
    assert_eq!(out.agent_session_id.as_deref(), f["session_id"].as_str());
}

#[test]
fn cwd_changed_reports_new_cwd() {
    let f = fixture("CwdChanged");
    let out = hook(SessionState::Working, &f);
    assert_eq!(out, HookOutcome { cwd: Some(PathBuf::from(f["new_cwd"].as_str().unwrap())), ..HookOutcome::default() });
}

#[test]
fn session_start_startup_clears_needs_you() {
    for source in ["startup", "resume"] {
        let mut f = fixture("SessionStart");
        f["source"] = source.into();
        for from in [SessionState::NeedsYou, SessionState::Working, SessionState::Unknown] {
            assert_eq!(state_of(hook(from, &f)), Some(SessionState::Idle), "{source} from {from:?}");
        }
    }
    let mut f = fixture("SessionStart");
    f["source"] = "compact".into();
    assert_eq!(state_of(hook(SessionState::NeedsYou, &f)), None);
    assert_eq!(state_of(hook(SessionState::Working, &f)), None);
    assert_eq!(state_of(hook(SessionState::Unknown, &f)), Some(SessionState::Idle));
}

#[test]
fn activity_lines() {
    let out = hook(SessionState::Idle, &fixture("PostToolUse"));
    assert_eq!(out.activity.as_deref(), Some("Write x.txt"));
    let out = hook(SessionState::Working, &fixture("PermissionRequest"));
    assert_eq!(out.activity.as_deref(), Some("wants to use Write"));
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!(format!("{}\nsecond\nthird", "a".repeat(300)));
    let a = hook(SessionState::Working, &f).activity.unwrap();
    assert!(!a.contains('\n') && a.chars().count() <= 120 && a.ends_with('…'), "{a}");
    f["last_assistant_message"] = json!("Done.\nMore.");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("Done."));
    // command and pattern targets; no target at all
    let mut p = fixture("PostToolUse");
    p["tool_name"] = "Bash".into();
    p["tool_input"] = json!({"command": "ls -la\nrm x"});
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Bash ls -la"));
    p["tool_input"] = json!({"pattern": "foo.*"});
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Bash foo.*"));
    p["tool_input"] = json!({});
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Bash"));
}

/// The activity line of a Bash call with this command.
fn bash_activity(command: &str) -> String {
    let mut p = fixture("PostToolUse");
    p["tool_name"] = "Bash".into();
    p["tool_input"] = json!({ "command": command });
    hook(SessionState::Working, &p).activity.unwrap()
}

#[test]
fn bash_commands_shown_without_secrets() {
    let a = bash_activity("export ANTHROPIC_API_KEY=sk-ant-api03-abcdef1234567890XYZ && run");
    assert_eq!(a, "Bash export ANTHROPIC_API_KEY=… && run");
    let a = bash_activity(r#"curl -H "Authorization: Bearer abcDEF1234567890ghiJKL" https://x.test"#);
    assert!(!a.contains("abcDEF1234567890ghiJKL") && a.contains('…'), "{a}");
    assert_eq!(a, r#"Bash curl -H "Authorization: Bearer … https://x.test"#);
    // Ordinary commands stay as they are.
    assert_eq!(bash_activity("cargo test -p rlyehd"), "Bash cargo test -p rlyehd");
    assert_eq!(bash_activity("git log --oneline -5"), "Bash git log --oneline -5");
    // Every assignment, quoted values to their closing quote; long tokens of
    // letters and digits (hex, base64), but not long words or numbers.
    assert_eq!(bash_activity("A=1 B=two cmd"), "Bash A=… B=… cmd");
    assert_eq!(bash_activity(r#"PASS="correct horse battery" login now"#), "Bash PASS=… login now");
    assert_eq!(bash_activity("git show 3f9a1c0e5b7d2a4f6e8c1b3d5f7a9c0e2b4d6f8a"), "Bash git show …");
    assert_eq!(bash_activity("echo dGhpcyBpcyBzZWNyZXQgdG9rZW4x="), "Bash echo …");
    assert_eq!(bash_activity("echo internationalization 12345678901234567890"), "Bash echo internationalization 12345678901234567890");
    assert_eq!(bash_activity("ls --color=auto"), "Bash ls --color=auto");
}

#[test]
fn bash_commands_hide_credentials_in_urls_flags_and_auth_headers() {
    // URL userinfo.
    assert_eq!(bash_activity("git clone https://bob:hunter2@x.test/repo"), "Bash git clone https://…@x.test/repo");
    assert_eq!(bash_activity("psql postgres://admin:s3cret@db.internal/app"), "Bash psql postgres://…@db.internal/app");
    // --*pass*/*token*/*secret*/*key*=value, any case, quoted to its close.
    assert_eq!(bash_activity("login --password=hunter2 now"), "Bash login --password=… now");
    assert_eq!(bash_activity("x --auth-token=abc --API-KEY=k1 --client-secret='a b c' y"), "Bash x --auth-token=… --API-KEY=… --client-secret=… y");
    // The value after such a flag; -p<value>, but not -p <name>.
    assert_eq!(bash_activity("login --password hunter2 now"), "Bash login --password … now");
    assert_eq!(bash_activity(r#"x --token abc --secret "a b" --api-key k y"#), "Bash x --token … --secret … --api-key … y");
    assert_eq!(bash_activity("mysql -uroot -phunter2 shop"), "Bash mysql -uroot -p… shop");
    assert_eq!(bash_activity("mysql -pS3cret! shop"), "Bash mysql -p… shop");
    assert_eq!(bash_activity("cargo test -p rlyehd"), "Bash cargo test -p rlyehd");
    assert_eq!(bash_activity("find . -path ./x -prune -o -print"), "Bash find . -path ./x -prune -o -print");
    // The word after Bearer, Basic or token, any case.
    assert_eq!(bash_activity(r#"curl -H "Authorization: token ghp_abc" x.test"#), r#"Bash curl -H "Authorization: token … x.test"#);
    assert_eq!(bash_activity("curl -H 'Authorization: Basic dXNlcjpwYXNz' x.test"), "Bash curl -H 'Authorization: Basic … x.test");
    assert_eq!(bash_activity("echo BEARER abc def"), "Bash echo BEARER … def");
    // A quote before NAME=.
    assert_eq!(bash_activity(r#"docker run -e "PASS=hunter2" img"#), r#"Bash docker run -e "PASS=…" img"#);
    assert_eq!(bash_activity("docker run -e 'PASS=correct horse' img"), "Bash docker run -e 'PASS=…' img");
}

#[test]
fn every_activity_line_is_masked() {
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!("Set it with export KEY=abc123 and retry.\nmore");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("Set it with export KEY=… and retry."));
    f["last_assistant_message"] = json!("Cloned https://bob:hunter2@x.test/repo with --token abc.");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("Cloned https://…@x.test/repo with --token …"));
    let mut p = fixture("PostToolUse");
    p["tool_name"] = "Grep".into();
    p["tool_input"] = json!({ "pattern": "API_KEY=sk-live" });
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Grep API_KEY=…"));
}

#[test]
fn activity_lines_carry_no_control_or_direction_marks() {
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!("\u{1b}[31mred\u{1b}[0m and \u{202e}evil\u{202c} text\u{7}");
    let a = hook(SessionState::Working, &f).activity.unwrap();
    assert!(!a.contains('\u{1b}') && !a.contains('\u{202e}') && !a.chars().any(char::is_control), "{a:?}");
    assert_eq!(a, "red and evil text");
    // Zero-width and isolate marks go too, and the spaces they leave
    // collapse; a tab is a space.
    f["last_assistant_message"] = json!("a \u{200b} b\u{2066}c\u{2069}\td\u{feff}\u{61c}");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("a bc d"));
    // A line of nothing but marks counts as empty.
    f["last_assistant_message"] = json!("\u{200f}\u{1b}\nnext");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("next"));
    // In a tool's target too (a file name).
    let mut p = fixture("PostToolUse");
    p["tool_input"] = json!({ "file_path": "/w/x\u{202e}txt.exe" });
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Write xtxt.exe"));
}

#[test]
fn claude_startup_deadline_is_5s() {
    std::env::remove_var("CTHUX_STARTUP_DEADLINE_MS");
    assert_eq!(ClaudeAdapter.startup_deadline(), Some((Duration::from_secs(5), SessionState::NeedsYou)));
}

fn ctx(dir: &Path) -> LaunchCtx {
    let session_dir = dir.join("sessions/ab12cd34");
    std::fs::create_dir_all(&session_dir).unwrap();
    LaunchCtx {
        id: "ab12cd34".into(),
        name: "probe-1".into(),
        cwd: "/tmp".into(),
        session_dir,
        bin_dir: dir.join("bin"),
        shell: "/bin/zsh".into(),
        prompt: None,
    }
}

#[test]
fn settings_file_has_ten_events() {
    assert_eq!(HOOK_EVENTS.len(), 10);
    assert!(HOOK_EVENTS.contains(&"CwdChanged"));
}

#[test]
fn launch_runs_the_launch_script_and_writes_no_session_file() {
    let home = Home::new();
    let c = ctx(&home.0);
    let spec = ClaudeAdapter.launch(&c).unwrap();
    assert_eq!(spec.program, PathBuf::from("/bin/zsh"));
    assert_eq!(spec.args, ["-l", "-i", "-c", ". \"$CTHUX_LAUNCH\""]);
    assert_eq!(
        spec.env,
        vec![
            ("CTHUX_SHELL".to_string(), "/bin/zsh".to_string()),
            ("CTHUX_LAUNCH".to_string(), c.bin_dir.join("launch-claude.zsh").display().to_string()),
        ]
    );
    assert_eq!(std::fs::read_dir(&c.session_dir).unwrap().count(), 0, "settings are shared now");
}

#[test]
fn settings_file_is_shared_and_quoted() {
    let home = Home::new();
    // A space and a quote in the path: the command still names one file.
    let bin = home.0.join("my bin's");
    let argv = home.0.join("argv");
    let hook_src = home.0.join("hook-stub");
    write_exec(&hook_src, &format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}'\n", argv.display()));
    std::env::set_var("CTHUX_HOOK_BIN", &hook_src);
    std::fs::create_dir_all(&bin).unwrap();
    rlyehd::agent::claude::install(&bin).unwrap();
    let want = hook_command(&bin);
    assert_eq!(want, format!("'{}/my bin'\\''s/cthux-hook' hook claude", home.0.display()));
    assert_eq!(settings_file(&bin), bin.join("claude-settings.json"));
    let v: Value = serde_json::from_slice(&std::fs::read(settings_file(&bin)).unwrap()).unwrap();
    for ev in ["SessionStart", "UserPromptSubmit", "PostToolUse", "PermissionRequest", "Elicitation", "Notification", "Stop", "StopFailure", "CwdChanged"] {
        assert!(HOOK_EVENTS.contains(&ev), "{ev} missing from HOOK_EVENTS");
        let entries = v["hooks"][ev].as_array().unwrap_or_else(|| panic!("no entry for {ev}"));
        assert_eq!(entries.len(), 1, "{ev}");
        let hooks = entries[0]["hooks"].as_array().unwrap();
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0]["type"], "command");
        assert_eq!(hooks[0]["command"], want.as_str(), "{ev}");
    }
    assert_eq!(v["hooks"].as_object().unwrap().len(), HOOK_EVENTS.len());
    // The commands that ask the user, and none that does something to a session.
    let allow = ["Bash(cthux ask:*)", "Bash(cthux answered:*)", "Bash(cthux questions:*)", "Bash(cthux ready:*)"];
    assert_eq!(v["permissions"], serde_json::json!({ "allow": allow }));
    // As Claude runs it: the installed cthux-hook (here the stub) gets `hook claude`.
    let st = Command::new("/bin/sh").arg("-c").arg(&want).stdin(Stdio::null()).status().unwrap();
    assert!(st.success());
    assert_eq!(std::fs::read_to_string(&argv).unwrap(), "hook|claude|");
}

#[test]
fn session_start_says_what_it_was_told() {
    let start = |source: &str, key: Option<&str>| {
        let mut p = fixture("SessionStart");
        p["source"] = source.into();
        if let Some(k) = key {
            p["cthux_told"] = k.into();
        }
        let out = hook(SessionState::Idle, &p);
        (out.told, out.prompted, out.warning)
    };
    let kid = Told { orchestrator: false, answers: false, by: Some("ab12cd34".into()), by_name: Some("lead".into()), by_decides: true, instructions: None };
    let fine = Some(("claude-old", None));
    for (source, prompted) in [("startup", false), ("resume", true)] {
        assert_eq!(start(source, Some("0 ab12cd34 lead -")), (Some(Some(kid.clone())), Some(prompted), fine));
        // Nothing for this one to be told: no word on what its Claude can do.
        assert_eq!(start(source, Some("")), (Some(None), Some(prompted), None));
        assert_eq!(start(source, None), (Some(None), Some(prompted), None));
        let old = "Orchestrators need a newer Claude Code: this one can't be told who decides. Update it, then restart the sessions.";
        assert_eq!(start(source, Some("old")), (Some(None), Some(prompted), Some(("claude-old", Some(old)))));
        let unknown = "Claude Code didn't say in time whether it can be told who decides, so a session started without that. Start that session again.";
        assert_eq!(start(source, Some("unknown")), (Some(None), Some(prompted), Some(("claude-old", Some(unknown)))));
    }
    // The same Claude goes on, with what it was told.
    assert_eq!(start("clear", Some("0 ab12cd34 lead -")), (Some(Some(kid.clone())), Some(false), None));
    assert_eq!(start("compact", Some("0 ab12cd34 lead -")), (Some(Some(kid)), None, None));
    assert_eq!(start("clear", None), (None, Some(false), None));
}

/// Any report may be the first one that arrives.
#[test]
fn every_report_says_what_it_was_told() {
    let kid = Told { orchestrator: false, answers: false, by: Some("ab12cd34".into()), by_name: Some("lead".into()), by_decides: true, instructions: None };
    let turn = ["UserPromptSubmit", "PostToolUse", "PostToolUse-SendMessage", "PermissionRequest", "PermissionRequest-AskUserQuestion", "Stop", "StopFailure"];
    let others = ["CwdChanged", "Notification-idle_prompt", "Notification-permission_prompt"];
    for name in turn.iter().chain(&others) {
        let mut p = if *name == "StopFailure" { synthetic(name) } else { fixture(name) };
        p["session_id"] = "s-1".into();
        let out = hook(SessionState::Idle, &p);
        assert_eq!(out.told, None, "{name}");
        // Only what comes from a turn shows that there is a conversation.
        let in_turn = turn.contains(name);
        assert_eq!((out.prompted, out.conversation.as_deref()), (in_turn.then_some(true), in_turn.then_some("s-1")), "{name}");
        for (key, told) in [("0 ab12cd34 lead -", Some(kid.clone())), ("", None), ("old", None), ("unknown", None), ("past-shim", None)] {
            p["cthux_told"] = key.into();
            let out = hook(SessionState::Idle, &p);
            // Only a start warns, and only a start has read the text anew.
            assert_eq!((out.told, out.begins, out.warning, out.untold), (Some(told), false, None, None), "{name}: {key:?}");
        }
    }
}

/// Its launch says so where an alias goes past the shim, which would say
/// what Claude was told.
#[test]
fn a_start_past_the_shim_was_told_nothing() {
    let start = |source: &str, key: Option<&str>| {
        let mut p = fixture("SessionStart");
        p["source"] = source.into();
        if let Some(k) = key {
            p["cthux_told"] = k.into();
        }
        let out = hook(SessionState::Unknown, &p);
        (out.told, out.begins, out.warning, out.untold.map(|why| why.is_some()))
    };
    for source in ["startup", "resume"] {
        // No word on whether this Claude knows the flags.
        assert_eq!(start(source, Some("past-shim")), (Some(None), true, None, Some(true)));
        for key in ["", "old", "unknown", "0 ab12cd34 lead -"] {
            assert_eq!(start(source, Some(key)).3, Some(false), "{key:?}");
        }
        // From before cthux said so: that tells nothing.
        assert_eq!(start(source, None), (Some(None), true, None, None));
    }
    assert_eq!(start("clear", Some("past-shim")).3, None);
}

// ---- launch script ----

#[test]
fn launch_script_rules() {
    let home = Home::new();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/launch-claude.zsh");
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &ClaudeAdapter.shims()).unwrap();
    write_exec(&bin.join("cthux-hook"), "#!/bin/sh\n");
    let stubs = home.0.join("stubs");
    let zsh_dir = home.0.join("zsh-stub");
    for d in [&stubs, &zsh_dir] {
        std::fs::create_dir_all(d).unwrap();
    }
    // The shell a crash drops to: a zsh, or another shell.
    let shell_stub = "#!/bin/sh\necho \"shell-started ZDOTDIR=$ZDOTDIR\"\nexit 0\n";
    let (zsh, bash) = (zsh_dir.join("zsh"), stubs.join("bash"));
    write_exec(&zsh, shell_stub);
    write_exec(&bash, shell_stub);
    // The real claude, on PATH behind cthux's shim; each argument in brackets.
    let real = stubs.join("claude");
    // `before`: what the user's dotfiles did in the shell that sources it.
    let run = |claude_exit: i32, shell: &Path, before: &str| {
        write_exec(&real, &format!("{CLAUDE_HELP}printf 'args:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\necho\nexit {claude_exit}\n"));
        let out = Command::new("/bin/zsh")
            .arg("-f")
            .arg("-c")
            .arg(format!("{before}\n. \"$CTHUX_LAUNCH\""))
            // The real claude not first on PATH.
            .env("PATH", format!("/usr/bin:{}:/bin", stubs.display()))
            .env("CTHUX_LAUNCH", &script)
            .env("CTHUX_HOME", &home.0)
            .env("CTHUX_SESSION_ID", "ab12cd34")
            .env("CTHUX_NAME", "probe-1")
            .env("CTHUX_SHELL", shell)
            .env("SHELL", "/usr/bin/false")
            .env_remove("CLAUDECODE")
            // The user's, as cthux's .zshenv handed it back.
            .env("ZDOTDIR", "/u/zdot")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let settings = bin.join("claude-settings.json").display().to_string();
    let direct_named = format!("[--name] [probe-1] [--settings] [{settings}]");
    let named = format!("{direct_named} [--system-prompt-snapshot] [off]");
    let (code, out) = run(0, &zsh, "");
    assert_eq!((code, out), (Some(0), format!("args: {named}\n")), "named and hooked once; a clean exit ends it");
    let crashed = format!("args: {named}\n[cthux] claude exited with code 1, you're in a shell now\n");
    // A zsh gets cthux's integration; another shell keeps the user's ZDOTDIR
    // for any zsh started from it.
    let zdotdir = bin.join("zdotdir");
    assert_eq!(run(1, &zsh, ""), (Some(0), format!("{crashed}shell-started ZDOTDIR={}\n", zdotdir.display())));
    assert_eq!(run(1, &bash, ""), (Some(0), format!("{crashed}shell-started ZDOTDIR=/u/zdot\n")));
    // The user's `claude` alias or function applies, and still reaches the
    // shim: named and hooked once each.
    let mine = format!("args: {named} [--model] [x]\n");
    assert_eq!(run(0, &zsh, "alias claude='claude --model x'"), (Some(0), mine.clone()));
    assert_eq!(run(0, &zsh, "claude() { command claude --model x \"$@\" }"), (Some(0), mine));
    // Whatever options the user's dotfiles set.
    assert_eq!(run(0, &zsh, "setopt ksh_arrays"), (Some(0), format!("args: {named}\n")));
    // An alias that names the real claude by path skips the shim, and the
    // launch still names and hooks it.
    let direct = format!("alias claude='{} --model x'", real.display());
    assert_eq!(run(0, &zsh, &direct), (Some(0), format!("args: [--model] [x] {direct_named}\n")));
    // Its hooks then say so; the shell left after a crash has nothing of it.
    write_exec(&zsh, "#!/bin/sh\necho \"told=${CTHUX_TOLD-unset}\"\n");
    let telling = stubs.join("telling");
    write_exec(&telling, "#!/bin/sh\necho \"told=$CTHUX_TOLD\"\nexit 1\n");
    let (_, out) = run(0, &zsh, &format!("alias claude='{}'", telling.display()));
    assert!(out.starts_with("told=past-shim\n") && out.ends_with("\ntold=unset\n"), "{out}");
}

#[test]
fn session_start_records_the_resume_folder() {
    let start = |source: &str, cwd: &str| {
        let mut p = fixture("SessionStart");
        p["source"] = source.into();
        p["cwd"] = cwd.into();
        hook(SessionState::Unknown, &p).agent_session_cwd
    };
    assert_eq!(start("startup", "/a"), Some("/a".into()));
    assert_eq!(start("clear", "/b"), None);
    assert_eq!(start("compact", "/b"), None);
    assert_eq!(start("resume", "/c"), Some("/c".into()));
    assert_eq!(start("startup", ""), None);
}

#[test]
fn relaunch_and_resume_command() {
    use rlyehd::agent::adapter_for;
    let home = Home::new();
    let ctx = ctx(&home.0);
    let id = "0b9e3d2a-5c41-4f7e-9a10-6d2c8e4f1b37";
    let resume_env = |spec: &rlyehd::agent::LaunchSpec| spec.env.iter().find(|(k, _)| k == "CTHUX_RESUME").map(|(_, v)| v.clone());
    let spec = ClaudeAdapter.relaunch(&ctx, Some(id)).unwrap();
    assert_eq!(resume_env(&spec), Some(id.to_string()));
    assert_eq!(ClaudeAdapter.resume_command(id), Some(format!("claude --resume {id}")));
    let long = "a".repeat(65);
    for bad in ["x; rm -rf ~", long.as_str(), "", "--dangerously-skip-permissions", "-x"] {
        let spec = ClaudeAdapter.relaunch(&ctx, Some(bad)).unwrap();
        assert_eq!(resume_env(&spec), None, "{bad}");
        assert_eq!(ClaudeAdapter.resume_command(bad), None, "{bad}");
    }
    assert_eq!(ClaudeAdapter.relaunch(&ctx, None).unwrap(), ClaudeAdapter.launch(&ctx).unwrap());
    let shell = adapter_for(Agent::Shell);
    assert_eq!(shell.relaunch(&ctx, Some(id)).unwrap(), shell.launch(&ctx).unwrap());
    assert_eq!(shell.resume_command(id), None);
    assert_eq!((shell.label(), ClaudeAdapter.label()), ("shell", "Claude"));
}

#[test]
fn launch_script_resumes() {
    let home = Home::new();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/launch-claude.zsh");
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &ClaudeAdapter.shims()).unwrap();
    write_exec(&bin.join("cthux-hook"), "#!/bin/sh\n");
    let stubs = home.0.join("stubs");
    std::fs::create_dir_all(&stubs).unwrap();
    let shell = stubs.join("sh-stub");
    write_exec(&shell, "#!/bin/sh\necho \"shell-started resume=${CTHUX_RESUME-unset}\"\n");
    let run = |claude_exit: i32| {
        // The stub stands where cthux's shim does, so it sees the launch's own arguments.
        write_exec(&bin.join("shim/claude"), &format!("#!/bin/sh\nprintf 'args:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\necho\nexit {claude_exit}\n"));
        let out = Command::new("/bin/zsh")
            .args(["-f", "-c", ". \"$CTHUX_LAUNCH\""])
            .env("PATH", "/usr/bin:/bin")
            .env("CTHUX_LAUNCH", &script)
            .env("CTHUX_HOME", &home.0)
            .env("CTHUX_SESSION_ID", "ab12cd34")
            .env("CTHUX_NAME", "probe-1")
            .env("CTHUX_RESUME", "abc-1")
            .env("CTHUX_SHELL", &shell)
            .env_remove("CLAUDECODE")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let settings = bin.join("claude-settings.json").display().to_string();
    let named = format!("[--resume] [abc-1] [--name] [probe-1] [--settings] [{settings}]");
    assert_eq!(run(0), (Some(0), format!("args: {named}\n")));
    assert_eq!(
        run(1),
        (Some(0), format!("args: {named}\n[cthux] claude exited with code 1, you're in a shell now\nshell-started resume=unset\n"))
    );
}

#[test]
fn a_relaunch_has_no_prompt() {
    let home = Home::new();
    let ctx = LaunchCtx { prompt: Some("work on gh issue #858".into()), ..ctx(&home.0) };
    let prompt = |spec: rlyehd::agent::LaunchSpec| spec.env.into_iter().find(|(k, _)| k == "CTHUX_PROMPT").map(|(_, v)| v);
    assert_eq!(prompt(ClaudeAdapter.launch(&ctx).unwrap()).as_deref(), Some("work on gh issue #858"));
    for resume in [None, Some("0b9e3d2a-5c41-4f7e-9a10-6d2c8e4f1b37")] {
        assert_eq!(prompt(ClaudeAdapter.relaunch(&ctx, resume).unwrap()), None, "{resume:?}");
    }
    assert_eq!(prompt(rlyehd::agent::adapter_for(Agent::Shell).launch(&ctx).unwrap()), None);
}

#[test]
fn launch_script_sends_the_first_prompt_once() {
    let home = Home::new();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/launch-claude.zsh");
    let bin = home.0.join("bin");
    std::fs::create_dir_all(bin.join("shim")).unwrap();
    let shell = home.0.join("sh-stub");
    write_exec(&shell, "#!/bin/sh\necho \"shell-started prompt=${CTHUX_PROMPT-unset}\"\n");
    // What it starts must not see the variable: a `claude` typed there would get it again.
    write_exec(&bin.join("shim/claude"), "#!/bin/sh\nprintf 'args:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\necho\necho \"inside=${CTHUX_PROMPT-unset}\"\nexit 1\n");
    let out = Command::new("/bin/zsh")
        .args(["-f", "-c", ". \"$CTHUX_LAUNCH\""])
        .current_dir(&home.0)
        .env("PATH", "/usr/bin:/bin")
        .env("CTHUX_LAUNCH", &script)
        .env("CTHUX_HOME", &home.0)
        .env("CTHUX_NAME", "probe-1")
        .env("CTHUX_PROMPT", "work on \"gh\" $(touch pwned) #858")
        .env("CTHUX_SHELL", &shell)
        .env_remove("CTHUX_RESUME")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let settings = bin.join("claude-settings.json").display().to_string();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!(
            "args: [--name] [probe-1] [--settings] [{settings}] [--] [work on \"gh\" $(touch pwned) #858]\ninside=unset\n\
             [cthux] claude exited with code 1, you're in a shell now\nshell-started prompt=unset\n"
        )
    );
    assert!(!home.0.join("pwned").exists());
}

// ---- the claude wrapper ----

/// `cmd`'s output, or a panic after `T` (a shim that found itself again
/// would exec itself forever).
fn output_within(cmd: Command) -> std::process::Output {
    output_by(cmd, T)
}

fn output_by(mut cmd: Command, limit: Duration) -> std::process::Output {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let deadline = Instant::now() + limit;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{cmd:?} did not finish within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

#[test]
fn shim_rules() {
    let home = Home::new();
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &ClaudeAdapter.shims()).unwrap();
    let shim_dir = bin.join("shim");
    let stubs = home.0.join("stubs");
    std::fs::create_dir_all(&stubs).unwrap();
    // Each argument in brackets: `fix it` stays one.
    let calls = home.0.join("calls");
    write_exec(&stubs.join("claude"), &shim_stub(&calls, " --system-prompt-snapshot <mode>"));
    let reports = home.0.join("reports");
    write_exec(&bin.join("cthux-hook"), &format!("#!/bin/sh\necho \"$*\" >> '{}'\n", reports.display()));
    let path = format!("{}:{}", shim_dir.display(), stubs.display());
    // (exit code, stdout, stderr, what was reported)
    let run = |path: &str, args: &[&str], tweak: &dyn Fn(&mut Command)| {
        let _ = std::fs::remove_file(&reports);
        let mut c = Command::new("/bin/zsh");
        c.arg("-f")
            .arg(shim_dir.join("claude"))
            .args(args)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &home.0)
            .env("CTHUX_SESSION_ID", "ab12cd34")
            .env("CTHUX_NAME", "probe-1")
            // As in a session started from inside another one.
            .env("CTHUX_TOLD", "outer")
            .env("CTHUX_HOME", &home.0);
        tweak(&mut c);
        let out = output_within(c);
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (out.status.code(), text(&out.stdout), text(&out.stderr), std::fs::read_to_string(&reports).unwrap_or_default())
    };
    let shown = |args: &[&str]| format!("args:{}\n", args.iter().map(|a| format!(" [{a}]")).collect::<String>());
    let settings = bin.join("claude-settings.json").display().to_string();
    let wrapped = |rest: &[&str]| shown(&[&["--name", "probe-1", "--settings", settings.as_str(), "--system-prompt-snapshot", "off"][..], rest].concat());
    let own_settings_eq = format!("--settings={settings}");
    let none: &dyn Fn(&mut Command) = &|_| {};

    // Wrapped: named after the session, cthux's hooks, `started` reported once.
    for (args, rest) in [
        (&[][..], &[][..]),
        (&["--name", "x", "-c"], &["-c"]),
        (&["-n", "x", "fix it"], &["fix it"]),
        (&["--name=x"], &[]),
        (&["fix it"], &["fix it"]),
        // After `--`, `-p` is prompt text.
        (&["--", "-p"], &["--", "-p"]),
        // cthux's own settings file is never passed twice; others stay.
        (&["--settings", settings.as_str(), "-c"], &["-c"]),
        (&[own_settings_eq.as_str()], &[]),
        (&["--settings", "/other.json", "-c"], &["--settings", "/other.json", "-c"]),
        (&["--settings=/other.json"], &["--settings=/other.json"]),
        (&["--", "--settings", settings.as_str()], &["--", "--settings", settings.as_str()]),
    ] {
        let got = run(&path, args, none);
        assert_eq!(got, (Some(0), wrapped(rest), String::new(), "started claude\n".into()), "{args:?}");
    }
    // The shim's own folder by another name is still skipped.
    let link = home.0.join("shimlink");
    std::os::unix::fs::symlink(&shim_dir, &link).unwrap();
    let aliased = format!("{}:{}/:{}", link.display(), shim_dir.display(), stubs.display());
    assert_eq!(run(&aliased, &[], none), (Some(0), wrapped(&[]), String::new(), "started claude\n".into()));
    // Another cthux's shim folder (a test or dev rlyehd run inside a cthux
    // session) is skipped too, in either order: the two never exec each
    // other, the real claude runs once, wrapped once, reported once.
    let other_bin = home.0.join("other/bin");
    rlyehd::shell_integration::install(&other_bin, &ClaudeAdapter.shims()).unwrap();
    let other_shim = other_bin.join("shim");
    for (first, second) in [(&shim_dir, &other_shim), (&other_shim, &shim_dir)] {
        let two = format!("{}:{}:{}", first.display(), second.display(), stubs.display());
        assert_eq!(run(&two, &["-c"], none), (Some(0), wrapped(&["-c"]), String::new(), "started claude\n".into()), "{two}");
    }

    // Passed through as they are, unreported: subcommands and one-off answers…
    let as_is = |args: &[&str]| {
        let help = if args == ["--help"] { " --system-prompt-snapshot <mode>\n" } else { "" };
        (Some(0), shown(args) + help, String::new(), String::new())
    };
    // Nothing is asked of the real one there, also when nobody knows yet what
    // it can do, and it hears nothing of who decides in an outer session.
    std::fs::remove_file(bin.join("claude-flags")).unwrap();
    let _ = std::fs::remove_file(&calls);
    let only_call = |args: &[&str]| {
        assert_eq!(std::fs::read_to_string(&calls).unwrap(), format!("told=unset {}\n", args.join(" ")), "{args:?}");
        std::fs::remove_file(&calls).unwrap();
    };
    for args in [
        &["mcp", "list"][..],
        &["doctor"],
        &["-p", "hi"],
        &["--print", "hi"],
        &["-v"],
        &["--version"],
        &["-h"],
        &["--help"],
        &["--bg"],
        &["--background"],
        &["-c", "--bg"],
    ] {
        assert_eq!(run(&path, args, none), as_is(args), "{args:?}");
        only_call(args);
    }
    // …and any call from Claude's own tools or outside a cthux session.
    let claude_code: &dyn Fn(&mut Command) = &|c| {
        c.env("CLAUDECODE", "1");
    };
    let no_session: &dyn Fn(&mut Command) = &|c| {
        c.env_remove("CTHUX_SESSION_ID");
    };
    let no_home: &dyn Fn(&mut Command) = &|c| {
        c.env("CTHUX_HOME", "");
    };
    for tweak in [claude_code, no_session, no_home] {
        for args in [&[][..], &["--name", "x", "-c"]] {
            assert_eq!(run(&path, args, tweak), as_is(args), "{args:?}");
            only_call(args);
        }
    }

    // No claude but the shim itself.
    for only_shim in [shim_dir.display().to_string(), link.display().to_string()] {
        let got = run(&only_shim, &[], none);
        assert_eq!(got, (Some(127), String::new(), "cthux: no claude found on PATH\n".into(), String::new()));
    }
}

/// A real `claude` for the shim: logs each call to `calls` as
/// `told=<CTHUX_TOLD> <args>`, prints its arguments in brackets, and with
/// `--help` also `help`.
fn shim_stub(calls: &Path, help: &str) -> String {
    format!(
        "#!/bin/sh\necho \"told=${{CTHUX_TOLD-unset}} $*\" >> '{}'\nprintf 'args:'\nfor a in \"$@\"; do printf ' [%s]' \"$a\"; done\necho\n\
         [ \"$1\" = --help ] && echo '{help}'\nexit 0\n",
        calls.display()
    )
}

/// A home with the shim and a stub `claude` whose `--help` prints `help`;
/// session `ab12cd34` is told `authority` (its file).
struct Shim {
    home: Home,
    calls: PathBuf,
}

impl Shim {
    fn new(help: &str, authority: Option<&str>) -> Shim {
        let home = Home::new();
        let bin = home.0.join("bin");
        rlyehd::shell_integration::install(&bin, &ClaudeAdapter.shims()).unwrap();
        write_exec(&bin.join("cthux-hook"), "#!/bin/sh\n");
        std::fs::create_dir_all(home.0.join("stubs")).unwrap();
        let shim = Shim { calls: home.0.join("calls"), home };
        write_exec(&shim.real(), &shim_stub(&shim.calls, help));
        if let Some(text) = authority {
            let file = Layout { home: shim.home.0.clone() }.authority_file("ab12cd34");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        shim
    }

    fn real(&self) -> PathBuf {
        self.home.0.join("stubs/claude")
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new("/bin/zsh");
        c.arg("-f")
            .arg(self.home.0.join("bin/shim/claude"))
            .args(args)
            .env_clear()
            .env("PATH", self.home.0.join("stubs"))
            .env("CTHUX_SESSION_ID", "ab12cd34")
            .env("CTHUX_NAME", "probe-1")
            .env("CTHUX_HOME", &self.home.0);
        c
    }

    /// What `claude <args>` ran after cthux's own name and settings.
    fn run(&self, args: &[&str]) -> String {
        // Longer than the shim waits for `--help`.
        let out = output_by(self.command(args), 2 * T);
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        let out = String::from_utf8(out.stdout).unwrap();
        let own = format!("args: [--name] [probe-1] [--settings] [{}]", self.home.0.join("bin/claude-settings.json").display());
        out.strip_prefix(&own).unwrap_or_else(|| panic!("{out}")).trim_end_matches('\n').to_string()
    }

    /// The calls so far, and forgets them.
    fn calls(&self) -> String {
        let calls = std::fs::read_to_string(&self.calls).unwrap_or_default();
        let _ = std::fs::remove_file(&self.calls);
        calls
    }

    /// What the shim keeps about the real one.
    fn left(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.home.0.join("bin")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        files.filter(|f| f.starts_with("claude-")).collect()
    }

    fn helps(&self) -> usize {
        std::fs::read_to_string(&self.calls).unwrap().lines().filter(|l| l.ends_with(" --help")).count()
    }
}

const KNOWS: &str = " --system-prompt-snapshot <mode>";

#[test]
fn the_users_own_text_stays() {
    let shim = Shim::new(KNOWS, Some("0 ab lead -\nAsk \"lead\".\n\nAlways."));
    let ours = " [--system-prompt-snapshot] [off] [--append-system-prompt] [Ask \"lead\".\n\nAlways.";
    assert_eq!(shim.run(&[]), format!("{ours}]"));
    for args in [&["--append-system-prompt", "mine", "-c"][..], &["--append-system-prompt=mine", "-c"]] {
        assert_eq!(shim.run(args), format!("{ours}\n\nmine] [-c]"), "{args:?}");
    }
    // After `--` it is prompt text.
    assert_eq!(shim.run(&["--", "--append-system-prompt=x"]), format!("{ours}] [--] [--append-system-prompt=x]"));
    // The recorded text would outlast what is decided here.
    for args in [&["--system-prompt-snapshot", "on", "-c"][..], &["--system-prompt-snapshot=on", "-c"]] {
        assert_eq!(shim.run(args), format!("{ours}] [-c]"), "{args:?}");
    }
    // Nothing to join it with: as it was given.
    let shim = Shim::new(KNOWS, None);
    let off = " [--system-prompt-snapshot] [off]";
    assert_eq!(shim.run(&["--append-system-prompt", "mine"]), format!("{off} [--append-system-prompt] [mine]"));
    assert_eq!(shim.run(&["--append-system-prompt=mine"]), format!("{off} [--append-system-prompt=mine]"));
}

#[test]
fn a_claude_is_told_what_its_hooks_report() {
    for (help, authority, told) in [
        (KNOWS, Some("0 ab lead -\nText."), "0 ab lead -"),
        (KNOWS, None, ""),
        ("", Some("0 ab lead -\nText."), "old"),
        ("", None, ""),
    ] {
        let shim = Shim::new(help, authority);
        let args = shim.run(&["--append-system-prompt", "mine"]);
        let calls = shim.calls();
        assert!(calls.starts_with("told=unset --help\n"), "{calls}");
        assert!(calls.lines().nth(1).unwrap().starts_with(&format!("told={told} --name")), "{calls}");
        if help.is_empty() {
            assert_eq!(args, " [--append-system-prompt] [mine]", "the user's own stays, and no more");
        }
    }
}

#[test]
fn help_is_asked_once() {
    let shim = Shim::new(KNOWS, None);
    let touch = |secs: u64| {
        let f = std::fs::File::options().write(true).open(shim.real()).unwrap();
        f.set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    };
    touch(1_700_000_000);
    shim.run(&[]);
    shim.run(&[]);
    assert_eq!(shim.helps(), 1);
    touch(1_700_000_001);
    shim.run(&[]);
    shim.run(&[]);
    assert_eq!(shim.helps(), 2);
    let kept = std::fs::read_to_string(shim.home.0.join("bin/claude-flags")).unwrap();
    let real = std::fs::canonicalize(shim.real()).unwrap();
    assert_eq!(kept.trim_end(), format!("{}:1700000001:yes", real.display()));
}

/// Only a yes is kept: the `claude` on PATH may be a script that stays as it
/// is when the real one is updated. And a help that failed says nothing.
#[test]
fn a_help_that_fails_counts_as_no() {
    for (help, told) in [
        ("/bin/cat; exit 0", "old"),
        ("echo --system-prompt-snapshot; exit 1", "unknown"),
        ("echo --system-prompt-snapshot; kill -9 $$", "unknown"),
    ] {
        let shim = Shim::new("", Some("0 ab lead -\nText."));
        let stub = shim_stub(&shim.calls, "").replacen('\n', &format!("\nif [ \"$1\" = --help ]; then {help}; fi\n"), 1);
        write_exec(&shim.real(), &stub);
        assert_eq!(shim.run(&["-c"]), " [-c]", "{help}");
        assert!(shim.calls().contains(&format!("told={told} --name")), "{help}");
        assert_eq!(shim.left(), [""; 0], "{help}");
    }
}

/// It can't hold up a start for longer than the shim waits, and nothing is
/// left of it when the shim is ended before that.
#[test]
fn a_help_that_hangs_is_ended() {
    let shim = Shim::new("", None);
    let pid = shim.home.0.join("pid");
    let hang = format!("\nif [ \"$1\" = --help ]; then echo $$ > '{}'; exec /bin/sleep 60; fi\n", pid.display());
    write_exec(&shim.real(), &shim_stub(&shim.calls, "").replacen('\n', &hang, 1));
    let asked = || std::fs::read_to_string(&pid).ok().and_then(|p| p.trim().parse::<i32>().ok()).filter(|&p| p > 1);
    let gone = || unsafe { libc::kill(asked().expect("a pid"), 0) } != 0;
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        let mut c = shim.command(&[]).stdin(Stdio::null()).spawn().unwrap();
        wait_for("the question", || asked().is_some());
        unsafe { libc::kill(c.id() as i32, signal) };
        assert!(!c.wait().unwrap().success());
        wait_for("it to be ended", gone);
        assert_eq!(shim.left(), [""; 0]);
        std::fs::remove_file(&pid).unwrap();
    }
    assert_eq!(shim.run(&["-c"]), " [-c]");
    assert!(gone());
    assert_eq!(shim.left(), [""; 0]);
}

// ---- through a real rlyehd ----

struct Home(PathBuf);
impl Home {
    fn new() -> Home {
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos();
        let p = PathBuf::from(format!("/tmp/cxt-{:x}-{}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), nanos));
        std::fs::create_dir_all(&p).unwrap();
        Home(p)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_exec(p: &Path, body: &str) {
    std::fs::write(p, body).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `cthux-holder` and `cthux-hook` from the same target dir; built once.
fn sibling(name: &str) -> PathBuf {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let st = Command::new(env!("CARGO"))
            .args(["build", "--quiet", "-p", "cthux-holder", "-p", "cthux-hook"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .expect("run cargo");
        assert!(st.success(), "cargo build helpers: {st}");
    });
    Path::new(env!("CARGO_BIN_EXE_rlyehd")).with_file_name(name)
}

fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + T;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Daemon {
    home: Home,
    proc_: Option<Child>,
}

impl Daemon {
    fn start() -> Daemon {
        Daemon::start_with(&[])
    }

    /// `env` is extra environment for rlyehd (test-only overrides).
    fn start_with(env: &[(&str, &str)]) -> Daemon {
        let home = Home::new();
        let stubs = home.0.join("stubs");
        std::fs::create_dir_all(&stubs).unwrap();
        // The user's (empty) ZDOTDIR; it only puts the stubs first again
        // after macOS's path_helper has reordered PATH, so no real claude runs.
        std::fs::create_dir_all(home.0.join("zdot")).unwrap();
        std::fs::write(home.0.join("zdot/.zprofile"), format!("path=('{}' $path)\n", stubs.display())).unwrap();
        write_exec(
            &stubs.join("claude"),
            &format!("{CLAUDE_HELP}printf '%s: %s\\n' \"$CTHUX_NAME\" \"$*\" >> \"$CTHUX_HOME/claude-args\"\nexec sleep 30\n"),
        );
        let mut d = Daemon { home, proc_: None };
        d.spawn(env);
        d
    }

    fn spawn(&mut self, env: &[(&str, &str)]) {
        let home = &self.home;
        let stubs = home.0.join("stubs");
        let log = std::fs::File::create(home.0.join("rlyehd.log")).unwrap();
        let path = format!("{}:{}", stubs.display(), std::env::var("PATH").unwrap());
        let proc_ = Command::new(env!("CARGO_BIN_EXE_rlyehd"))
            .env("CTHUX_END_GRACE_MS", "0")
            .envs(env.iter().copied())
            .env("CTHUX_HOME", &home.0)
            .env("CTHUX_SHELL", "/bin/zsh")
            .env("ZDOTDIR", home.0.join("zdot"))
            .env("PATH", path)
            .env("CTHUX_HOLDER_BIN", sibling("cthux-holder"))
            .env("CTHUX_HOOK_BIN", sibling("cthux-hook"))
            // Never the user's Keychain.
            .env("CTHUX_LINEAR_KEY_FILE", home.0.join("linear-key"))
            .env("CTHUX_LINEAR_BIN", "/usr/bin/false")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        self.proc_ = Some(proc_);
        let sock = self.layout().control_socket();
        wait_for("rlyehd to answer List", || {
            Ctl::connect(&sock).is_ok_and(|mut c| matches!(c.request(&Request::List), Response::Sessions { .. }))
        });
    }

    /// Kills rlyehd only; holders keep running.
    fn kill_rlyehd(&mut self) {
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }

    fn layout(&self) -> Layout {
        Layout { home: self.home.0.clone() }
    }

    fn ctl(&self) -> Ctl {
        Ctl::connect(&self.layout().control_socket()).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(mut p) = self.proc_.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        let run = self.layout().run_dir();
        for e in std::fs::read_dir(run).into_iter().flatten().flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if !f.ends_with(".json") || f.ends_with(".exit.json") {
                continue;
            }
            if let Some(m) = std::fs::read(e.path()).ok().and_then(|m| serde_json::from_slice::<HolderMeta>(&m).ok()) {
                // Never 0, 1 or a negative pid (a group, or every process).
                for pid in [m.child_pid, m.holder_pid] {
                    if let Ok(pid @ 2..) = i32::try_from(pid) {
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                }
            }
        }
        if std::thread::panicking() {
            if let Ok(log) = std::fs::read_to_string(self.home.0.join("rlyehd.log")) {
                eprintln!("--- rlyehd.log ---\n{log}--- end ---");
            }
        }
    }
}

struct Ctl {
    s: UnixStream,
    buf: Vec<u8>,
}

impl Ctl {
    fn connect(path: &Path) -> std::io::Result<Ctl> {
        Ok(Ctl { s: UnixStream::connect(path)?, buf: vec![] })
    }

    fn send(&mut self, r: &Request) {
        let mut line = serde_json::to_vec(r).unwrap();
        line.push(b'\n');
        self.s.write_all(&line).unwrap();
    }

    fn line(&mut self) -> String {
        let deadline = Instant::now() + T;
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return String::from_utf8(line).unwrap();
            }
            let now = Instant::now();
            assert!(now < deadline, "no line from rlyehd within {T:?}");
            let _ = self.s.set_read_timeout(Some(deadline - now));
            match self.s.read(&mut chunk) {
                Ok(0) => panic!("rlyehd closed the connection"),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => panic!("read: {e}"),
            }
        }
    }

    fn request(&mut self, r: &Request) -> Response {
        self.send(r);
        loop {
            let l = self.line();
            if let Ok(r) = serde_json::from_str::<Response>(&l) {
                return r;
            }
        }
    }

    fn event(&mut self) -> Event {
        let l = self.line();
        serde_json::from_str(&l).unwrap_or_else(|e| panic!("not an event ({e}): {l}"))
    }
}

fn create_claude(d: &Daemon, name: &str) -> SessionInfo {
    match d.ctl().request(&Request::Create { name: name.into(), agent: Agent::Claude, cwd: "/tmp".into(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None }) {
        Response::Created { session } => session,
        r => panic!("create: {r:?}"),
    }
}

#[test]
fn hook_event_updates_state_end_to_end() {
    // Under load the 5 s startup deadline could beat `SessionStart`.
    let d = Daemon::start_with(&[("CTHUX_STARTUP_DEADLINE_MS", "600000")]);
    let layout = d.layout();
    // Startup installed the stable copies.
    for f in ["cthux-hook", "launch-claude.zsh", "claude-settings.json", "shim/claude", "zdotdir/.zshenv"] {
        let p = layout.bin_dir().join(f);
        let mode = std::fs::metadata(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{f} not executable");
    }
    let mut sub = d.ctl();
    assert_eq!(sub.request(&Request::Subscribe), Response::Ok);
    let s = create_claude(&d, "probe-e2e");
    assert_eq!(s.agent, Agent::Claude);
    assert_eq!(s.state, SessionState::Unknown);
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    // Launched through the shim, with the shared settings.
    let settings = rlyehd::agent::claude::settings_file(&layout.bin_dir());
    let args = d.home.0.join("claude-args");
    let want = format!("probe-e2e: --name probe-e2e --settings {} --system-prompt-snapshot off\n", settings.display());
    wait_for("claude to start", || std::fs::read_to_string(&args).is_ok_and(|a| a == want));
    assert!(!layout.session_dir(&s.id).join("claude-settings.json").exists());

    let hook_req = |name: &str| Request::Hook { id: s.id.clone(), payload: fixture(name), agent: None };
    assert_eq!(d.ctl().request(&hook_req("SessionStart")), Response::Ok);
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Idle });
    assert!(matches!(sub.event(), Event::SessionUpdated { session } if session.agent_session_id.as_deref() == fixture("SessionStart")["session_id"].as_str()));
    assert_eq!(d.ctl().request(&hook_req("PermissionRequest")), Response::Ok);
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::NeedsYou });
    assert!(matches!(sub.event(), Event::SessionUpdated { session } if session.activity.as_deref() == Some("wants to use Write")));
    // And how many dialogs are open.
    assert!(matches!(sub.event(), Event::SessionUpdated { session } if session.dialogs_in_terminal == 1));

    // The user typing clears NeedsYou.
    assert_eq!(d.ctl().request(&Request::InputSeen { id: s.id.clone() }), Response::Ok);
    assert!(matches!(sub.event(), Event::SessionUpdated { session } if session.dialogs_in_terminal == 0));
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Working });
    assert!(matches!(sub.event(), Event::SessionUpdated { session } if session.waiting_since.is_none()));
    // ...but only NeedsYou: this is a no-op and must not emit.
    assert_eq!(d.ctl().request(&Request::InputSeen { id: s.id.clone() }), Response::Ok);
    assert_eq!(d.ctl().request(&hook_req("Stop")), Response::Ok);
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Idle });
    assert!(matches!(sub.event(), Event::SessionUpdated { .. }));

    let Response::Sessions { sessions } = d.ctl().request(&Request::List) else { panic!() };
    assert_eq!(sessions[0].state, SessionState::Idle);
    assert_eq!(sessions[0].agent_session_id.as_deref(), fixture("SessionStart")["session_id"].as_str());
    let store: Value = serde_json::from_slice(&std::fs::read(layout.store_file()).unwrap()).unwrap();
    assert_eq!(store["sessions"][0]["state"], "idle");

    // Unknown ids are errors, not panics.
    let r = d.ctl().request(&Request::Hook { id: "nope".into(), payload: json!({}), agent: None });
    assert!(matches!(r, Response::Error { code: ErrorCode::BadRequest, .. }), "{r:?}");
}

fn state_in_list(d: &Daemon) -> SessionState {
    let Response::Sessions { sessions } = d.ctl().request(&Request::List) else { panic!() };
    sessions[0].state
}

#[test]
fn startup_deadline_moves_unknown_to_needs_you() {
    let d = Daemon::start_with(&[("CTHUX_STARTUP_DEADLINE_MS", "200")]);
    let mut sub = d.ctl();
    assert_eq!(sub.request(&Request::Subscribe), Response::Ok);
    let s = create_claude(&d, "quiet");
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::NeedsYou });
}

#[test]
fn startup_hook_before_deadline_keeps_idle() {
    let d = Daemon::start_with(&[("CTHUX_STARTUP_DEADLINE_MS", "1500")]);
    let mut sub = d.ctl();
    assert_eq!(sub.request(&Request::Subscribe), Response::Ok);
    let s = create_claude(&d, "talks");
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    assert_eq!(d.ctl().request(&Request::Hook { id: s.id.clone(), payload: fixture("SessionStart"), agent: None }), Response::Ok);
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Idle });
    assert!(matches!(sub.event(), Event::SessionUpdated { .. }));
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(state_in_list(&d), SessionState::Idle);
    // The next event is the one we cause now, not a late needs_you.
    d.ctl().request(&Request::Hook { id: s.id.clone(), payload: fixture("UserPromptSubmit"), agent: None });
    assert_eq!(sub.event(), Event::StateChanged { id: s.id.clone(), state: SessionState::Working });
}

#[test]
fn startup_deadline_rearmed_after_restart() {
    let mut d = Daemon::start_with(&[("CTHUX_STARTUP_DEADLINE_MS", "3000")]);
    let s = create_claude(&d, "pending");
    assert_eq!(s.state, SessionState::Unknown);
    d.kill_rlyehd();
    d.spawn(&[("CTHUX_STARTUP_DEADLINE_MS", "3000")]);
    wait_for("state needs_you after restart", || state_in_list(&d) == SessionState::NeedsYou);
}

#[test]
fn hook_cwd_and_activity_emit_session_updated() {
    let d = Daemon::start();
    let mut sub = d.ctl();
    assert_eq!(sub.request(&Request::Subscribe), Response::Ok);
    let s = create_claude(&d, "cwd");
    assert!(matches!(sub.event(), Event::SessionAdded { .. }));
    let send = |name: &str| assert_eq!(d.ctl().request(&Request::Hook { id: s.id.clone(), payload: fixture(name), agent: None }), Response::Ok);
    send("CwdChanged");
    let Event::SessionUpdated { session } = sub.event() else { panic!("want session_updated") };
    assert_eq!(session.agent_cwd.as_deref(), fixture("CwdChanged")["new_cwd"].as_str().map(Path::new));
    // Same payload again changes nothing; the next event is Stop's.
    send("CwdChanged");
    send("Stop");
    let seen = [sub.event(), sub.event()];
    assert!(matches!(seen[0], Event::StateChanged { state: SessionState::Idle, .. }), "{seen:?}");
    let Event::SessionUpdated { session } = &seen[1] else { panic!("{seen:?}") };
    assert!(session.activity.as_deref().unwrap().starts_with("The command printed"));
}

#[test]
fn masking_backlog_cases() {
    assert_eq!(bash_activity("mysql -ppassword db"), "Bash mysql -p… db");
    assert_eq!(bash_activity("/usr/bin/mysqldump -uroot -pabc db"), "Bash /usr/bin/mysqldump -uroot -p… db");
    assert_eq!(bash_activity("find . -print"), "Bash find . -print");
    assert_eq!(bash_activity("ssh --key-file ~/.ssh/k host"), "Bash ssh --key-file ~/.ssh/k host");
    assert_eq!(bash_activity("ssh --key-file=k host"), "Bash ssh --key-file=k host");
    assert_eq!(bash_activity("tool --api-key abc123XYZ"), "Bash tool --api-key …");
    assert_eq!(bash_activity(r#"echo TOKEN="abc def"#), "Bash echo TOKEN=… def");
    assert_eq!(bash_activity(r#"echo TOKEN="abc def" x"#), "Bash echo TOKEN=… x");
    let mut p = fixture("PostToolUse");
    p["tool_name"] = "Edit".into();
    p["tool_input"] = json!({ "file_path": "/x/task-8-report-2026-12-17.md" });
    assert_eq!(hook(SessionState::Working, &p).activity.as_deref(), Some("Edit task-8-report-2026-12-17.md"));
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!("Wrote task-8-report-2026-12-17.md");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some("Wrote task-8-report-2026-12-17.md"));
    let mixed = "aB3dE5gH7jK9mN1pQ3rS5tU7vW9xY1zA3bC5dE7f";
    for secret in [format!("sk-ant-api03-{mixed}"), "3f9a1c0e5b7d2a4f6e8c1b3d5f7a9c0e2b4d6f8a".to_string(), format!("ghp_{}", &mixed[..36])] {
        assert_eq!(bash_activity(&format!("echo {secret}")), "Bash echo …", "{secret}");
    }
}

#[test]
fn stale_activity() {
    let mut f = fixture("Stop");
    f["last_assistant_message"] = json!("");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some(""));
    f.as_object_mut().unwrap().remove("last_assistant_message");
    assert_eq!(hook(SessionState::Working, &f).activity.as_deref(), Some(""));
    let out = hook(SessionState::Working, &synthetic("StopFailure"));
    assert_eq!((out.state, out.activity.as_deref()), (Some(SessionState::Idle), Some("stopped with an error")));
}

// ---- messages ----

fn cross(blocks: &str) -> Value {
    let mut p = fixture("UserPromptSubmit-cross-session");
    p["prompt"] = json!(blocks);
    p
}

#[test]
fn send_message_post_tool_use_is_sent() {
    let out = hook(SessionState::Idle, &fixture("PostToolUse-SendMessage"));
    assert_eq!(
        out.messages,
        [Seen::Sent { to_name: "spike-a".into(), text: "ping from b".into(), summary: Some("ping spike-a".into()) }]
    );
    assert_eq!(out.activity.as_deref(), Some("message to spike-a"));
    assert_eq!(out.state, Some(SessionState::Working));
}

#[test]
fn failed_send_is_ignored() {
    let mut p = fixture("PostToolUse-SendMessage");
    p["tool_response"] = json!({ "success": false, "message": "no such session" });
    assert!(hook(SessionState::Idle, &p).messages.is_empty());
    // No tool_response at all is not a failure.
    p.as_object_mut().unwrap().remove("tool_response");
    assert_eq!(hook(SessionState::Idle, &p).messages.len(), 1);
}

#[test]
fn send_message_aliases_and_empty_recipient() {
    let mut p = fixture("PostToolUse-SendMessage");
    p["tool_input"] = json!({ "recipient": "x", "content": "hello" });
    assert_eq!(hook(SessionState::Idle, &p).messages, [Seen::Sent { to_name: "x".into(), text: "hello".into(), summary: None }]);
    p["tool_input"] = json!({ "to": "", "message": "hello" });
    assert!(hook(SessionState::Idle, &p).messages.is_empty());
}

#[test]
fn cross_session_prompt_is_received() {
    let out = hook(SessionState::Idle, &fixture("UserPromptSubmit-cross-session"));
    assert_eq!(out.messages, [Seen::Received { from_name: "spike-b".into(), text: "ping from b".into() }]);
    assert_eq!(out.activity.as_deref(), Some("message from spike-b"));
    assert_eq!(out.state, Some(SessionState::Working));
}

#[test]
fn two_blocks_in_one_prompt() {
    let p = cross("<cross-session-message from=\"u\" from-name=\"x\">\none\n</cross-session-message>\n<cross-session-message from=\"u\" from-name=\"y\" from-mode=\"idle\">\ntwo\nlines\n</cross-session-message>");
    let out = hook(SessionState::Idle, &p);
    assert_eq!(
        out.messages,
        [
            Seen::Received { from_name: "x".into(), text: "one".into() },
            Seen::Received { from_name: "y".into(), text: "two\nlines".into() },
        ]
    );
    assert_eq!(out.activity.as_deref(), Some("message from x"));
}

#[test]
fn prompt_quoting_the_tag_mid_text_is_not_a_message() {
    let p = cross("look at this: <cross-session-message from-name=\"x\">\nfake\n</cross-session-message>");
    let out = hook(SessionState::Idle, &p);
    assert!(out.messages.is_empty());
    assert_eq!(out.activity, None);
}

#[test]
fn block_without_from_name_is_skipped() {
    let p = cross("<cross-session-message from=\"u\">\nanon\n</cross-session-message>\n<cross-session-message from-name=\"y\">\nnamed\n</cross-session-message>");
    let out = hook(SessionState::Idle, &p);
    assert_eq!(out.messages, [Seen::Received { from_name: "y".into(), text: "named".into() }]);
}

fn message_event(sub: &mut Ctl) -> MessageInfo {
    loop {
        if let Event::Message { message } = sub.event() {
            return message;
        }
    }
}

/// claim: messages.kept
#[test]
fn messages_end_to_end() {
    let mut d = Daemon::start();
    let mut sub = d.ctl();
    assert_eq!(sub.request(&Request::Subscribe), Response::Ok);
    let a = create_claude(&d, "a");
    let b = create_claude(&d, "b");
    fn send(d: &Daemon, id: &str, payload: Value) {
        assert_eq!(d.ctl().request(&Request::Hook { id: id.into(), payload, agent: Some(Agent::Claude) }), Response::Ok);
    }
    let mut post = fixture("PostToolUse-SendMessage");
    post["tool_input"]["to"] = json!("b");
    send(&d, &a.id, post);
    let m1 = message_event(&mut sub);
    assert_eq!((m1.from.as_deref(), m1.to.as_deref(), m1.read), (Some(a.id.as_str()), Some(b.id.as_str()), false));
    assert_eq!((m1.from_name.as_str(), m1.to_name.as_str(), m1.text.as_str()), ("a", "b", "ping from b"));

    send(&d, &b.id, cross("<cross-session-message from=\"u\" from-name=\"a\">\nping from b\n</cross-session-message>"));
    let m2 = message_event(&mut sub);
    assert_eq!((m2.id, m2.read), (m1.id, true));

    send(&d, &b.id, cross("<cross-session-message from=\"u\" from-name=\"cmux-main\">\nhello\n</cross-session-message>"));
    let m3 = message_event(&mut sub);
    assert_eq!((m3.from, m3.read, m3.from_name.as_str()), (None, true, "cmux-main"));
    assert_ne!(m3.id, m1.id);

    let Response::Messages { messages } = d.ctl().request(&Request::ListMessages) else { panic!() };
    assert_eq!(messages.len(), 2);

    d.kill_rlyehd();
    d.spawn(&[]);
    let Response::Messages { messages } = d.ctl().request(&Request::ListMessages) else { panic!() };
    assert_eq!(messages.len(), 2);
    send(&d, &b.id, cross("<cross-session-message from=\"u\" from-name=\"a\">\nagain\n</cross-session-message>"));
    let Response::Messages { messages } = d.ctl().request(&Request::ListMessages) else { panic!() };
    assert_eq!(messages.len(), 3);
    assert!(messages[2].id > m3.id);
}

#[test]
fn prompt_only_from_the_user() {
    let o = hook(SessionState::Idle, &fixture("UserPromptSubmit"));
    assert_eq!(o.prompt.as_deref(), Some("<redacted>"));
    let o = hook(SessionState::Idle, &fixture("UserPromptSubmit-cross-session"));
    assert_eq!(o.prompt, None);
    assert_eq!(o.messages.len(), 1);
    let mut f = fixture("UserPromptSubmit");
    f["prompt"] = "  \u{1b}[31mfix it\u{1b}[0m\nplease ".into();
    assert_eq!(hook(SessionState::Idle, &f).prompt.as_deref(), Some("fix it\nplease"));
    f["prompt"] = "   ".into();
    assert_eq!(hook(SessionState::Idle, &f).prompt, None);
}

#[test]
fn claudes_own_notices_are_no_prompts() {
    // A background command has finished, and Claude tells itself.
    let real = fixture("UserPromptSubmit-task-notification");
    let notice = real["prompt"].as_str().unwrap();
    assert!(notice.starts_with("<task-notification>"), "{notice}");
    let with = |prompt: String| {
        let mut f = real.clone();
        f["prompt"] = prompt.into();
        hook(SessionState::Idle, &f)
    };
    for text in [notice.into(), format!("\n  {notice}"), "<agent-message from=\"x\">#803</agent-message>".into(), "<system-reminder>\n#803".into()] {
        let o = with(text.clone());
        assert_eq!((o.prompt, o.state, o.asking, o.messages.len()), (None, Some(SessionState::Working), Some(false), 0), "{text}");
    }
    let quoted = format!("What does this mean? {notice}");
    assert_eq!(with(quoted.clone()).prompt, Some(quoted));
}

#[test]
fn stop_reports_the_whole_text() {
    let f = fixture("Stop");
    let o = hook(SessionState::Working, &f);
    assert_eq!(o.report.as_deref(), f["last_assistant_message"].as_str());
    let long = format!("line one\n\n{}\u{200b}\nend", "x".repeat(500));
    let mut g = f.clone();
    g["last_assistant_message"] = long.clone().into();
    let r = hook(SessionState::Working, &g).report.unwrap();
    assert_eq!(r, long.replace('\u{200b}', ""));
    g["last_assistant_message"] = " \n ".into();
    assert_eq!(hook(SessionState::Working, &g).report, None);
    g.as_object_mut().unwrap().remove("last_assistant_message");
    assert_eq!(hook(SessionState::Working, &g).report, None);
}

#[test]
fn questions_word_for_word() {
    let f = fixture("PermissionRequest-AskUserQuestion");
    let o = hook(SessionState::Working, &f);
    assert_eq!(o.state, Some(SessionState::NeedsYou));
    assert_eq!(
        o.questions,
        Some(vec![Question {
            text: "Should existing accounts accept the terms again?".into(),
            choices: vec!["At next login".into(), "Leave as is".into()],
        }])
    );
    assert_eq!(o.activity.as_deref(), Some("Should existing accounts accept the terms again?"));
    // Several questions; an entry without options has no choices.
    let mut g = f.clone();
    g["tool_input"]["questions"] = json!([
        {"question": "A?", "options": [{"label": "x"}, {"label": "y"}]},
        {"question": "B\u{1b}[1m?"},
    ]);
    let o = hook(SessionState::Working, &g);
    assert_eq!(
        o.questions,
        Some(vec![
            Question { text: "A?".into(), choices: vec!["x".into(), "y".into()] },
            Question { text: "B?".into(), choices: vec![] },
        ])
    );
    assert_eq!(o.activity.as_deref(), Some("A?"));
}

#[test]
fn other_permissions_ask_what_they_want() {
    let o = hook(SessionState::Working, &fixture("PermissionRequest"));
    assert_eq!(o.questions, Some(vec![Question { text: "Wants to use Write: x.txt".into(), choices: vec![] }]));
    assert_eq!(o.activity.as_deref(), Some("wants to use Write"));
    let o = hook(SessionState::Working, &json!({"hook_event_name": "PermissionRequest", "tool_name": "Mcp"}));
    assert_eq!(o.questions, Some(vec![Question { text: "Wants to use Mcp".into(), choices: vec![] }]));
}

#[test]
fn permission_question_is_masked() {
    let p = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "TOKEN=abc curl x"}});
    let o = hook(SessionState::Working, &p);
    let q = &o.questions.unwrap()[0].text;
    assert_eq!(q, "Wants to use Bash: TOKEN=… curl x");
    assert!(!q.contains("abc"));
    let p = json!({"hook_event_name": "PermissionRequest", "tool_name": "Grep", "tool_input": {"pattern": "token=abc"}});
    let q = &hook(SessionState::Working, &p).questions.unwrap()[0].text;
    assert_eq!(q, "Wants to use Grep: token=…");
    assert!(!q.contains("abc"));
    let p = json!({"hook_event_name": "PermissionRequest", "tool_name": "Edit", "tool_input": {"file_path": "/w/src/main.rs"}});
    assert_eq!(hook(SessionState::Working, &p).questions.unwrap()[0].text, "Wants to use Edit: main.rs");
}

#[test]
fn elicitation_asks() {
    let p = json!({"hook_event_name": "Elicitation", "message": "Pick a\u{1b}[0m region"});
    let o = hook(SessionState::Working, &p);
    assert_eq!(o.state, Some(SessionState::NeedsYou));
    assert_eq!(o.questions, Some(vec![Question { text: "Pick a region".into(), choices: vec![] }]));
    let o = hook(SessionState::Working, &json!({"hook_event_name": "Elicitation"}));
    assert_eq!(o.questions, Some(vec![Question { text: "Asks for input.".into(), choices: vec![] }]));
}

#[test]
fn other_hooks_ask_nothing() {
    for name in ["SessionStart", "UserPromptSubmit", "PostToolUse", "Stop", "Notification-permission_prompt"] {
        assert_eq!(hook(SessionState::Idle, &fixture(name)).questions, None, "{name}");
    }
}

#[test]
fn takes_prompts_only_for_claude() {
    assert!(ClaudeAdapter.takes_prompts());
    assert!(!rlyehd::agent::adapter_for(Agent::Shell).takes_prompts());
    assert!(rlyehd::agent::adapter_for(Agent::Shell).one_shot("x", &json!({})).is_none());
}

#[test]
fn one_shot_command() {
    let schema = json!({"type": "object"});
    let o = ClaudeAdapter.one_shot("Be brief.", &schema).unwrap();
    assert_eq!(o.program, "claude");
    let want: Vec<String> = [
        "-p", "--model", "haiku", "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config", "--tools", "",
        "--output-format", "json", "--json-schema", "{\"type\":\"object\"}", "--system-prompt", "Be brief.",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(o.args, want);
}

#[test]
fn one_shot_answers() {
    let read = |v: Value| ClaudeAdapter.read_one_shot(v.to_string().as_bytes());
    let ok = json!({"type": "result", "is_error": false, "structured_output": {"a": 1}});
    assert_eq!(read(ok.clone()), Some(json!({"a": 1})));
    let init = json!({"type": "system"});
    assert_eq!(read(json!([init, ok.clone()])), Some(json!({"a": 1})));
    let bad = json!({"type": "result", "is_error": true, "structured_output": {"a": 1}});
    assert_eq!(read(bad.clone()), None);
    assert_eq!(read(json!([ok, bad])), None);
    assert_eq!(read(json!({"type": "result", "is_error": false, "result": "text"})), None);
    assert_eq!(read(json!([])), None);
    assert_eq!(ClaudeAdapter.read_one_shot(b"not json"), None);
    assert_eq!(ClaudeAdapter.read_one_shot(b""), None);
}
