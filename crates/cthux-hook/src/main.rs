//! `cthux-hook`: forwards one agent event to rlyehd.
//!
//! Modes (argv):
//! - none: a hook payload on stdin, no agent named (Plan-2 sessions);
//! - `hook <agent>`: a hook payload on stdin;
//! - `event <agent> <event> [<cwd>]`: builds the payload itself, never reads stdin;
//! - `started <agent>`: an agent started in the session;
//! - `ask …`: the command `cthux` (see `ask`).
//!
//! A payload from stdin also gets `$CTHUX_TOLD`, if set, as `cthux_told`:
//! what the agent was told at its start.
//!
//! But for `ask`, it runs inside an agent's hook or a shell prompt, so it never prints
//! anything (stdout and stderr stay empty, even on errors and panics) and
//! always exits 0, within 300 ms (100 ms for `event` and `started`). A dialog
//! is the exception: `hold` waits for the user, and prints their decision.

mod ask;
mod hold;

use cthux_proto::{Agent, Layout, Request};
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const MAX_STDIN: u64 = 64 * 1024 * 1024;
const MAX_STRING: usize = 16 * 1024;
const MAX_FIELD: usize = 256 * 1024;
const BUDGET: Duration = Duration::from_millis(300);
const QUICK_BUDGET: Duration = Duration::from_millis(100);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(("ask", rest)) = args.split_first().map(|(a, rest)| (a.as_str(), rest)) {
        std::process::exit(ask::run(rest));
    }
    std::panic::set_hook(Box::new(|_| {}));
    let Some(id) = std::env::var("CTHUX_SESSION_ID").ok().filter(|s| !s.is_empty()) else {
        return;
    };
    let Some((budget, build)) = parse(&args) else {
        return;
    };
    let began = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    // The send runs on its own thread so a stuck socket cannot hold the caller up.
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match build(id) {
            Some(Request::Hook { id, payload, agent: Some(agent) }) if hold::is_dialog(&payload) => {
                let _ = tx.send(Step::Waits);
                hold::run(id, agent, payload);
            }
            Some(mut req) => {
                if let Request::Hook { payload, .. } = &mut req {
                    trim(payload);
                }
                send(&req, budget);
            }
            None => {}
        }));
        let _ = tx.send(Step::Done);
    });
    if let Ok(Step::Waits) = rx.recv_timeout(budget.saturating_sub(began.elapsed())) {
        let _ = rx.recv();
    }
    std::process::exit(0);
}

enum Step {
    /// It is a dialog, and takes as long as the user does.
    Waits,
    Done,
}

type Build = Box<dyn FnOnce(String) -> Option<Request> + Send>;

fn parse(args: &[String]) -> Option<(Duration, Build)> {
    let agent = |s: &str| serde_json::from_value::<Agent>(Value::String(s.into())).ok();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] => Some((BUDGET, Box::new(|id| hook(id, None)))),
        ["hook", ag] => {
            let ag = agent(ag)?;
            Some((BUDGET, Box::new(move |id| hook(id, Some(ag)))))
        }
        ["event", ag, event, rest @ ..] if rest.len() <= 1 => {
            let ag = agent(ag)?;
            let mut payload = serde_json::json!({ "hook_event_name": event });
            if let Some(cwd) = rest.first() {
                payload["cwd"] = Value::String((*cwd).into());
            }
            Some((QUICK_BUDGET, Box::new(move |id| Some(Request::Hook { id, payload, agent: Some(ag) }))))
        }
        ["started", ag] => {
            let ag = agent(ag)?;
            Some((QUICK_BUDGET, Box::new(move |id| Some(Request::AgentStarted { id, agent: ag }))))
        }
        _ => None,
    }
}

fn hook(id: String, agent: Option<Agent>) -> Option<Request> {
    let mut input = Vec::new();
    std::io::stdin().take(MAX_STDIN).read_to_end(&mut input).ok()?;
    let mut payload = serde_json::from_slice::<Value>(&input).ok()?;
    mark_input(&mut payload);
    if let (Value::Object(map), Ok(told)) = (&mut payload, std::env::var("CTHUX_TOLD")) {
        map.insert("cthux_told".into(), told.into());
    }
    Some(Request::Hook { id, payload, agent })
}

/// Adds `cthux_input`, which tells the calls of one tool apart: the reports
/// of a dialog and of the tool it was about are cut differently.
fn mark_input(payload: &mut Value) {
    let field = |key: &str| payload.get(key).and_then(Value::as_str);
    if !matches!(field("hook_event_name"), Some("PermissionRequest" | "PostToolUse" | "PostToolUseFailure")) {
        return;
    }
    let Some(input) = payload.get("tool_input") else { return };
    // The answers are added to it later.
    let input = if field("tool_name") == Some("AskUserQuestion") { &input["questions"] } else { input };
    let mut hash = std::hash::DefaultHasher::new();
    input.to_string().hash(&mut hash);
    let mark = format!("{:016x}", hash.finish());
    payload["cthux_input"] = mark.into();
}

/// Cuts long strings, then nulls fields that are still too big. An object
/// that is too big is searched for its oversized members first, so one huge
/// `tool_response.structuredPatch` does not take the whole `tool_response` along.
fn trim(v: &mut Value) {
    cut_strings(v);
    shrink(v);
}

fn shrink(v: &mut Value) {
    let Value::Object(map) = v else { return };
    for field in map.values_mut() {
        if serde_json::to_vec(field).map_or(true, |b| b.len() > MAX_FIELD) {
            if field.is_object() {
                shrink(field);
                if serde_json::to_vec(field).map_or(true, |b| b.len() > MAX_FIELD) {
                    *field = Value::Null;
                }
            } else {
                *field = Value::Null;
            }
        }
    }
}

fn cut_strings(v: &mut Value) {
    match v {
        Value::String(s) if s.len() > MAX_STRING => {
            let mut end = MAX_STRING;
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            s.truncate(end);
            s.push('…');
        }
        Value::Array(a) => a.iter_mut().for_each(cut_strings),
        Value::Object(m) => m.values_mut().for_each(cut_strings),
        _ => {}
    }
}

fn send(req: &Request, budget: Duration) {
    let Ok(mut line) = serde_json::to_vec(req) else {
        return;
    };
    line.push(b'\n');
    let Ok(mut s) = UnixStream::connect(Layout::from_env().control_socket()) else {
        return;
    };
    let _ = s.set_write_timeout(Some(budget));
    let _ = s.write_all(&line);
}
