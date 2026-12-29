//! The command `cthux`: an orchestrator marks a session below it as done, or
//! closes it, and any session registers its questions to the user. rlyehd
//! decides whether it may.

use cthux_proto::{AskedQuestion, Layout, Request, Response};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// A close takes as long as the session's processes need to end: 8 s at most.
const LIMIT: Duration = Duration::from_secs(30);
const USAGE: &str = "Usage:
  cthux done NAME
  cthux done --off NAME
  cthux close NAME
  cthux ask \"QUESTION\"
  cthux ask --for NAME [--anyway] \"QUESTION\"
  cthux ready \"WHAT\" \"STEP\"…
  cthux answered NUMBER…
  cthux questions";

/// What to print once it was done.
enum Done<'a> {
    Line(String),
    /// A question, about this session.
    Registered(Option<&'a str>),
    Ready,
    Closed,
    Listed,
}

/// Asks rlyehd and prints what came of it; the exit code.
pub fn run(args: &[String]) -> i32 {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let by = std::env::var("CTHUX_SESSION_ID").unwrap_or_default();
    let Some((req, done)) = request(&args, by.clone()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if by.is_empty() {
        return refused("This works only in a session of cthux.");
    }
    match (answer(&req), done) {
        (Some(Response::Ok), Done::Line(line)) => println!("{line}"),
        (Some(Response::Asked { number: Some(number), mut open }), Done::Registered(about)) => {
            let about = about.map(|name| format!(", about {name}")).unwrap_or_default();
            println!("Question {number} is registered{about}.");
            open.retain(|q| q.number != number);
            list(&open);
        }
        (Some(Response::Asked { number: Some(number), mut open }), Done::Ready) => {
            if open.iter().any(|q| q.number == number && q.steps.is_empty()) {
                return refused("The service of cthux is older and registered this as a question, without its steps.");
            }
            println!("Ready to try: {number} is registered.");
            open.retain(|q| q.number != number);
            list(&open);
        }
        (Some(Response::Asked { open, .. }), Done::Closed) => {
            println!("Closed.");
            list(&open);
        }
        (Some(Response::Asked { open, .. }), Done::Listed) if open.is_empty() => println!("No open questions."),
        (Some(Response::Asked { open, .. }), Done::Listed) => list(&open),
        (Some(Response::Error { message, .. }), _) => return refused(&message),
        _ => return refused("The service of cthux doesn't answer."),
    }
    0
}

/// What session `by` asks rlyehd for with `args`; none: they are wrong.
fn request<'a>(args: &[&'a str], by: String) -> Option<(Request, Done<'a>)> {
    // Else `cthux ask --help` would register a question.
    let word = |s: &str| !s.starts_with('-');
    let child = |name: &str, done: bool, by| Request::MarkChild { by, name: name.into(), done };
    let ask = |by, text: &str, about: Option<&str>, anyway| Request::AskUser { by, text: text.into(), about: about.map(Into::into), anyway, steps: vec![] };
    Some(match *args {
        ["done", name] if word(name) => (child(name, true, by), Done::Line(format!("{name} is marked as done."))),
        ["done", "--off", name] if word(name) => (child(name, false, by), Done::Line(format!("{name} isn't marked as done any more."))),
        ["close", name] if word(name) => (Request::CloseChild { by, name: name.into() }, Done::Line(format!("{name} is closed."))),
        ["ask", text] if word(text) => (ask(by, text, None, false), Done::Registered(None)),
        ["ask", "--for", name, text] if !name.is_empty() && word(name) && word(text) => {
            (ask(by, text, Some(name), false), Done::Registered(Some(name)))
        }
        ["ask", "--for", name, "--anyway", text] if !name.is_empty() && word(name) && word(text) => {
            (ask(by, text, Some(name), true), Done::Registered(Some(name)))
        }
        ["ready", text, ref steps @ ..] if word(text) && !steps.is_empty() => {
            let steps = steps.iter().map(|s| s.to_string()).collect();
            (Request::AskUser { by, text: text.into(), about: None, anyway: false, steps }, Done::Ready)
        }
        ["answered", ref numbers @ ..] if !numbers.is_empty() => {
            let numbers = numbers.iter().map(|n| n.parse().ok()).collect::<Option<_>>()?;
            (Request::CloseAsked { by, numbers }, Done::Closed)
        }
        ["questions"] => (Request::ListAsked { by }, Done::Listed),
        _ => return None,
    })
}

fn list(open: &[AskedQuestion]) {
    for q in open {
        let about = q.about_name.as_ref().map(|name| format!("({name}) ")).unwrap_or_default();
        let ready = if q.steps.is_empty() { "" } else { "ready to try: " };
        println!("  {} {about}{ready}{}", q.number, q.text);
    }
}

fn refused(why: &str) -> i32 {
    eprintln!("cthux: {why}");
    1
}

fn answer(req: &Request) -> Option<Response> {
    let mut s = UnixStream::connect(Layout::from_env().control_socket()).ok()?;
    s.set_read_timeout(Some(LIMIT)).ok()?;
    s.set_write_timeout(Some(LIMIT)).ok()?;
    let mut line = serde_json::to_vec(req).ok()?;
    line.push(b'\n');
    s.write_all(&line).ok()?;
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).ok()?;
    serde_json::from_str(&answer).ok()
}
