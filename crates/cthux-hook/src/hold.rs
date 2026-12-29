//! A report of a dialog: waits until the user has decided in the app, or the
//! dialog is over, and prints the decision for the agent.

use crate::{send, trim, BUDGET};
use cthux_proto::{Agent, Layout, Request, Response};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

/// Bytes of a request that goes uncut: the user may only allow what they
/// can read in full.
const MAX_WHOLE: usize = 1024 * 1024;

pub fn is_dialog(payload: &Value) -> bool {
    payload.get("hook_event_name").and_then(Value::as_str) == Some("PermissionRequest")
}

/// Sends the report, and prints what comes back. Without a decision it
/// prints nothing: the agent's own dialog counts then.
pub fn run(id: String, agent: Agent, mut payload: Value) {
    if payload.to_string().len() > MAX_WHOLE {
        trim(&mut payload);
        payload["cthux_cut"] = true.into();
    }
    let hold = Request::HoldDialog { id: id.clone(), payload: payload.clone(), agent: Some(agent) };
    match ask(&hold) {
        Some(Response::DialogOutput { output: Some(output) }) => {
            let _ = writeln!(std::io::stdout(), "{output}");
        }
        // A service from before this knows only the plain report.
        Some(Response::Error { .. }) => {
            trim(&mut payload);
            send(&Request::Hook { id, payload, agent: Some(agent) }, BUDGET);
        }
        _ => {}
    }
}

/// The answer, however long it takes; `None` if the connection ends first.
fn ask(req: &Request) -> Option<Response> {
    let mut line = serde_json::to_vec(req).ok()?;
    line.push(b'\n');
    let mut s = UnixStream::connect(Layout::from_env().control_socket()).ok()?;
    s.write_all(&line).ok()?;
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).ok()?;
    serde_json::from_str(&answer).ok()
}
