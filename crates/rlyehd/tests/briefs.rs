//! Issues and briefs through a real `rlyehd`: sessions of a stub `claude`
//! that logs what is typed into them, a stub `gh` that answers from files,
//! and a stub of the helper that talks to Apple's model.

mod common;

use common::{contains, wait_for, Ctl, Daemon, T};
use cthux_proto::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Long enough for something unwanted to show.
const A_WHILE: Duration = Duration::from_millis(500);

/// An issue as the stub `gh` tells it.
struct Issue {
    n: u32,
    title: &'static str,
    body: &'static str,
    open: bool,
    parent: Option<u32>,
    /// Closed ones, all.
    subs: (u32, u32),
}

const HERO: Issue = Issue { n: 858, title: "Landing page", body: "A public page for new customers.", open: true, parent: None, subs: (0, 0) };
const ORDERS: Issue = Issue { n: 803, title: "Admin orders", body: "The orders in the admin.", open: true, parent: Some(811), subs: (0, 0) };
const TYPES: Issue = Issue { n: 804, title: "Customer types", body: "What a customer can be.", open: true, parent: Some(811), subs: (0, 0) };
const REDESIGN: Issue = Issue { n: 811, title: "Redesign", body: "Everything in the new look.", open: true, parent: None, subs: (8, 12) };

/// A daemon with a workspace `shop` in a repository of the GitHub project
/// `o/r`, and the stubs of `tests/fixtures/stubs`. They read from and log to
/// the folder `lab` in its home:
/// - `gh/<n>.json`, `gh/list.json`: the answers; `gh/calls`: a line for each
///   call (the number or `list`); `gh/hang`: calls wait while it exists
///   (`gh/hang-2`: the second one; `gh/811.json-hang`: those for #811);
///   `gh/exit`: calls fail with that code;
/// - `typed-<session>`: what was typed, byte for byte (Return is `\r`);
/// - `prompt-<session>`: the prompt it was launched with;
/// - `apple-calls`, `claude-calls`: a line for each part written;
///   `apple-hang`, `claude-hang`: they wait while it exists; `apple-fails`,
///   `claude-fails`: nothing gets written; `apple-problem`: why the model
///   can't be used; `material`: what the last writer got.
struct Lab {
    d: Daemon,
    shop: WorkspaceInfo,
}

impl Lab {
    fn start() -> Lab {
        Lab::start_with(&[], |_| {})
    }

    /// `prepare` gets the lab's folder before rlyehd starts.
    fn start_with(env: &[(&str, &str)], prepare: impl FnOnce(&Path)) -> Lab {
        let stubs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs");
        let helper = stubs.join("cthux-brief").display().to_string();
        // Under load the 5 s startup deadline could beat `SessionStart`.
        let mut all = vec![("CTHUX_BRIEF_BIN", helper.as_str()), ("CTHUX_STARTUP_DEADLINE_MS", "600000")];
        all.extend_from_slice(env);
        let d = Daemon::start_prepared(&all, |d| {
            for stub in ["gh", "claude"] {
                std::os::unix::fs::symlink(stubs.join(stub), d.stubs().join(stub)).unwrap();
            }
            // Only the stubs and the system: never a real `gh` or `claude`.
            let path = format!("path=('{}' /usr/bin /bin /usr/sbin /sbin)\n", d.stubs().display());
            std::fs::write(d.zdot().join(".zprofile"), path).unwrap();
            let lab = d.home.0.join("lab");
            std::fs::create_dir_all(lab.join("gh")).unwrap();
            prepare(&lab);
        });
        let repo = d.home.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [&["init", "-q", "."][..], &["remote", "add", "origin", "git@github.com:o/r.git"]] {
            let st = Command::new("git").args(args).current_dir(&repo).env("HOME", d.home.0.join("h")).status().unwrap();
            assert!(st.success(), "git {args:?}");
        }
        let shop = match d.ctl().request(&Request::CreateWorkspace { name: "shop".into(), folder: repo }) {
            Response::WorkspaceCreated { workspace } => workspace,
            r => panic!("create workspace: {r:?}"),
        };
        Lab { d, shop }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.d.home.0.join("lab").join(name)
    }

    fn touch(&self, name: &str) {
        std::fs::write(self.path(name), "").unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.path(name)).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn lines(&self, name: &str) -> Vec<String> {
        self.read(name).lines().map(str::to_string).collect()
    }

    /// In place at once: a `gh` that runs reads the old or the new one.
    fn issue(&self, i: &Issue) {
        let v = json!({ "data": { "repository": { "issue": {
            "number": i.n,
            "title": i.title,
            "url": format!("https://github.com/o/r/issues/{}", i.n),
            "state": if i.open { "OPEN" } else { "CLOSED" },
            "body": i.body,
            "parent": i.parent.map(|n| json!({ "number": n })),
            "subIssuesSummary": { "completed": i.subs.0, "total": i.subs.1 },
        } } } });
        std::fs::write(self.path("gh/new"), v.to_string()).unwrap();
        std::fs::rename(self.path("gh/new"), self.path(&format!("gh/{}.json", i.n))).unwrap();
    }

    /// The sub-issues of issue `n`.
    fn subs(&self, n: u32, subs: &[&Issue]) {
        let nodes: Vec<Value> = subs
            .iter()
            .map(|i| {
                json!({
                    "number": i.n, "title": i.title, "url": format!("https://github.com/o/r/issues/{}", i.n),
                    "state": if i.open { "OPEN" } else { "CLOSED" }, "body": i.body, "updatedAt": "2026-12-01T10:00:00Z",
                    "parent": { "number": n }, "repository": { "nameWithOwner": "o/r" },
                    "subIssuesSummary": { "completed": i.subs.0, "total": i.subs.1 },
                })
            })
            .collect();
        let v = json!({ "data": { "repository": { "issue": { "repository": { "nameWithOwner": "o/r" }, "subIssues": { "nodes": nodes } } } } });
        std::fs::write(self.path(&format!("gh/subs-{n}.json")), v.to_string()).unwrap();
    }

    fn list_subs(&self, key: &str) -> SubIssueList {
        match self.d.ctl().request(&Request::ListSubIssues { workspace: self.shop.id.clone(), key: key.into() }) {
            Response::SubIssues { list } => list,
            r => panic!("list sub-issues: {r:?}"),
        }
    }

    fn drop_sub_briefs(&self) {
        self.ok(Request::DropSubBriefs { workspace: self.shop.id.clone() });
    }

    fn create(&self, name: &str, agent: Agent, workspace: Option<&str>, parent: Option<&str>) -> SessionInfo {
        let req = Request::Create {
            name: name.into(),
            agent,
            cwd: "/tmp".into(),
            workspace: workspace.map(Into::into),
            parent: parent.map(Into::into),
            position: None,
            orchestrator: false,
            answers: false,
            instructions: None,
        };
        match self.d.ctl().request(&req) {
            Response::Created { session } => session,
            r => panic!("create {name}: {r:?}"),
        }
    }

    /// A Claude session in `workspace` whose stub waits for input.
    fn starting(&self, name: &str, workspace: Option<&str>, parent: Option<&str>) -> String {
        let s = self.create(name, Agent::Claude, workspace, parent);
        wait_for("claude to start", || self.path(&format!("typed-{name}")).exists());
        s.id
    }

    /// One in the shop that is ready for a prompt.
    fn claude(&self, name: &str) -> String {
        self.child(name, None)
    }

    fn child(&self, name: &str, parent: Option<&str>) -> String {
        let id = self.starting(name, Some(&self.shop.id), parent);
        self.hook(&id, json!({ "hook_event_name": "SessionStart", "source": "startup" }));
        id
    }

    /// One created in a folder of the repository. rlyehd doesn't hear that
    /// Claude has started in it (`started_in`).
    fn created_in(&self, name: &str, agent: Agent, folder: &str) -> String {
        let cwd = self.shop.folder.join(folder);
        std::fs::create_dir_all(&cwd).unwrap();
        let req = Request::Create { name: name.into(), agent, cwd, workspace: Some(self.shop.id.clone()), parent: None, position: None, orchestrator: false, answers: false, instructions: None };
        match self.d.ctl().request(&req) {
            Response::Created { session } => session.id,
            r => panic!("create {name}: {r:?}"),
        }
    }

    fn started_in(&self, id: &str, folder: &str) {
        let cwd = self.shop.folder.join(folder);
        self.hook(id, json!({ "hook_event_name": "SessionStart", "source": "startup", "cwd": cwd }));
    }

    /// The test answers at the session's socket from now on, for new
    /// connections; what runs in the session stays.
    fn replace_holder(&self, id: &str) -> UnixListener {
        let sock = self.d.layout().holder_socket(id);
        std::fs::remove_file(&sock).unwrap();
        UnixListener::bind(&sock).unwrap()
    }

    /// As if the issues in the briefs had last been read long ago. Restarts
    /// rlyehd.
    fn age_reads(&mut self) {
        self.d.kill_rlyehd();
        let file = self.d.layout().briefs_file();
        let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for entry in v["entries"].as_object_mut().unwrap().values_mut() {
            for known in ["issue", "suggestion"] {
                if entry[known].is_object() {
                    entry[known]["read_at"] = 1.into();
                }
            }
        }
        std::fs::write(&file, v.to_string()).unwrap();
        self.d.spawn(&[]);
    }

    /// Kills what runs in the session.
    fn end(&self, id: &str) {
        let meta: HolderMeta = serde_json::from_slice(&std::fs::read(self.d.layout().holder_meta(id)).unwrap()).unwrap();
        // Never 0, 1 or a negative pid (a group, or every process).
        let pid = i32::try_from(meta.child_pid).ok().filter(|p| *p > 1).unwrap();
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }

    fn typed(&self, name: &str) -> String {
        self.read(&format!("typed-{name}"))
    }

    fn hook(&self, id: &str, payload: Value) {
        let req = Request::Hook { id: id.into(), payload, agent: None };
        assert_eq!(self.d.ctl().request(&req), Response::Ok);
    }

    fn prompt(&self, id: &str, text: &str) {
        self.hook(id, json!({ "hook_event_name": "UserPromptSubmit", "prompt": text }));
    }

    fn stop(&self, id: &str, text: &str) {
        self.hook(id, json!({ "hook_event_name": "Stop", "last_assistant_message": text }));
    }

    fn used_a_tool(&self, id: &str) {
        self.hook(id, json!({ "hook_event_name": "PostToolUse", "tool_name": "Read", "tool_input": { "file_path": "/w/x" } }));
    }

    fn send_message(&self, id: &str, to: &str, text: &str) {
        let input = json!({ "to": to, "message": text });
        self.hook(id, json!({ "hook_event_name": "PostToolUse", "tool_name": "SendMessage", "tool_input": input, "tool_response": { "success": true } }));
    }

    /// Into a folder of the repository.
    fn move_to(&self, id: &str, folder: &str) {
        self.hook(id, json!({ "hook_event_name": "CwdChanged", "new_cwd": self.shop.folder.join(folder) }));
    }

    fn drop_issue(&self, id: &str, key: &str) -> Response {
        self.d.ctl().request(&Request::StartIssue { id: id.into(), key: key.into(), unsent: false, replace: None })
    }

    fn ok(&self, req: Request) {
        assert_eq!(self.d.ctl().request(&req), Response::Ok, "{req:?}");
    }

    /// What the sidebar does every two minutes.
    fn list_issues(&self, issues: &[&Issue], more: bool) -> IssueList {
        std::fs::write(self.path("gh/list.json"), list_page(issues, more)).unwrap();
        match self.d.ctl().request(&Request::ListIssues { workspace: self.shop.id.clone(), asked: false }) {
            Response::Issues { list } => list,
            r => panic!("list issues: {r:?}"),
        }
    }

    fn briefs(&self) -> Vec<BriefInfo> {
        match self.d.ctl().request(&Request::ListBriefs) {
            Response::Briefs { briefs } => briefs,
            r => panic!("list briefs: {r:?}"),
        }
    }

    fn brief(&self, id: &str) -> Option<BriefInfo> {
        self.briefs().into_iter().find(|b| b.session == id)
    }

    /// The session's brief once it is as `want` says.
    fn brief_when(&self, id: &str, what: &str, want: impl Fn(&BriefInfo) -> bool) -> BriefInfo {
        let mut found = None;
        wait_for(what, || {
            found = self.brief(id).filter(|b| want(b));
            found.is_some()
        });
        found.unwrap()
    }

    fn settings(&self) -> BriefSettings {
        match self.d.ctl().request(&Request::GetBriefSettings) {
            Response::BriefSettings { settings } => settings,
            r => panic!("brief settings: {r:?}"),
        }
    }

    fn subscribe(&self) -> Ctl {
        let mut c = self.d.ctl();
        c.subscribe();
        c
    }
}

fn key(b: &BriefInfo) -> Option<&str> {
    b.issue.as_ref().map(|i| i.key.as_str())
}

fn suggested(b: &BriefInfo) -> Option<&str> {
    b.suggestion.as_ref().map(|s| s.issue.key.as_str())
}

fn so_far(b: &BriefInfo) -> Vec<&str> {
    b.so_far.iter().map(|r| r.text.as_str()).collect()
}

/// The next `Event::Brief` that is as `want` says; others are skipped.
fn brief_event(sub: &mut Ctl, want: impl Fn(&BriefInfo) -> bool) -> BriefInfo {
    let deadline = Instant::now() + T;
    loop {
        match sub.event_by(deadline).expect("no such brief event") {
            Event::Brief { brief } if want(&brief) => return brief,
            _ => {}
        }
    }
}

fn settings_event(sub: &mut Ctl) -> BriefSettings {
    let deadline = Instant::now() + T;
    loop {
        if let Event::BriefSettingsChanged { settings } = sub.event_by(deadline).expect("no settings event") {
            return settings;
        }
    }
}

/// Takes the client's `Hello` and answers it, as a holder does.
fn say_hello(conn: &mut UnixStream) {
    let mut frame = vec![];
    encode(&Frame { kind: FrameKind::Hello, payload: hello_payload() }, &mut frame);
    let mut got = vec![0; frame.len()];
    conn.read_exact(&mut got).unwrap();
    assert_eq!(got, frame);
    conn.write_all(&frame).unwrap();
}

fn error_text(r: Response) -> String {
    match r {
        Response::Error { message, .. } => message,
        r => panic!("want an error, got {r:?}"),
    }
}

// ---- starting an issue ----

#[test]
fn a_drop_types_the_phrase_and_links() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let mut sub = lab.subscribe();
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("the phrase and Return", || lab.typed("landing") == "work on gh issue #858\r");
    let first = brief_event(&mut sub, |_| true);
    assert_eq!((first.session.as_str(), key(&first), first.about.as_deref()), (id.as_str(), Some("#858"), None));
    assert_eq!(first.issue.unwrap().title, "Landing page");
    let b = brief_event(&mut sub, |b| b.about.is_some());
    assert_eq!((b.name.as_deref(), b.about.as_deref()), (Some("Apple name"), Some("Apple about.")));
    assert_eq!((b.written_by, b.writing, b.failed), (Some(BriefWriter::Apple), false, false));
    assert_eq!(lab.read("material"), "Landing page\n\nA public page for new customers.");
    // The phrase comes back as a prompt: known already, nothing is read.
    lab.prompt(&id, "work on gh issue #858");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls"), ["858"]);
    assert_eq!(lab.lines("apple-calls"), ["about"]);
    assert_eq!(lab.typed("landing"), "work on gh issue #858\r");
}

#[test]
fn a_parent_issue_is_read_not_started() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    let id = lab.claude("main");
    assert_eq!(lab.drop_issue(&id, "#811"), Response::Ok);
    let text = "Read gh issue #811 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.\r";
    wait_for("the text for a parent issue", || lab.typed("main") == text);
    assert_eq!(lab.brief(&id).unwrap().issue.unwrap().subs, Some(SubIssues { done: 8, total: 12 }));
}

#[test]
fn blocked_reasons() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let shop = Some(lab.shop.id.as_str());
    let blocked = |id: &str, unsent: bool| match lab.d.ctl().request(&Request::StartIssue { id: id.into(), key: "#858".into(), unsent, replace: None }) {
        Response::Blocked { blocked } => blocked,
        r => panic!("not blocked: {r:?}"),
    };
    let wants = |id: &str| lab.hook(id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));

    let shell = lab.create("shell", Agent::Shell, shop, None).id;
    assert_eq!(blocked(&shell, true), Blocked::NoAgent);
    let starting = lab.starting("starting", shop, None);
    assert_eq!(blocked(&starting, true), Blocked::Starting);
    let waiting = lab.claude("waiting");
    wants(&waiting);
    assert_eq!(blocked(&waiting, true), Blocked::NeedsYou);
    let working = lab.claude("working");
    lab.used_a_tool(&working);
    assert_eq!(blocked(&working, true), Blocked::Working);
    assert_eq!(blocked(&working, false), Blocked::Working);
    let typing = lab.claude("typing");
    assert_eq!(blocked(&typing, true), Blocked::UnsentText);
    assert_eq!(lab.lines("gh/calls"), [""; 0], "blocked before anything is read");

    // An open issue comes before everything else.
    let busy = lab.claude("busy");
    assert_eq!(lab.drop_issue(&busy, "#803"), Response::Ok);
    wants(&busy);
    let Blocked::HasIssue { issue } = blocked(&busy, true) else { panic!("want has_issue") };
    assert_eq!((issue.key.as_str(), issue.title.as_str()), ("#803", "Admin orders"));

    std::thread::sleep(A_WHILE);
    for name in ["starting", "waiting", "working", "typing"] {
        assert_eq!(lab.typed(name), "", "{name}");
    }
    assert_eq!(lab.typed("busy"), "work on gh issue #803\r");
    // Its turn is over.
    lab.stop(&working, "The hero is done.");
    assert_eq!(lab.drop_issue(&working, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("working") == "work on gh issue #858\r");
    // The user agreed to add to the unsent text.
    assert_eq!(lab.drop_issue(&typing, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("typing") == "work on gh issue #858\r");
    // Claude ends, and with it what it asked. Then it's typed by hand.
    lab.ok(Request::AgentStarted { id: waiting.clone(), agent: Agent::Shell });
    assert_eq!(blocked(&waiting, false), Blocked::NoAgent);
    lab.ok(Request::AgentStarted { id: waiting.clone(), agent: Agent::Claude });
    assert_eq!(blocked(&waiting, false), Blocked::Starting);
    // Nobody there.
    assert_eq!(error_text(lab.drop_issue("nope", "#858")), "no session \"nope\"");
}

#[test]
fn a_closed_issue_is_not_started() {
    let lab = Lab::start();
    lab.issue(&Issue { open: false, ..HERO });
    let id = lab.claude("landing");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Blocked { blocked: Blocked::NotOpen });
    // One that isn't there, and one that can't be read.
    assert_eq!(error_text(lab.drop_issue(&id, "#999")), "Couldn't read #999.");
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    assert_eq!(error_text(lab.drop_issue(&id, "#858")), "Couldn't read #858. Git or GitHub didn't answer. Try again in a moment.");
    std::fs::write(lab.path("gh/exit"), "4").unwrap();
    assert_eq!(error_text(lab.drop_issue(&id, "#858")), "Couldn't read #858. Run gh auth login in a terminal, then try again.");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("landing"), "");
    assert_eq!(lab.briefs(), []);
    std::fs::remove_file(lab.d.stubs().join("gh")).unwrap();
    assert_eq!(error_text(lab.drop_issue(&id, "#858")), "Couldn't read #858. Install the GitHub CLI (gh) first.");
    let elsewhere = lab.starting("elsewhere", None, None);
    lab.hook(&elsewhere, json!({ "hook_event_name": "SessionStart", "source": "startup" }));
    assert_eq!(error_text(lab.drop_issue(&elsewhere, "#858")), "Couldn't read #858. This workspace has no GitHub repository.");
}

#[test]
fn a_merged_issue_no_longer_blocks() {
    let lab = Lab::start_with(&[("CTHUX_ISSUE_REREAD_MS", "0")], |_| {});
    lab.issue(&ORDERS);
    lab.issue(&HERO);
    let id = lab.claude("landing");
    assert_eq!(lab.drop_issue(&id, "#803"), Response::Ok);
    // Still open: read again, and it blocks.
    assert!(matches!(lab.drop_issue(&id, "#858"), Response::Blocked { blocked: Blocked::HasIssue { .. } }));
    lab.issue(&Issue { open: false, ..ORDERS });
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("both phrases", || lab.typed("landing") == "work on gh issue #803\rwork on gh issue #858\r");
    assert_eq!(key(&lab.brief(&id).unwrap()), Some("#858"));
}

#[test]
fn two_quick_drops_type_once() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let id = lab.claude("landing");
    // Both get past the first check before either issue is read.
    lab.touch("gh/hang");
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| lab.drop_issue(&id, "#858"));
        let b = s.spawn(|| lab.drop_issue(&id, "#803"));
        wait_for("both to be read", || lab.lines("gh/calls").len() == 2);
        lab.remove("gh/hang");
        (a.join().unwrap(), b.join().unwrap())
    });
    let linked = lab.brief(&id).unwrap().issue.unwrap();
    let blocked = Response::Blocked { blocked: Blocked::HasIssue { issue: linked.clone() } };
    assert!([(&a, &b), (&b, &a)].contains(&(&Response::Ok, &blocked)), "{a:?} {b:?}");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("landing"), format!("work on gh issue {}\r", linked.key));
}

#[test]
fn a_session_that_is_busy_by_then_gets_nothing_typed() {
    let lab = Lab::start();
    lab.issue(&HERO);
    // What happens while `gh` reads the issue, and the answer.
    let cases = [
        ("asks", json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }), Blocked::NeedsYou),
        ("works", json!({ "hook_event_name": "PostToolUse", "tool_name": "Read" }), Blocked::Working),
    ];
    for (i, (name, hook, blocked)) in cases.into_iter().enumerate() {
        let id = lab.claude(name);
        lab.touch("gh/hang");
        let answer = std::thread::scope(|s| {
            let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
            wait_for("the issue to be read", || lab.lines("gh/calls").len() == i + 1);
            lab.hook(&id, hook);
            lab.remove("gh/hang");
            drop.join().unwrap()
        });
        assert_eq!(answer, Response::Blocked { blocked });
        std::thread::sleep(A_WHILE);
        assert_eq!(lab.typed(name), "");
        assert_eq!(lab.briefs(), []);
    }
}

#[test]
fn a_working_session_after_a_granted_permission_says_working() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
    // The user granted it: the turn goes on, and the dialog is closed.
    lab.ok(Request::InputSeen { id: id.clone() });
    lab.used_a_tool(&id);
    let working = Response::Blocked { blocked: Blocked::Working };
    assert_eq!(lab.drop_issue(&id, "#858"), working);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("landing"), "");
}

#[test]
fn a_plain_question_survives_a_restart_and_blocks_no_drop() {
    let mut lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let asked = |lab: &Lab| match lab.d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => (sessions[0].state, sessions[0].question.clone().map(|q| q.line)),
        r => panic!("list: {r:?}"),
    };
    lab.prompt(&id, "Tidy up the price form, please");
    lab.hook(&id, json!({ "hook_event_name": "Stop", "last_assistant_message": "Tidy.\n\nShall I go on?" }));
    let open = (SessionState::Idle, Some("Shall I go on?".to_string()));
    assert_eq!(asked(&lab), open);
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    assert_eq!(asked(&lab), open);
    let answer = lab.drop_issue(&id, "#858");
    assert_eq!(answer, Response::Ok);
    lab.prompt(&id, "work on gh issue #858");
    assert_eq!(asked(&lab).1, None);
}

#[test]
fn a_question_may_be_open_in_an_idle_session() {
    let mut lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let needs_you = Response::Blocked { blocked: Blocked::NeedsYou };
    let state = |lab: &Lab| match lab.d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions[0].state,
        r => panic!("list: {r:?}"),
    };
    let idle_prompt = json!({ "hook_event_name": "Notification", "notification_type": "idle_prompt" });
    // One hook for two questions. The user answers the first; the second is
    // still open when Claude has waited for a minute.
    lab.prompt(&id, "Tidy up the price form, please");
    let q = |text: &str| json!({ "question": text, "options": [{ "label": "Yes" }, { "label": "No" }] });
    let input = json!({ "questions": [q("Now?"), q("Really?")] });
    lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion", "tool_input": input }));
    lab.ok(Request::InputSeen { id: id.clone() });
    // Another tool that ran meanwhile.
    lab.used_a_tool(&id);
    lab.hook(&id, idle_prompt.clone());
    assert_eq!(state(&lab), SessionState::Idle);
    assert_eq!(lab.drop_issue(&id, "#858"), needs_you);

    // The same with a restart of rlyehd while it asks.
    lab.hook(&id, json!({ "hook_event_name": "Elicitation", "message": "Which one?" }));
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    lab.ok(Request::InputSeen { id: id.clone() });
    lab.hook(&id, idle_prompt);
    assert_eq!(state(&lab), SessionState::Idle);
    assert_eq!(lab.drop_issue(&id, "#858"), needs_you);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("landing"), "");
    assert_eq!(key(&lab.brief(&id).unwrap()), None);

    // The turn is over, so nothing is open.
    lab.stop(&id, "Both are done.");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("landing") == "work on gh issue #858\r");
}

#[test]
fn text_typed_during_a_drop_is_not_sent_along() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    // Typed and sent, or deleted, before the drop: the app knows.
    lab.ok(Request::InputSeen { id: id.clone() });
    lab.touch("gh/hang");
    let answer = std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
        wait_for("the issue to be read", || lab.lines("gh/calls").len() == 1);
        lab.ok(Request::InputSeen { id: id.clone() });
        lab.remove("gh/hang");
        drop.join().unwrap()
    });
    assert_eq!(answer, Response::Blocked { blocked: Blocked::UnsentText });
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("landing"), "");
    assert_eq!(lab.briefs(), []);
    // Only that drop: the user agreed to send it along.
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("landing") == "work on gh issue #858\r");
}

#[test]
fn a_question_while_the_holder_is_slow_is_not_answered() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let holder = lab.replace_holder(&id);
    let answer = std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
        let (mut conn, _) = holder.accept().unwrap();
        lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
        say_hello(&mut conn);
        let answer = drop.join().unwrap();
        let mut got = vec![];
        conn.read_to_end(&mut got).unwrap();
        assert!(!contains(&got, b"#858"), "typed");
        answer
    });
    assert_eq!(answer, Response::Blocked { blocked: Blocked::NeedsYou });
    assert_eq!(lab.briefs(), []);
}

#[test]
fn a_drop_without_a_holder_costs_nothing() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    lab.stop(&id, "The hero is done.");
    let before = lab.brief_when(&id, "about", |b| b.about.is_some() && !b.writing);
    std::fs::remove_file(lab.d.layout().holder_socket(&id)).unwrap();
    let text = error_text(lab.drop_issue(&id, "#858"));
    assert!(text.starts_with("cthux couldn't type into landing"), "{text}");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&id), Some(before));
    assert_eq!(lab.typed("landing"), "");
}

#[test]
fn a_drop_that_fails_in_typing_is_undone() {
    let lab = Lab::start_with(&[("CTHUX_PICKUP_MS", "100")], |_| {});
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let holder = lab.replace_holder(&id);
    let answer = std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
        // Answers, and is gone.
        let (mut conn, _) = holder.accept().unwrap();
        say_hello(&mut conn);
        std::mem::drop(conn);
        drop.join().unwrap()
    });
    let text = error_text(answer);
    assert!(text.starts_with("cthux couldn't type into landing"), "{text}");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&id), None);
    // Not as if the user had unlinked it: its folder still links it.
    lab.move_to(&id, ".claude/worktrees/gh-858-x");
    lab.brief_when(&id, "the link", |b| key(b) == Some("#858"));
}

#[test]
fn not_picked_up_after_10s() {
    let lab = Lab::start_with(&[("CTHUX_PICKUP_MS", "300")], |_| {});
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let idle = lab.claude("idle");
    assert_eq!(lab.drop_issue(&idle, "#858"), Response::Ok);
    lab.brief_when(&idle, "the brief to say so", |b| b.not_picked_up);
    // It did after all.
    lab.used_a_tool(&idle);
    assert!(!lab.brief(&idle).unwrap().not_picked_up);

    // Picked up in time, on another issue by then.
    let quick = lab.claude("quick");
    assert_eq!(lab.drop_issue(&quick, "#858"), Response::Ok);
    lab.prompt(&quick, "work on gh issue #858");
    lab.stop(&quick, "I have a question first.");
    let unlinked = lab.claude("unlinked");
    assert_eq!(lab.drop_issue(&unlinked, "#858"), Response::Ok);
    lab.ok(Request::UnlinkIssue { id: unlinked.clone() });
    lab.move_to(&unlinked, ".claude/worktrees/gh-803-x");
    lab.brief_when(&unlinked, "another issue", |b| key(b) == Some("#803"));
    std::thread::sleep(Duration::from_millis(800));
    for id in [&quick, &unlinked] {
        assert!(!lab.brief(id).unwrap().not_picked_up);
    }
}

// ---- a session for an issue ----

impl Lab {
    fn create_for(&self, key: &str) -> Response {
        self.create_at(&self.shop.id, key, None)
    }

    fn create_at(&self, workspace: &str, key: &str, position: Option<Pos>) -> Response {
        self.d.ctl().request(&Request::CreateForIssue { workspace: workspace.into(), key: key.into(), position, parent: None, anyway: false, lead: vec![] })
    }

    /// Issue `key` is dropped on session `parent` of the shop, to become its child.
    fn create_below(&self, parent: &str, key: &str, anyway: bool) -> Response {
        let (workspace, parent) = (self.shop.id.clone(), Some(parent.into()));
        self.d.ctl().request(&Request::CreateForIssue { workspace, key: key.into(), position: None, parent, anyway, lead: vec![] })
    }

    /// A new orchestrator for issue `key`, whose sub-issues `subs` start next.
    fn create_lead(&self, key: &str, subs: &[&str]) -> Response {
        let lead = subs.iter().map(|k| k.to_string()).collect();
        self.d.ctl().request(&Request::CreateForIssue { workspace: self.shop.id.clone(), key: key.into(), position: None, parent: None, anyway: false, lead })
    }

    /// The user switches from issue `seen` to `key`.
    fn replace_issue(&self, id: &str, seen: &str, key: &str) -> Response {
        self.d.ctl().request(&Request::StartIssue { id: id.into(), key: key.into(), unsent: false, replace: Some(seen.into()) })
    }

    fn set_orchestrator(&self, id: &str, on: bool) {
        self.ok(Request::SetOrchestrator { id: id.into(), on, answers: false, instructions: None });
    }

    /// The session created for issue `key` of the shop, once its stub runs.
    fn created_for(&self, key: &str) -> SessionInfo {
        let s = created(self.create_for(key));
        wait_for("claude to start", || self.path(&format!("typed-{}", s.name)).exists());
        s
    }

    fn sessions(&self) -> Vec<SessionInfo> {
        match self.d.ctl().request(&Request::List) {
            Response::Sessions { sessions } => sessions,
            r => panic!("list: {r:?}"),
        }
    }

    fn started(&self, id: &str) {
        self.hook(id, json!({ "hook_event_name": "SessionStart", "source": "startup" }));
    }
}

fn created(r: Response) -> SessionInfo {
    match r {
        Response::Created { session } => session,
        r => panic!("want a session, got {r:?}"),
    }
}

#[test]
fn a_canvas_drop_creates_a_session_that_starts_the_issue() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let mut sub = lab.subscribe();
    let at = Pos { x: 10, y: 20 };
    let s = created(lab.create_at(&lab.shop.id, "#858", Some(at)));
    assert_eq!((s.name.as_str(), s.agent, s.position, s.parent.as_deref()), ("shop-858", Agent::Claude, Some(at), None));
    assert_eq!((s.workspace.as_deref(), &s.cwd), (Some(lab.shop.id.as_str()), &lab.shop.folder));
    // The app hears of the session before its brief.
    let deadline = Instant::now() + T;
    let mut added = false;
    loop {
        match sub.event_by(deadline).expect("no brief event") {
            Event::SessionAdded { session } => added |= session.id == s.id,
            Event::Brief { brief } => {
                assert!(added);
                assert_eq!((brief.session.as_str(), key(&brief)), (s.id.as_str(), Some("#858")));
                break;
            }
            _ => {}
        }
    }
    wait_for("claude to start", || lab.path("typed-shop-858").exists());
    assert_eq!(lab.read("prompt-shop-858"), "work on gh issue #858");
    lab.started(&s.id);
    lab.prompt(&s.id, "work on gh issue #858");
    std::thread::sleep(A_WHILE);
    // Known already: nothing is read again, and nothing typed.
    assert_eq!(lab.lines("gh/calls"), ["858"]);
    assert_eq!(lab.typed("shop-858"), "");
    assert_eq!(key(&lab.brief(&s.id).unwrap()), Some("#858"));
}

#[test]
fn the_next_one_gets_a_free_name() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let ids = ["shop-858", "shop-858-2", "shop-858-3"].map(|name| {
        let s = created(lab.create_for("#858"));
        assert_eq!(s.name, name);
        s.id
    });
    for id in ids {
        assert_eq!(key(&lab.brief(&id).unwrap()), Some("#858"));
    }
}

#[test]
fn a_parent_issue_starts_with_the_reading_text() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.created_for("#811");
    let text = "Read gh issue #811 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.";
    assert_eq!(lab.read("prompt-shop-811"), text);
}

#[test]
fn a_sub_issue_goes_under_the_session_with_its_parent() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    let parent = || created(lab.create_for("#803")).parent;
    let another = match lab.d.ctl().request(&Request::CreateWorkspace { name: "other".into(), folder: lab.shop.folder.clone() }) {
        Response::WorkspaceCreated { workspace } => workspace,
        r => panic!("create workspace: {r:?}"),
    };
    // One in another workspace doesn't count.
    created(lab.create_at(&another.id, "#811", None));
    assert_eq!(parent(), None);
    let main = created(lab.create_for("#811")).id;
    assert_eq!(parent(), Some(main.clone()));
    // Closed since, says the list.
    lab.issue(&Issue { open: false, ..REDESIGN });
    lab.list_issues(&[&ORDERS], false);
    lab.brief_when(&main, "the closed issue", |b| b.issue.as_ref().is_some_and(|i| !i.open));
    assert_eq!(parent(), None);
}

#[test]
fn with_two_on_the_parent_issue_a_sub_issue_stands_alone() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    created(lab.create_for("#811"));
    created(lab.create_for("#811"));
    assert_eq!(created(lab.create_for("#803")).parent, None);
}

/// What a session started for an issue is told after the tracker's phrase.
fn connects_with(orchestrator: &str) -> String {
    format!(
        "Your orchestrator in cthux is \"{orchestrator}\". \
         Before anything else, tell it in one message with SendMessage that you are connected and which issue you have. \
         That is also your message about what you start on: don't send a second one for it."
    )
}

/// Dropped on the canvas, but it lands two below an orchestrator.
#[test]
fn a_canvas_drop_below_an_orchestrator_connects_too() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    let lead = lab.claude("lead");
    lab.set_orchestrator(&lead, true);
    let main = created(lab.create_below(&lead, "#811", false));
    let sub = created(lab.create_for("#803"));
    assert_eq!(sub.parent.as_ref(), Some(&main.id));
    let reading = "Read gh issue #811 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.";
    let calls = lab.lines("gh/calls");
    for (id, name, phrase) in [(&main.id, "shop-811", reading), (&sub.id, "shop-803", "work on gh issue #803.")] {
        wait_for("claude to start", || lab.path(&format!("typed-{name}")).exists());
        let prompt = format!("{phrase} {}", connects_with("lead"));
        assert_eq!(lab.read(&format!("prompt-{name}")), prompt);
        lab.started(id);
        lab.prompt(id, &prompt);
    }
    std::thread::sleep(A_WHILE);
    // Both issues are recognised as the ones they have.
    assert_eq!(lab.lines("gh/calls"), calls);
    assert_eq!([&main.id, &sub.id].map(|id| key(&lab.brief(id).unwrap()).map(str::to_owned)), [Some("#811".into()), Some("#803".into())]);
}

#[test]
fn an_issue_for_an_orchestrator_becomes_its_child() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let lead = lab.claude("lead");
    // Its own issue changes nothing.
    assert_eq!(lab.drop_issue(&lead, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("lead") == "work on gh issue #858\r");
    lab.set_orchestrator(&lead, true);
    lab.prompt(&lead, "work on gh issue #858");
    let child = created(lab.create_below(&lead, "#858", false));
    assert_eq!((child.name.as_str(), child.parent.as_deref()), ("shop-858", Some(lead.as_str())));
    assert_eq!((child.workspace.as_deref(), &child.cwd), (Some(lab.shop.id.as_str()), &lab.shop.folder));
    assert_eq!(key(&lab.brief(&child.id).unwrap()), Some("#858"));
    wait_for("claude to start", || lab.path("typed-shop-858").exists());
    let prompt = format!("work on gh issue #858. {}", connects_with("lead"));
    assert_eq!(lab.read("prompt-shop-858"), prompt);
    // Known already, also in these words: nothing is read again.
    let calls = lab.lines("gh/calls");
    lab.started(&child.id);
    lab.prompt(&child.id, &prompt);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls"), calls);
    assert_eq!(key(&lab.brief(&child.id).unwrap()), Some("#858"));
    let text = std::fs::read_to_string(lab.d.layout().authority_file(&child.id)).unwrap();
    assert!(text.starts_with(&format!("0 {lead} lead - 00\n")), "{text}");
    // Nor is anything typed into it when there is no child.
    lab.issue(&Issue { open: false, ..ORDERS });
    assert_eq!(lab.create_below(&lead, "#803", false), Response::Blocked { blocked: Blocked::NotOpen });
    lab.stop(&lead, "Done.");
    let text = error_text(lab.drop_issue(&lead, "#803"));
    assert!(text.starts_with("lead is an orchestrator"), "{text}");
    assert_eq!(error_text(lab.replace_issue(&lead, "#858", "#803")), text);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.typed("lead"), "work on gh issue #858\r");
    assert_eq!(key(&lab.brief(&lead).unwrap()), Some("#858"));
}

#[test]
fn an_issue_can_start_with_a_lead_for_its_sub_issues() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    lab.issue(&TYPES);
    let lead = created(lab.create_lead("#811", &["#803", "#804"]));
    assert_eq!((lead.name.as_str(), lead.orchestrator, lead.answers, &lead.instructions), ("shop-811", true, false, &None));
    wait_for("claude to start", || lab.path("typed-shop-811").exists());
    let prompt = "Read gh issue #811 and its open sub-issues. cthux is starting sessions below you for #803 and #804. Coordinate them, and don't work on the sub-issues yourself.";
    assert_eq!(lab.read("prompt-shop-811"), prompt);
    let child = created(lab.create_below(&lead.id, "#803", false));
    assert_eq!(child.parent.as_deref(), Some(lead.id.as_str()));
    wait_for("claude to start", || lab.path("typed-shop-803").exists());
    assert_eq!(lab.read("prompt-shop-803"), format!("work on gh issue #803. {}", connects_with("shop-811")));
    // The other keys in its prompt change nothing.
    lab.started(&lead.id);
    lab.prompt(&lead.id, prompt);
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&lead.id).unwrap();
    assert_eq!((key(&b), suggested(&b)), (Some("#811"), None));
}

#[test]
fn a_lead_only_takes_sub_issues_of_its_project() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    assert_eq!(error_text(lab.create_lead("#811", &["o/other#3"])), "o/other#3 isn't an issue of this workspace.");
    assert_eq!(lab.sessions(), []);
}

#[test]
fn a_session_made_orchestrator_during_a_drop_gets_nothing_typed() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let lead = lab.claude("lead");
    lab.touch("gh/hang");
    let answer = std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&lead, "#858"));
        wait_for("the issue to be read", || lab.lines("gh/calls").len() == 1);
        lab.set_orchestrator(&lead, true);
        lab.remove("gh/hang");
        drop.join().unwrap()
    });
    let text = error_text(answer);
    assert!(text.starts_with("lead is an orchestrator"), "{text}");
    std::thread::sleep(A_WHILE);
    assert_eq!((lab.typed("lead"), lab.briefs()), (String::new(), vec![]));
}

#[test]
fn a_session_becomes_an_orchestrator_only_after_what_is_being_typed() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("lead");
    let holder = lab.replace_holder(&id);
    std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
        let (mut conn, _) = holder.accept().unwrap();
        say_hello(&mut conn);
        let mut got = vec![0; 4096];
        let n = conn.read(&mut got).unwrap();
        assert!(contains(&got[..n], b"#858") && !contains(&got[..n], b"\r"), "the text comes first");
        lab.set_orchestrator(&id, true);
        // Its Return is here already, not still to come.
        conn.set_nonblocking(true).unwrap();
        let n = conn.read(&mut got).expect("nothing typed before the switch");
        assert!(contains(&got[..n], b"\r"));
        assert_eq!(drop.join().unwrap(), Response::Ok);
    });
    assert!(lab.sessions()[0].orchestrator);
}

#[test]
fn the_drop_wins_over_the_parent_issue() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    lab.created_for("#811");
    let lead = lab.claude("lead");
    lab.set_orchestrator(&lead, true);
    assert_eq!(created(lab.create_below(&lead, "#803", false)).parent, Some(lead));
}

#[test]
fn a_parent_has_to_live_in_the_workspace() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let elsewhere = lab.starting("elsewhere", None, None);
    for parent in ["nope", &elsewhere] {
        assert!(matches!(lab.create_below(parent, "#858", false), Response::Error { code: ErrorCode::BadRequest, .. }));
    }
    assert_eq!(lab.lines("gh/calls"), [""; 0], "refused before anything is read");
    // It ends while the issue is read.
    let lead = lab.claude("lead");
    lab.set_orchestrator(&lead, true);
    lab.touch("gh/hang");
    let answer = std::thread::scope(|s| {
        let creating = s.spawn(|| lab.create_below(&lead, "#858", false));
        wait_for("the issue to be read", || lab.lines("gh/calls").len() == 1);
        lab.end(&lead);
        wait_for("lead to end", || lab.sessions().iter().all(|s| s.id != lead));
        lab.remove("gh/hang");
        creating.join().unwrap()
    });
    assert_eq!(error_text(answer), "lead has ended.");
    assert_eq!(lab.sessions().len(), 1);
}

#[test]
fn one_already_on_it_is_named() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let lead = lab.claude("lead");
    lab.set_orchestrator(&lead, true);
    // One of another orchestrator doesn't count.
    let other = lab.claude("other");
    lab.set_orchestrator(&other, true);
    created(lab.create_below(&other, "#858", false));
    let first = created(lab.create_below(&lead, "#858", false));
    let Response::Blocked { blocked: Blocked::AlreadyOn { session, name, issue } } = lab.create_below(&lead, "#858", false) else {
        panic!("want already_on");
    };
    assert_eq!((&session, &name, issue.key.as_str(), issue.title.as_str()), (&first.id, &first.name, "#858", "Landing page"));
    assert_eq!(created(lab.create_below(&lead, "#858", true)).parent.as_ref(), Some(&lead));
    // By the time the issue is read, it decides for nobody.
    lab.touch("gh/hang");
    let read = lab.lines("gh/calls").len();
    let answer = std::thread::scope(|s| {
        let creating = s.spawn(|| lab.create_below(&lead, "#858", false));
        wait_for("the issue to be read", || lab.lines("gh/calls").len() > read);
        lab.set_orchestrator(&lead, false);
        lab.remove("gh/hang");
        creating.join().unwrap()
    });
    assert_eq!(created(answer).parent, Some(lead));
}

/// Also one that an orchestrator in between decides for.
#[test]
fn one_already_on_it_further_down_is_named() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let lead = lab.claude("lead");
    let sub_lead = lab.child("sub-lead", Some(&lead));
    for id in [&lead, &sub_lead] {
        lab.set_orchestrator(id, true);
    }
    let kid = created(lab.create_below(&sub_lead, "#858", false));
    match lab.create_below(&lead, "#858", false) {
        Response::Blocked { blocked: Blocked::AlreadyOn { session, name, .. } } => assert_eq!((session, name), (kid.id, kid.name)),
        r => panic!("want already_on: {r:?}"),
    }
}

// ---- another issue for a session that has one ----

/// Drops issue `key` on idle session `name`, whose agent works on it for a turn.
fn worked_on(lab: &Lab, name: &str, key: &str) -> String {
    let id = lab.claude(name);
    assert_eq!(lab.drop_issue(&id, key), Response::Ok);
    lab.prompt(&id, &format!("work on gh issue {key}"));
    lab.stop(&id, "The table is there.");
    id
}

#[test]
fn switching_replaces_the_link() {
    let lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    lab.issue(&Issue { open: false, ..REDESIGN });
    let id = worked_on(&lab, "landing", "#803");
    let blocked = |blocked| Response::Blocked { blocked };
    let before = lab.brief_when(&id, "about", |b| b.about.is_some() && !b.writing);
    let stays = || assert_eq!(lab.brief(&id).as_ref(), Some(&before));

    let Response::Blocked { blocked: Blocked::HasIssue { issue } } = lab.replace_issue(&id, "#803", "#803") else { panic!("want has_issue") };
    assert_eq!(issue.key, "#803");
    stays();
    assert_eq!(lab.replace_issue(&id, "#803", "#811"), blocked(Blocked::NotOpen));
    stays();
    lab.used_a_tool(&id);
    assert_eq!(lab.replace_issue(&id, "#803", "#858"), blocked(Blocked::Working));
    stays();
    lab.stop(&id, "");

    assert_eq!(lab.replace_issue(&id, "#803", "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("landing") == "work on gh issue #803\rwork on gh issue #858\r");
    assert_eq!(key(&lab.brief(&id).unwrap()), Some("#858"));
    // What was just typed is on its way: nothing more is typed behind it.
    assert_eq!(lab.replace_issue(&id, "#858", "#804"), blocked(Blocked::Working));
    lab.prompt(&id, "work on gh issue #858");
    lab.stop(&id, "The hero is done.");
    // As the user unlinked it, its folder doesn't bring the old one back.
    lab.move_to(&id, ".claude/worktrees/gh-803-x");
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&id).unwrap();
    assert_eq!((key(&b), suggested(&b)), (Some("#858"), None));
}

#[test]
fn a_switch_replaces_only_the_issue_the_user_saw() {
    let lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let id = worked_on(&lab, "landing", "#803");
    let blocked_by = |r: Response| match r {
        Response::Blocked { blocked: Blocked::HasIssue { issue } } => issue.key,
        r => panic!("want has_issue, got {r:?}"),
    };
    // The dialog was open for a while.
    assert_eq!(blocked_by(lab.replace_issue(&id, "#804", "#858")), "#803");
    assert!(!lab.lines("gh/calls").contains(&"858".to_string()), "blocked before anything is read");
    // It gets another one while the new one is read.
    lab.touch("gh/858.json-hang");
    let answer = std::thread::scope(|s| {
        let switch = s.spawn(|| lab.replace_issue(&id, "#803", "#858"));
        wait_for("the issue to be read", || lab.lines("gh/calls").contains(&"858".to_string()));
        lab.ok(Request::UnlinkIssue { id: id.clone() });
        lab.move_to(&id, ".claude/worktrees/gh-804-x");
        lab.brief_when(&id, "another issue", |b| key(b) == Some("#804"));
        lab.remove("gh/858.json-hang");
        switch.join().unwrap()
    });
    assert_eq!(blocked_by(answer), "#804");
    std::thread::sleep(A_WHILE);
    assert_eq!(key(&lab.brief(&id).unwrap()), Some("#804"));
    assert_eq!(lab.typed("landing"), "work on gh issue #803\r");
}

#[test]
fn a_switch_that_fails_in_typing_is_undone() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let id = worked_on(&lab, "landing", "#803");
    let before = lab.brief_when(&id, "about", |b| b.about.is_some() && !b.writing);
    let holder = lab.replace_holder(&id);
    let answer = std::thread::scope(|s| {
        let switch = s.spawn(|| lab.replace_issue(&id, "#803", "#858"));
        // Answers, and is gone.
        let (mut conn, _) = holder.accept().unwrap();
        say_hello(&mut conn);
        std::mem::drop(conn);
        switch.join().unwrap()
    });
    let text = error_text(answer);
    assert!(text.starts_with("cthux couldn't type into landing"), "{text}");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&id), Some(before.clone()));
    // Nobody answers at all.
    std::mem::drop(holder);
    error_text(lab.replace_issue(&id, "#803", "#858"));
    assert_eq!(lab.brief(&id), Some(before));
    // Neither issue was refused: a folder still suggests the other one.
    lab.move_to(&id, ".claude/worktrees/gh-858-x");
    lab.brief_when(&id, "the suggestion", |b| suggested(b) == Some("#858"));
}

#[test]
fn a_failed_read_creates_no_session() {
    let lab = Lab::start();
    lab.issue(&Issue { open: false, ..HERO });
    assert_eq!(lab.create_for("#858"), Response::Blocked { blocked: Blocked::NotOpen });
    assert_eq!(error_text(lab.create_for("#5")), "Couldn't read #5.");
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    assert_eq!(error_text(lab.create_for("#858")), "Couldn't read #858. Git or GitHub didn't answer. Try again in a moment.");
    assert_eq!(error_text(lab.create_at("nope", "#858", None)), "no workspace \"nope\"");
    assert_eq!(lab.sessions(), []);
    assert_eq!(lab.briefs(), []);
    let left = std::fs::read_dir(lab.d.home.0.join("sessions")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0);
}

#[test]
fn a_workspace_removed_during_the_read_gets_no_session() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.touch("gh/hang");
    let answer = std::thread::scope(|s| {
        let creating = s.spawn(|| lab.create_for("#858"));
        wait_for("the read to begin", || !lab.lines("gh/calls").is_empty());
        lab.ok(Request::RemoveWorkspace { id: lab.shop.id.clone() });
        lab.remove("gh/hang");
        creating.join().unwrap()
    });
    assert_eq!(error_text(answer), "The workspace was removed.");
    assert_eq!(lab.sessions(), []);
    // Not even for a moment.
    let started = std::fs::read_dir(lab.d.home.0.join("sessions")).map(|d| d.count()).unwrap_or(0);
    assert_eq!((started, lab.path("prompt-shop-858").exists()), (0, false));
}

#[test]
fn the_pickup_clock_starts_when_claude_is_ready() {
    let lab = Lab::start_with(&[("CTHUX_PICKUP_MS", "300")], |_| {});
    lab.issue(&HERO);
    // It may ask whether to trust the folder, for as long as the user likes.
    let asks = lab.created_for("#858").id;
    let quick = lab.created_for("#858").id;
    std::thread::sleep(Duration::from_millis(800));
    assert!(!lab.brief(&asks).unwrap().not_picked_up);
    lab.started(&quick);
    lab.prompt(&quick, "work on gh issue #858");
    lab.stop(&quick, "I have a question first.");
    lab.started(&asks);
    lab.brief_when(&asks, "the brief to say so", |b| b.not_picked_up);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!lab.brief(&quick).unwrap().not_picked_up);
}

#[test]
fn the_pickup_clock_runs_after_an_answered_trust_question() {
    let lab = Lab::start_with(&[("CTHUX_PICKUP_MS", "300"), ("CTHUX_STARTUP_DEADLINE_MS", "100")], |_| {});
    lab.issue(&HERO);
    let id = lab.created_for("#858").id;
    let state = || lab.sessions().into_iter().find(|s| s.id == id).unwrap().state;
    // Claude is silent while it asks; the user's answer counts as input.
    wait_for("the question to show", || state() == SessionState::NeedsYou);
    lab.ok(Request::InputSeen { id: id.clone() });
    assert_eq!(state(), SessionState::Working);
    std::thread::sleep(Duration::from_millis(800));
    assert!(!lab.brief(&id).unwrap().not_picked_up);
    // Ready, but the prompt got lost.
    lab.started(&id);
    lab.brief_when(&id, "the brief to say so", |b| b.not_picked_up);
}

// ---- links that come by themselves ----

#[test]
fn a_task_message_links_the_child() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    lab.issue(&ORDERS);
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    assert_eq!(lab.drop_issue(&main, "#811"), Response::Ok);
    // The sub-issue of main's issue wins over the one named first.
    lab.send_message(&main, "child", "Part of #811: take #803 and report back.");
    let b = lab.brief_when(&child, "the child's issue", |b| b.about.is_some());
    assert_eq!(key(&b), Some("#803"));
    // The child's answer is a report, not a task.
    lab.send_message(&child, "main", "#803 is done.");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&child).unwrap().report.unwrap().text, "#803 is done.");
    let b = lab.brief(&main).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#811"), &None));
}

#[test]
fn a_worktree_links_its_issue() {
    let lab = Lab::start();
    lab.issue(&ORDERS);
    let id = lab.claude("orders");
    let moved = |to: &str| lab.move_to(&id, to);
    // No such issue.
    moved(".claude/worktrees/gh-404-x");
    wait_for("the first to be read", || lab.lines("gh/calls") == ["404"]);
    moved(".claude/worktrees/gh-803-x");
    let b = lab.brief_when(&id, "the issue", |b| b.issue.is_some());
    assert_eq!(key(&b), Some("#803"));
    // Closed: a `cd` in the folder doesn't read it again within 5 minutes.
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.ok(Request::RefreshBrief { id: id.clone() });
    lab.brief_when(&id, "it to be closed", |b| b.issue.as_ref().is_some_and(|i| !i.open));
    let calls = lab.lines("gh/calls");
    moved(".claude/worktrees/gh-803-x/src");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls"), calls);
}

#[test]
fn a_failed_lookup_still_says_what_it_is_about() {
    let lab = Lab::start();
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    let id = lab.claude("landing");
    lab.prompt(&id, "work on #858, the page for new customers");
    let b = lab.brief_when(&id, "about", |b| b.about.is_some());
    assert_eq!(key(&b), None);
    // A workspace without a project on GitHub looks nothing up.
    let elsewhere = lab.starting("elsewhere", None, None);
    lab.prompt(&elsewhere, "work on #858, the page for new customers");
    lab.brief_when(&elsewhere, "about", |b| b.about.is_some());
    assert_eq!(lab.lines("gh/calls"), ["858"]);
}

#[test]
fn an_unlinked_issue_stays_unlinked() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    // Looked up for a prompt; meanwhile the user drops and unlinks it.
    lab.touch("gh/hang-1");
    lab.prompt(&id, "work on #858, the page for new customers");
    wait_for("the lookup", || lab.lines("gh/calls").len() == 1);
    lab.stop(&id, "Which of the two pages?");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    lab.brief_when(&id, "the link", |b| key(b) == Some("#858"));
    lab.ok(Request::UnlinkIssue { id: id.clone() });
    lab.remove("gh/hang-1");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&id).and_then(|b| b.issue), None);
}

#[test]
fn a_suggestion_is_accepted() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.issue(&ORDERS);
    let id = lab.claude("landing");
    // Of many only the first five are read.
    lab.prompt(&id, "is any of #1 #2 #3 #4 #5 #858 done?");
    wait_for("the lookups", || lab.lines("gh/calls").len() == 5);
    lab.prompt(&id, "how far is #858 and what is missing?");
    let b = lab.brief_when(&id, "the suggestion", |b| b.suggestion.is_some());
    assert_eq!((key(&b), b.suggestion.as_ref().map(|s| s.switch)), (None, Some(false)));
    assert_eq!(lab.lines("gh/calls"), ["1", "2", "3", "4", "5", "858"]);
    lab.ok(Request::AcceptSuggestion { id: id.clone() });
    assert_eq!(key(&lab.brief(&id).unwrap()), Some("#858"));
    assert_eq!(error_text(lab.d.ctl().request(&Request::AcceptSuggestion { id: "nope".into() })), "no session \"nope\"");
    assert_eq!(error_text(lab.d.ctl().request(&Request::UnlinkIssue { id: "nope".into() })), "no session \"nope\"");
    assert_eq!(error_text(lab.d.ctl().request(&Request::RefreshBrief { id: "nope".into() })), "no session \"nope\"");
}

/// A worker's day: main hands it one sub-issue after the other.
#[test]
fn a_worker_goes_on_with_its_next_issue() {
    let mut lab = Lab::start();
    for i in [&REDESIGN, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    assert_eq!(lab.drop_issue(&main, "#811"), Response::Ok);
    lab.stop(&main, "Two sessions could share it.");
    lab.send_message(&main, "child", "Please take #803, part of #811.");
    lab.brief_when(&child, "the first issue", |b| key(b) == Some("#803") && !b.writing);
    lab.move_to(&child, ".claude/worktrees/gh-803-orders");
    // Main has a look at it.
    lab.move_to(&main, ".claude/worktrees/gh-803-orders");
    lab.send_message(&child, "main", "The PR for #803 is open.");
    lab.stop(&child, "Reported to main.");
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), so_far(&b)), (Some("#803"), vec!["The PR for #803 is open."]));

    // A while later the PR is merged, and GitHub closes the issue.
    lab.age_reads();
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.send_message(&main, "child", "Now take #804, part of #811.");
    let b = lab.brief_when(&child, "the next issue", |b| key(b) == Some("#804") && !b.writing);
    assert_eq!((b.about.as_deref(), &b.suggestion, &b.report, so_far(&b)), (Some("Apple about."), &None, &None, vec![]));
    assert_eq!(lab.read("material"), "Customer types\n\nWhat a customer can be.");
    lab.move_to(&child, ".claude/worktrees/gh-804-types");
    lab.stop(&child, "The types are in.");
    lab.send_message(&child, "main", "#804 is ready, #803 needed no change.");
    lab.stop(&child, "Reported to main.");
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#804"), &None));
    assert_eq!(so_far(&b), ["#804 is ready, #803 needed no change.", "The types are in."]);
    let b = lab.brief(&main).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#811"), &None));
}

#[test]
fn what_was_suggested_takes_over_from_a_closed_issue() {
    let mut lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the first issue", |b| key(b) == Some("#803"));
    // Read a moment ago, so it counts as open.
    lab.send_message(&main, "child", "Now take #804.");
    let b = lab.brief_when(&child, "the suggestion", |b| b.suggestion.is_some());
    assert_eq!((key(&b), b.suggestion.as_ref().map(|s| (s.issue.key.clone(), s.switch))), (Some("#803"), Some(("#804".into(), true))));
    assert_eq!(lab.lines("gh/calls"), ["803", "804"]);
    // The end of a turn finds out that it's closed.
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    lab.stop(&child, "The PR is merged.");
    let b = lab.brief_when(&child, "the next issue", |b| key(b) == Some("#804"));
    assert_eq!((b.suggestion, b.report), (None, None));

    // Or the sidebar's list does, without waiting for five minutes.
    lab.send_message(&main, "child", "Then take #858.");
    lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#858"));
    lab.issue(&Issue { open: false, ..TYPES });
    let l = lab.list_issues(&[&HERO], false);
    assert_eq!((l.issues.len(), l.problem), (1, None));
    lab.brief_when(&child, "the last issue", |b| key(b) == Some("#858") && b.suggestion.is_none());
}

#[test]
fn the_list_and_the_briefs_agree() {
    let lab = Lab::start();
    lab.issue(&REDESIGN);
    let main = lab.claude("main");
    assert_eq!(lab.drop_issue(&main, "#811"), Response::Ok);
    lab.brief_when(&main, "about", |b| b.about.is_some() && !b.writing);
    let mut sub = lab.subscribe();
    let now = Issue { subs: (9, 12), title: "The redesign", ..REDESIGN };
    lab.list_issues(&[&now, &ORDERS], false);
    let i = brief_event(&mut sub, |_| true).issue.unwrap();
    assert_eq!((i.title.as_str(), i.subs, i.open), ("The redesign", Some(SubIssues { done: 9, total: 12 }), true));
    wait_for("the new title to be read", || lab.read("material") == "The redesign\n\nEverything in the new look.");
    assert_eq!(lab.lines("gh/calls"), ["811", "list"], "the list says it all");
    lab.brief_when(&main, "about", |b| !b.writing);

    // Nothing new isn't written down again.
    let file = lab.d.layout().briefs_file();
    let version = || std::fs::metadata(&file).map(|m| (m.ino(), m.mtime_nsec())).unwrap();
    let before = version();
    lab.list_issues(&[&now], false);
    // It isn't on a list that has only some of them, or that didn't load.
    lab.issue(&Issue { open: false, ..REDESIGN });
    assert!(lab.list_issues(&[&ORDERS], true).more);
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    assert!(lab.list_issues(&[], false).problem.is_some());
    lab.remove("gh/exit");
    std::thread::sleep(A_WHILE);
    assert_eq!((version(), lab.lines("gh/calls").iter().filter(|c| *c == "811").count()), (before, 1));
    // Missing in a complete one: read again, once at a time.
    lab.touch("gh/811.json-hang");
    lab.list_issues(&[&ORDERS], false);
    wait_for("it to be read", || lab.lines("gh/calls").iter().filter(|c| *c == "811").count() == 2);
    lab.list_issues(&[&ORDERS], false);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls").iter().filter(|c| *c == "811").count(), 2);
    lab.remove("gh/811.json-hang");
    lab.brief_when(&main, "it to be closed", |b| b.issue.as_ref().is_some_and(|i| !i.open));
}

#[test]
fn a_message_that_also_names_its_issue_suggests_nothing() {
    let mut lab = Lab::start();
    for i in [&ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
    lab.send_message(&main, "child", "#803 is good. #804 needs your types.");
    lab.send_message(&main, "child", "https://github.com/o/r/issues/804 needs types, https://github.com/o/r/issues/803 is good.");
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#803"), &None));
    assert_eq!(lab.lines("gh/calls"), ["803"]);
    // Unless it's closed by now.
    lab.age_reads();
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.send_message(&main, "child", "#803 is merged. Now take #804.");
    lab.brief_when(&child, "the next issue", |b| key(b) == Some("#804"));
}

#[test]
fn the_senders_own_issue_is_never_linked() {
    let lab = Lab::start();
    for i in [&REDESIGN, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    assert_eq!(lab.drop_issue(&main, "#811"), Response::Ok);
    lab.send_message(&main, "child", "Read https://github.com/o/r/issues/811 first, then wait for me.");
    let b = lab.brief_when(&child, "the suggestion", |b| b.suggestion.is_some());
    assert_eq!((key(&b), b.suggestion.as_ref().map(|s| (s.issue.key.clone(), s.switch))), (None, Some(("#811".into(), false))));
    lab.send_message(&main, "child", "Now take #803, part of #811.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803") && b.suggestion.is_none());
    let calls = lab.lines("gh/calls");
    lab.send_message(&main, "child", "The rest of #811 comes later.");
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#803"), &None));
    assert_eq!(lab.lines("gh/calls"), calls, "nothing to read");
}

#[test]
fn a_look_into_a_workers_folder_changes_nothing() {
    let lab = Lab::start();
    for i in [&HERO, &ORDERS] {
        lab.issue(i);
    }
    let folder = ".claude/worktrees/gh-803-orders";
    let main = lab.claude("main");
    let other = lab.claude("other");
    let worker = lab.claude("worker");
    assert_eq!(lab.drop_issue(&main, "#858"), Response::Ok);
    // While `gh` still reads the issue for main, the worker gets it.
    lab.touch("gh/hang-2");
    lab.move_to(&main, folder);
    wait_for("the lookup", || lab.lines("gh/calls") == ["858", "803"]);
    assert_eq!(lab.drop_issue(&worker, "#803"), Response::Ok);
    lab.remove("gh/hang-2");
    lab.move_to(&other, folder);
    lab.stop(&other, "The orders look good.");
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&main).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#858"), &None));
    assert_eq!(lab.brief(&other), None);
    assert_eq!(lab.lines("gh/calls"), ["858", "803", "803"], "nothing read for the other one");
    // Nobody has it any more.
    lab.end(&worker);
    wait_for("the worker to end", || lab.brief(&worker).is_none());
    lab.stop(&other, "I'll go on here.");
    lab.brief_when(&other, "the link", |b| key(b) == Some("#803"));
}

#[test]
fn a_task_for_the_linked_issue_ends_a_suggestion() {
    let mut lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    let suggest = |lab: &Lab| {
        lab.send_message(&main, "child", "Now take #804.");
        lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#804"));
    };
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
    suggest(&lab);
    lab.send_message(&main, "child", "Please finish #803 first.");
    lab.brief_when(&child, "the suggestion to go", |b| b.suggestion.is_none());
    suggest(&lab);
    lab.prompt(&child, "work on #803");
    assert_eq!(lab.brief(&child).unwrap().suggestion, None);
    // Not if the message is about its end.
    suggest(&lab);
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    lab.send_message(&main, "child", "#803 is merged.");
    lab.brief_when(&child, "the next issue", |b| key(b) == Some("#804"));
}

#[test]
fn a_mention_never_takes_another_workers_issue() {
    let mut lab = Lab::start();
    lab.issue(&ORDERS);
    lab.issue(&TYPES);
    let main = lab.claude("main");
    let a = lab.child("a", Some(&main));
    let b = lab.child("b", Some(&main));
    lab.send_message(&main, "a", "Please take #803.");
    lab.send_message(&main, "b", "Please take #804.");
    lab.brief_when(&a, "its issue", |b| key(b) == Some("#803"));
    lab.brief_when(&b, "its issue", |b| key(b) == Some("#804"));
    lab.send_message(&main, "a", "#804 needs your types, export them please.");
    lab.brief_when(&a, "the suggestion", |b| suggested(b) == Some("#804"));
    lab.stop(&a, "The PR for the orders is open.");
    // Its own issue is closed, and the other one is still b's.
    let is_as_before = |lab: &Lab| {
        let i = lab.brief_when(&a, "its issue to be closed", |b| b.issue.as_ref().is_some_and(|i| !i.open));
        assert_eq!((key(&i), i.suggestion.as_ref().map(|s| (s.issue.key.as_str(), s.switch))), (Some("#803"), Some(("#804", false))));
        assert!(so_far(&i).contains(&"The PR for the orders is open."), "{:?}", i.so_far);
    };
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    lab.stop(&a, "The types are exported.");
    std::thread::sleep(A_WHILE);
    is_as_before(&lab);
    assert_eq!(key(&lab.brief(&b).unwrap()), Some("#804"));
    // Nor does it when b is gone: it was only a mention.
    lab.end(&b);
    wait_for("b to end", || lab.brief(&b).is_none());
    lab.age_reads();
    let calls = lab.lines("gh/calls").len();
    lab.stop(&a, "Waiting for the next one.");
    wait_for("both to be read", || lab.lines("gh/calls").len() == calls + 2);
    std::thread::sleep(A_WHILE);
    is_as_before(&lab);
}

#[test]
fn a_task_naming_another_workers_issue_only_suggests_it() {
    let mut lab = Lab::start();
    lab.issue(&ORDERS);
    lab.issue(&TYPES);
    let main = lab.claude("main");
    let a = lab.child("a", Some(&main));
    let b = lab.child("b", Some(&main));
    lab.send_message(&main, "a", "Please take #803.");
    lab.send_message(&main, "b", "Please take #804.");
    lab.brief_when(&a, "its issue", |b| key(b) == Some("#803"));
    lab.brief_when(&b, "its issue", |b| key(b) == Some("#804"));
    lab.stop(&a, "The PR for the orders is open.");
    // Merged. The message comes after that, and finds out.
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    let mention = || lab.send_message(&main, "a", "#804 needs your types, export them please.");
    let only_suggested = || {
        let i = lab.brief_when(&a, "the suggestion", |b| b.suggestion.is_some());
        assert_eq!((key(&i), i.issue.as_ref().map(|i| i.open)), (Some("#803"), Some(false)));
        assert_eq!(i.suggestion.as_ref().map(|s| (s.issue.key.as_str(), s.switch)), Some(("#804", false)));
        assert_eq!(so_far(&i), ["The PR for the orders is open."]);
    };
    mention();
    only_suggested();
    // The same when it's known to be closed, and without any issue.
    mention();
    std::thread::sleep(A_WHILE);
    only_suggested();
    let c = lab.child("c", Some(&main));
    lab.send_message(&main, "c", "#804 needs your types, export them please.");
    let i = lab.brief_when(&c, "the suggestion", |b| b.suggestion.is_some());
    assert_eq!((key(&i), i.suggestion.as_ref().map(|s| (s.issue.key.as_str(), s.switch))), (None, Some(("#804", false))));
    assert_eq!(key(&lab.brief(&b).unwrap()), Some("#804"));
    // What the user says still links it.
    lab.prompt(&c, "work on #804");
    lab.brief_when(&c, "the link", |b| key(b) == Some("#804") && b.suggestion.is_none());
    assert_eq!(lab.drop_issue(&a, "#804"), Response::Ok);
    assert_eq!(key(&lab.brief(&a).unwrap()), Some("#804"));
}

#[test]
fn an_issue_nobody_has_comes_before_a_taken_one() {
    let lab = Lab::start();
    for i in [&HERO, &REDESIGN, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let a = lab.child("a", Some(&main));
    let b = lab.child("b", Some(&main));
    let c = lab.child("c", Some(&main));
    assert_eq!(lab.drop_issue(&main, "#811"), Response::Ok);
    lab.send_message(&main, "b", "Please take #804, part of #811.");
    lab.brief_when(&b, "its issue", |b| key(b) == Some("#804"));
    // Of the free ones, main's sub-issue as before.
    lab.send_message(&main, "c", "#804 needs your types, #858 too; take #803.");
    let i = lab.brief_when(&c, "main's sub-issue", |b| b.issue.is_some());
    assert_eq!((key(&i), &i.suggestion), (Some("#803"), &None));
    // Also before a sub-issue of main's, and the taken one isn't even read.
    let calls = lab.lines("gh/calls").len();
    lab.send_message(&main, "a", "#804 needs your types; take #858.");
    let i = lab.brief_when(&a, "the free issue", |b| b.issue.is_some());
    assert_eq!((key(&i), &i.suggestion), (Some("#858"), &None));
    assert_eq!(lab.lines("gh/calls")[calls..], ["858"]);
    // Nothing else is open: the taken one, as a suggestion.
    let d = lab.child("d", Some(&main));
    lab.send_message(&main, "d", "See #404, and #804 needs your types.");
    let i = lab.brief_when(&d, "the suggestion", |b| b.suggestion.is_some());
    assert_eq!((key(&i), suggested(&i)), (None, Some("#804")));
}

#[test]
fn an_issue_can_be_handed_on() {
    let lab = Lab::start();
    lab.issue(&TYPES);
    let main = lab.claude("main");
    let [a, b, c] = ["a", "b", "c"].map(|name| lab.child(name, Some(&main)));
    let hand_to = |name: &str| lab.send_message(&main, name, "Now take #804, please.");
    hand_to("a");
    lab.brief_when(&a, "its issue", |b| key(b) == Some("#804"));
    hand_to("b");
    lab.brief_when(&b, "the suggestion", |b| b.suggestion.is_some());
    // Claude quits there.
    lab.ok(Request::AgentStarted { id: a, agent: Agent::Shell });
    hand_to("b");
    lab.brief_when(&b, "the issue", |b| key(b) == Some("#804") && b.suggestion.is_none());
    // The session ends.
    lab.end(&b);
    wait_for("b to end", || lab.brief(&b).is_none());
    hand_to("c");
    lab.brief_when(&c, "the issue", |b| key(b) == Some("#804"));
}

#[test]
fn a_drop_wins_over_a_suggestion() {
    let mut lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
    lab.send_message(&main, "child", "Now take #804.");
    lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#804"));
    // Merged; rlyehd finds out when the user drops an issue. That one can't
    // be read, so the suggestion stays what it is.
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    assert_eq!(error_text(lab.drop_issue(&child, "#999")), "Couldn't read #999.");
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), b.issue.as_ref().map(|i| i.open), suggested(&b)), (Some("#803"), Some(false), Some("#804")));
    lab.age_reads();
    assert_eq!(lab.drop_issue(&child, "#858"), Response::Ok);
    wait_for("the phrase", || lab.typed("child") == "work on gh issue #858\r");
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), suggested(&b)), (Some("#858"), None));
}

#[test]
fn a_session_whose_claude_has_quit_has_no_issue_for_others() {
    let mut lab = Lab::start();
    for i in [&ORDERS, &TYPES] {
        lab.issue(i);
    }
    let old = lab.claude("old");
    assert_eq!(lab.drop_issue(&old, "#804"), Response::Ok);
    lab.ok(Request::AgentStarted { id: old.clone(), agent: Agent::Shell });
    // For a folder...
    let new = lab.claude("new");
    lab.move_to(&new, ".claude/worktrees/gh-804-types");
    lab.brief_when(&new, "the link", |b| key(b) == Some("#804"));
    lab.ok(Request::AgentStarted { id: new.clone(), agent: Agent::Shell });
    // ... and for a suggestion.
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
    lab.send_message(&main, "child", "Now take #804.");
    lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#804"));
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    lab.stop(&child, "The PR is merged.");
    lab.brief_when(&child, "the next issue", |b| key(b) == Some("#804"));
    // The shell keeps its brief.
    assert_eq!(key(&lab.brief(&old).unwrap()), Some("#804"));
}

#[test]
fn an_accepted_suggestion_is_read_first() {
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    let suggest = || {
        lab.prompt(&id, "how far is #858 and what is missing?");
        lab.brief_when(&id, "the suggestion", |b| b.suggestion.is_some());
    };
    let gone = |why: &str| {
        lab.ok(Request::AcceptSuggestion { id: id.clone() });
        let b = lab.brief(&id).unwrap();
        assert_eq!((key(&b), &b.suggestion), (None, &None), "{why}");
    };
    suggest();
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    gone("can't be read");
    lab.remove("gh/exit");
    suggest();
    lab.issue(&Issue { open: false, ..HERO });
    gone("closed");
    // Dismissed while it was read.
    lab.issue(&HERO);
    suggest();
    lab.touch("gh/hang");
    let calls = lab.lines("gh/calls").len();
    std::thread::scope(|s| {
        let accept = s.spawn(|| lab.ok(Request::AcceptSuggestion { id: id.clone() }));
        wait_for("it to be read", || lab.lines("gh/calls").len() == calls + 1);
        lab.ok(Request::DismissSuggestion { id: id.clone() });
        lab.remove("gh/hang");
        accept.join().unwrap();
    });
    assert_eq!(key(&lab.brief(&id).unwrap()), None);
}

#[test]
fn a_closed_suggestion_goes_at_a_turns_end() {
    let mut lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    lab.prompt(&id, "how far is #858 and what is missing?");
    lab.brief_when(&id, "the suggestion", |b| b.suggestion.is_some());
    lab.issue(&Issue { open: false, ..HERO });
    lab.stop(&id, "The cards are missing.");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls").len(), 1, "read a moment ago");
    lab.age_reads();
    lab.stop(&id, "The footer is missing too.");
    lab.brief_when(&id, "the suggestion to go", |b| b.suggestion.is_none());
    assert_eq!(lab.lines("gh/calls").len(), 2);
}

#[test]
fn a_dismissed_suggestion_stays_away() {
    let mut lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.prompt(&child, "how far is #858 and what is missing?");
    lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#858"));
    lab.ok(Request::DismissSuggestion { id: child.clone() });
    assert_eq!(lab.brief(&child).unwrap().suggestion, None);
    lab.prompt(&child, "and #858, is that done?");
    lab.send_message(&main, "child", "Please take #803.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
    lab.send_message(&main, "child", "Now take #804.");
    lab.brief_when(&child, "the suggestion", |b| suggested(b) == Some("#804"));
    lab.ok(Request::DismissSuggestion { id: child.clone() });
    lab.send_message(&main, "child", "I said take #804.");
    lab.move_to(&child, ".claude/worktrees/gh-804-types");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.brief(&child).unwrap().suggestion, None);
    // With nothing open in its way, its folder links it.
    lab.issue(&Issue { open: false, ..ORDERS });
    lab.age_reads();
    lab.stop(&child, "The PR is merged.");
    lab.brief_when(&child, "the link", |b| key(b) == Some("#804"));
    assert_eq!(error_text(lab.d.ctl().request(&Request::DismissSuggestion { id: "nope".into() })), "no session \"nope\"");
}

#[test]
fn what_the_user_decides_during_a_lookup_counts() {
    let lab = Lab::start();
    for i in [&HERO, &ORDERS, &TYPES] {
        lab.issue(i);
    }
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    let during = |call: usize, f: &dyn Fn()| {
        let hang = format!("gh/hang-{call}");
        lab.touch(&hang);
        lab.send_message(&main, "child", "Please take #803.");
        wait_for("the lookup", || lab.lines("gh/calls").len() == call);
        f();
        lab.remove(&hang);
        std::thread::sleep(A_WHILE);
    };
    // A drop is newer than the message.
    during(1, &|| assert_eq!(lab.drop_issue(&child, "#858"), Response::Ok));
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), &b.suggestion), (Some("#858"), &None));
    // The unlink too, but the task waits for the end of the turn.
    during(3, &|| lab.ok(Request::UnlinkIssue { id: child.clone() }));
    let b = lab.brief(&child).unwrap();
    assert_eq!((key(&b), &b.suggestion), (None, &None));
    lab.stop(&child, "On it.");
    lab.brief_when(&child, "the issue", |b| key(b) == Some("#803"));
}

#[test]
fn a_session_in_an_issues_folder_is_linked() {
    let mut lab = Lab::start();
    lab.issue(&ORDERS);
    lab.issue(&TYPES);
    let (orders, types) = (".claude/worktrees/gh-803-orders", ".claude/worktrees/gh-804-types/src");
    // When rlyehd starts: sessions from before it knew of issues. The newest
    // counts first, as a worker is newer than its main.
    let main = lab.created_in("main", Agent::Claude, orders);
    let shell = lab.created_in("shell", Agent::Shell, types);
    let worker = lab.created_in("worker", Agent::Claude, orders);
    // A shell says where it is at each prompt; it works on no issue.
    let folder_of = |id: &str| match lab.d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions.into_iter().find(|s| s.id == id).unwrap().agent_cwd,
        r => panic!("list: {r:?}"),
    };
    wait_for("the first prompt", || folder_of(&shell).is_some());
    let there = lab.shop.folder.join(types);
    lab.hook(&shell, json!({ "hook_event_name": "precmd", "cwd": there }));
    assert_eq!(folder_of(&shell), Some(there));
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.briefs(), []);
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    lab.brief_when(&worker, "the link", |b| key(b) == Some("#803"));
    std::thread::sleep(A_WHILE);
    assert_eq!((lab.brief(&main), lab.brief(&shell)), (None, None));
    assert_eq!(lab.lines("gh/calls"), ["803"]);
    // When Claude starts there.
    let new = lab.created_in("new", Agent::Claude, types);
    lab.started_in(&new, types);
    lab.brief_when(&new, "the link", |b| key(b) == Some("#804"));
}

#[test]
fn a_folder_is_looked_up_again_at_a_turns_end() {
    let lab = Lab::start();
    lab.issue(&ORDERS);
    let id = lab.claude("orders");
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    lab.move_to(&id, ".claude/worktrees/gh-803-orders");
    wait_for("the lookup", || lab.lines("gh/calls").len() == 1);
    std::thread::sleep(A_WHILE);
    lab.remove("gh/exit");
    lab.stop(&id, "The worktree is ready.");
    lab.brief_when(&id, "the link", |b| key(b) == Some("#803"));
    assert_eq!(lab.lines("gh/calls").len(), 2);

    // The folder of a closed issue costs a read every five minutes at most.
    lab.issue(&Issue { open: false, ..TYPES });
    let id = lab.claude("types");
    lab.move_to(&id, ".claude/worktrees/gh-804-types");
    wait_for("the lookup", || lab.lines("gh/calls").len() == 3);
    for text in ["One.", "Two.", "Three."] {
        lab.stop(&id, text);
        std::thread::sleep(A_WHILE);
    }
    assert_eq!(lab.lines("gh/calls").len(), 4);
    assert_eq!(lab.brief(&id), None);
}

/// A `git` that fails in the way `line` says, as long as `lab/git-fails` is there.
fn failing_git(lab: &Lab, line: &str) {
    use std::os::unix::fs::PermissionsExt;
    let git = lab.d.stubs().join("git");
    let flag = lab.path("git-fails");
    std::fs::write(&git, format!("#!/bin/sh\nif [ -e '{}' ]; then {line}; fi\nexec /usr/bin/git \"$@\"\n", flag.display())).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    lab.touch("git-fails");
}

#[test]
fn a_git_that_does_not_answer_is_no_missing_repository() {
    // Longer than it has, and at once.
    for line in ["sleep 6", "echo broken >&2; exit 1"] {
        let lab = Lab::start();
        lab.issue(&HERO);
        let id = lab.claude("landing");
        failing_git(&lab, line);
        assert_eq!(error_text(lab.drop_issue(&id, "#858")), "Couldn't read #858. Git or GitHub didn't answer. Try again in a moment.", "{line}");
        let list = |lab: &Lab| match lab.d.ctl().request(&Request::ListIssues { workspace: lab.shop.id.clone(), asked: false }) {
            Response::Issues { list } => list.problem,
            r => panic!("{r:?}"),
        };
        assert_eq!(list(&lab), Some(IssueProblem::Failed), "{line}");
        let log = std::fs::read_to_string(lab.d.home.0.join("rlyehd.log")).unwrap();
        assert!(log.contains("rlyehd: git remote of "), "{line}: {log}");
        lab.remove("git-fails");
        assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok, "{line}");
        // Git's answer that there is no `origin`.
        assert!(Command::new("git").args(["remote", "remove", "origin"]).current_dir(&lab.shop.folder).status().unwrap().success());
        assert_eq!(list(&lab), Some(IssueProblem::NoProject), "{line}");
    }
}

#[test]
fn a_task_is_looked_up_again_after_git_failed() {
    let lab = Lab::start();
    lab.issue(&ORDERS);
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    failing_git(&lab, "exit 1");
    lab.send_message(&main, "child", "Please take #803 and tell me when it's done.");
    let b = lab.brief_when(&child, "about", |b| b.about.is_some());
    assert_eq!(key(&b), None);
    lab.remove("git-fails");
    lab.stop(&child, "I'll have a look.");
    lab.brief_when(&child, "the link", |b| key(b) == Some("#803"));
}

#[test]
fn a_task_is_looked_up_until_there_is_an_answer() {
    let mut lab = Lab::start();
    lab.issue(&ORDERS);
    lab.issue(&TYPES);
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    lab.send_message(&main, "child", "Please take #803 and tell me when it's done.");
    let b = lab.brief_when(&child, "about", |b| b.about.is_some());
    assert_eq!(key(&b), None);
    // Once at the end of each turn, also after a restart. Another message
    // that names no issue doesn't replace it.
    lab.stop(&child, "I'll have a look.");
    wait_for("the second try", || lab.lines("gh/calls").len() == 2);
    lab.send_message(&main, "child", "Use the green from the palette, please.");
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    lab.remove("gh/exit");
    lab.stop(&child, "Started.");
    lab.brief_when(&child, "the link", |b| key(b) == Some("#803"));
    assert_eq!(lab.lines("gh/calls"), ["803", "803", "803"]);
    lab.stop(&child, "Going on.");

    // There is no such issue: that's an answer.
    let other = lab.child("other", Some(&main));
    lab.send_message(&main, "other", "Please take #404 and tell me when it's done.");
    wait_for("the lookup", || lab.lines("gh/calls").len() == 4);
    // A newer task replaces one that wasn't answered.
    std::thread::sleep(A_WHILE);
    lab.stop(&other, "Which one?");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls").len(), 4);
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    lab.send_message(&main, "other", "Please take #803 and tell me when it's done.");
    lab.send_message(&main, "other", "No, take #804 instead, please.");
    wait_for("both lookups", || lab.lines("gh/calls").len() == 6);
    std::thread::sleep(A_WHILE);
    lab.remove("gh/exit");
    lab.stop(&other, "Now I know.");
    lab.brief_when(&other, "the link", |b| key(b) == Some("#804") && b.suggestion.is_none());
}

// ---- keeping the brief current ----

#[test]
fn a_turns_end_updates_the_brief() {
    let lab = Lab::start();
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    lab.brief_when(&id, "about", |b| b.about.as_deref() == Some("Apple about."));
    lab.stop(&id, "The hero is done. The rest comes next.");
    let b = lab.brief(&id).unwrap();
    assert_eq!(b.so_far.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["The hero is done."]);
    assert_eq!(b.report.unwrap().text, "The hero is done. The rest comes next.");
    std::thread::sleep(A_WHILE);
    assert_eq!((lab.lines("apple-calls").len(), lab.lines("claude-calls").len()), (1, 0));

    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    lab.touch("claude-hang");
    lab.stop(&id, "The cards are done.");
    wait_for("the writer", || lab.lines("claude-calls") == ["done"]);
    lab.stop(&id, "The filter is done.");
    lab.stop(&id, "The footer is done.");
    lab.remove("claude-hang");
    let b = lab.brief_when(&id, "done and next", |b| !b.done.is_empty() && !b.writing);
    assert_eq!((b.done, b.next, b.written_by), (vec!["Hero is built".to_string()], vec!["Build the footer".to_string()], Some(BriefWriter::Claude)));
    wait_for("the last report to be read", || lab.read("material").ends_with("The footer is done."));
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("claude-calls"), ["done", "done"]);
}

#[test]
fn a_turn_without_a_text_ends_too() {
    let mut lab = Lab::start();
    let main = lab.claude("main");
    let child = lab.child("child", Some(&main));
    lab.send_message(&main, "child", "Tidy up the price form, please");
    // The message stands in for the end of its own turn, not of the next.
    // That end comes while it works, or while it needs you.
    lab.send_message(&child, "main", "The hero is done.");
    lab.hook(&child, json!({ "hook_event_name": "StopFailure" }));
    // It was saved, too.
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    lab.used_a_tool(&child);
    lab.stop(&child, "The footer is done.");
    lab.send_message(&child, "main", "The cards are done.");
    lab.hook(&child, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
    lab.hook(&child, json!({ "hook_event_name": "StopFailure" }));
    lab.used_a_tool(&child);
    lab.stop(&child, "The filter is done.");
    let so_far = lab.brief(&child).unwrap().so_far;
    let lines: Vec<&str> = so_far.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(lines, ["The filter is done.", "The cards are done.", "The footer is done.", "The hero is done."]);
}

#[test]
fn questions_show_and_clear() {
    let lab = Lab::start();
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    let ask = || {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooks/PermissionRequest-AskUserQuestion.json");
        lab.hook(&id, serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap());
        let q = lab.brief(&id).unwrap().questions;
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].text, "Should existing accounts accept the terms again?");
        assert_eq!(q[0].choices, ["At next login", "Leave as is"]);
    };
    ask();
    lab.used_a_tool(&id);
    assert_eq!(lab.brief(&id).unwrap().questions, []);
    ask();
    lab.ok(Request::InputSeen { id: id.clone() });
    assert_eq!(lab.brief(&id).unwrap().questions, []);
    // Claude ended, a shell took over.
    ask();
    lab.ok(Request::AgentStarted { id: id.clone(), agent: Agent::Shell });
    assert_eq!(lab.brief(&id).unwrap().questions, []);
}

#[test]
fn a_linked_issue_is_read_again() {
    let lab = Lab::start_with(&[("CTHUX_ISSUE_REREAD_MS", "0")], |_| {});
    lab.issue(&HERO);
    let id = lab.claude("landing");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    lab.prompt(&id, "work on gh issue #858");
    lab.issue(&Issue { subs: (1, 2), ..HERO });
    // Two turns end while it is read: once is enough.
    lab.touch("gh/hang");
    lab.stop(&id, "The hero is done.");
    wait_for("it to be read", || lab.lines("gh/calls").len() == 2);
    lab.stop(&id, "The cards are done.");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls").len(), 2);
    lab.remove("gh/hang");
    let subs = |done| lab.brief_when(&id, "the sub-issues", |b| b.issue.as_ref().is_some_and(|i| i.subs == Some(SubIssues { done, total: 2 })));
    subs(1);
    lab.issue(&Issue { subs: (2, 2), ..HERO });
    lab.stop(&id, "The filter is done.");
    subs(2);

    // Read a moment ago: only a refresh reads it, and writes everything anew.
    let lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    lab.brief_when(&id, "about", |b| b.about.is_some());
    lab.prompt(&id, "work on gh issue #858");
    lab.stop(&id, "The hero is done.");
    std::thread::sleep(A_WHILE);
    assert_eq!((lab.lines("gh/calls").len(), lab.lines("apple-calls").len()), (1, 1));
    lab.issue(&Issue { title: "The landing page", ..HERO });
    lab.ok(Request::RefreshBrief { id: id.clone() });
    lab.brief_when(&id, "the new title", |b| b.issue.as_ref().is_some_and(|i| i.title == "The landing page"));
    wait_for("the new text to be read", || lab.read("material").starts_with("The landing page"));
    lab.brief_when(&id, "about", |b| !b.writing);
    assert_eq!(lab.lines("gh/calls").len(), 2);
}

#[test]
fn a_failed_reread_waits_too() {
    let mut lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    lab.prompt(&id, "work on gh issue #858");
    lab.age_reads();
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    lab.stop(&id, "The hero is done.");
    wait_for("it to be read", || lab.lines("gh/calls").len() == 2);
    std::thread::sleep(A_WHILE);
    // Offline, say: the next turn doesn't try again at once.
    lab.stop(&id, "The cards are done.");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("gh/calls").len(), 2);
    // The user does.
    lab.remove("gh/exit");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    wait_for("the refresh", || lab.lines("gh/calls").len() == 3);
}

#[test]
fn a_hook_without_news_writes_nothing() {
    let lab = Lab::start();
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    lab.brief_when(&id, "about", |b| b.about.is_some());
    let file = lab.d.layout().briefs_file();
    let version = || std::fs::metadata(&file).map(|m| (m.ino(), m.mtime_nsec())).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    let before = version();
    lab.used_a_tool(&id);
    lab.hook(&id, json!({ "hook_event_name": "Notification", "notification_type": "idle_prompt" }));
    lab.hook(&id, json!({ "hook_event_name": "SessionStart", "source": "clear" }));
    assert_eq!(version(), before);
    lab.stop(&id, "The hero is done.");
    assert_ne!(version(), before);
}

#[test]
fn a_hanging_gh_blocks_nothing() {
    let lab = Lab::start();
    lab.issue(&HERO);
    std::fs::write(lab.path("gh/list.json"), list_page(&[], false)).unwrap();
    let id = lab.claude("landing");
    let other = lab.claude("other");
    lab.touch("gh/hang");
    std::thread::scope(|s| {
        let drop = s.spawn(|| lab.drop_issue(&id, "#858"));
        let list = s.spawn(|| lab.d.ctl().request(&Request::ListIssues { workspace: lab.shop.id.clone(), asked: false }));
        lab.prompt(&other, "work on #858, the page for new customers");
        wait_for("all three to hang", || lab.lines("gh/calls").len() == 3);
        let quick = |what: &str, f: &dyn Fn()| {
            let t = Instant::now();
            f();
            assert!(t.elapsed() < Duration::from_millis(500), "{what} took {:?}", t.elapsed());
        };
        quick("a report", &|| lab.stop(&other, "The hero is done."));
        quick("a prompt", &|| lab.prompt(&other, "Go on with #858 then, please"));
        quick("a key", &|| lab.ok(Request::InputSeen { id: other.clone() }));
        quick("List", &|| assert!(matches!(lab.d.ctl().request(&Request::List), Response::Sessions { sessions } if sessions.len() == 2)));
        quick("ListBriefs", &|| assert_eq!(lab.briefs().len(), 1));
        lab.remove("gh/hang");
        assert_eq!(drop.join().unwrap(), Response::Ok);
        assert!(matches!(list.join().unwrap(), Response::Issues { list } if list.problem.is_none()));
    });
}

// ---- restart and end ----

#[test]
fn a_restart_finishes_the_brief() {
    let mut lab = Lab::start();
    lab.issue(&HERO);
    let id = lab.claude("landing");
    lab.touch("apple-hang");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
    lab.d.kill_rlyehd();
    lab.remove("apple-hang");
    lab.d.spawn(&[]);
    let b = lab.brief_when(&id, "about", |b| b.about.is_some());
    assert_eq!((key(&b), b.about.as_deref()), (Some("#858"), Some("Apple about.")));
    assert_eq!(b.questions.len(), 1, "it still needs you");
    assert_eq!(lab.lines("apple-calls").len(), 2);
    // Written: the next start asks for nothing.
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("apple-calls").len(), 2);
}

#[test]
fn an_ended_session_leaves_no_brief() {
    // Within the grace the brief is still there, and gets the late answer.
    let mut lab = Lab::start_with(&[("CTHUX_END_GRACE_MS", "1500")], |_| {});
    lab.issue(&HERO);
    let id = lab.claude("landing");
    lab.touch("apple-hang");
    assert_eq!(lab.drop_issue(&id, "#858"), Response::Ok);
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    let file = lab.d.layout().briefs_file();
    assert!(std::fs::read_to_string(&file).unwrap().contains(&id));
    let mut sub = lab.subscribe();
    lab.end(&id);
    let deadline = Instant::now() + T;
    while sub.event_by(deadline).expect("the session didn't end") != (Event::SessionRemoved { id: id.clone() }) {}
    lab.remove("apple-hang");
    let late = Instant::now() + A_WHILE;
    while let Some(ev) = sub.event_by(late) {
        assert!(!matches!(ev, Event::Brief { .. }), "{ev:?}");
    }
    assert_eq!(lab.briefs(), []);
    wait_for("the brief to go", || !std::fs::read_to_string(&file).unwrap().contains(&id));

    // One that ends while rlyehd is down.
    let id = lab.claude("down");
    lab.prompt(&id, "Tidy up the price form, please");
    assert!(std::fs::read_to_string(&file).unwrap().contains(&id));
    lab.d.kill_rlyehd();
    lab.end(&id);
    let exit = lab.d.layout().holder_exit(&id);
    wait_for("the holder to say so", || exit.exists());
    lab.d.spawn(&[]);
    assert!(!std::fs::read_to_string(&file).unwrap().contains(&id));
}

#[test]
fn unreadable_briefs_are_set_aside() {
    let lab = Lab::start_with(&[], |lab| std::fs::write(lab.join("../briefs.json"), "no json").unwrap());
    let Response::Status { warnings } = lab.d.ctl().request(&Request::Status) else { panic!("want a status") };
    assert!(warnings.iter().any(|w| w.starts_with("The saved briefs couldn't be read")), "{warnings:?}");
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    assert!(std::fs::read_to_string(lab.d.layout().briefs_file()).unwrap().contains(&id));
}

// ---- lists and settings ----

/// One page of the list; `more`: every page says that another follows.
fn list_page(issues: &[&Issue], more: bool) -> String {
    let nodes: Vec<Value> = issues
        .iter()
        .map(|i| {
            json!({
                "number": i.n, "title": i.title, "url": format!("https://github.com/o/r/issues/{}", i.n),
                "updatedAt": "2026-12-01T10:00:00Z", "parent": i.parent.map(|n| json!({ "number": n })),
                "subIssuesSummary": { "completed": i.subs.0, "total": i.subs.1 },
            })
        })
        .collect();
    let page = json!({ "hasNextPage": more, "endCursor": more.then_some("next") });
    json!({ "data": { "repository": { "issues": { "pageInfo": page, "nodes": nodes } } } }).to_string()
}

/// claim: issues.no-gh
#[test]
fn issue_lists() {
    let lab = Lab::start();
    std::fs::write(lab.path("gh/list.json"), list_page(&[&HERO, &ORDERS], false)).unwrap();
    let list = |workspace: &str| match lab.d.ctl().request(&Request::ListIssues { workspace: workspace.into(), asked: false }) {
        Response::Issues { list } => {
            assert_eq!(list.workspace, workspace);
            list
        }
        r => panic!("list issues: {r:?}"),
    };
    let shop = lab.shop.id.as_str();
    let l = list(shop);
    assert_eq!(l.issues.iter().map(|i| (i.key.as_str(), i.title.as_str())).collect::<Vec<_>>(), [("#858", "Landing page"), ("#803", "Admin orders")]);
    assert_eq!((l.more, l.problem), (false, None));
    let problem = |workspace: &str| {
        let l = list(workspace);
        assert_eq!(l.issues, []);
        l.problem
    };
    assert_eq!(problem(DEFAULT_WORKSPACE_ID), Some(IssueProblem::NoProject));
    assert_eq!(problem("nope"), Some(IssueProblem::NoProject));
    std::fs::write(lab.path("gh/exit"), "4").unwrap();
    assert_eq!(problem(shop), Some(IssueProblem::SignedOut));
    std::fs::write(lab.path("gh/exit"), "1").unwrap();
    assert_eq!(problem(shop), Some(IssueProblem::Failed));
    std::fs::remove_file(lab.d.stubs().join("gh")).unwrap();
    assert_eq!(problem(shop), Some(IssueProblem::NoTool));
}

#[test]
fn writer_switch_survives_a_restart() {
    let mut lab = Lab::start();
    assert_eq!(lab.settings(), BriefSettings { writer: BriefWriter::Apple, apple_problem: None });
    let mut sub = lab.subscribe();
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    let claude = BriefSettings { writer: BriefWriter::Claude, apple_problem: None };
    assert_eq!(settings_event(&mut sub), claude);
    assert_eq!(lab.settings(), claude);
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    assert_eq!(lab.settings(), claude);
}

#[test]
fn apple_unavailable_never_calls_claude() {
    const WHY: &str = "Turn on Apple Intelligence in System Settings.";
    let lab = Lab::start_with(&[], |lab| std::fs::write(lab.join("apple-problem"), WHY).unwrap());
    wait_for("the check at the start", || lab.settings().apple_problem.as_deref() == Some(WHY));
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    lab.stop(&id, "The hero is done.");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&id).unwrap();
    assert_eq!((b.about, b.failed, b.writing, b.so_far.len()), (None, false, false, 1));
    assert_eq!((lab.lines("apple-calls").len(), lab.lines("claude-calls").len()), (0, 0));
    // Turned on: noticed when the settings are asked for, and what waited is written.
    let mut sub = lab.subscribe();
    lab.remove("apple-problem");
    lab.settings();
    assert_eq!(settings_event(&mut sub), BriefSettings { writer: BriefWriter::Apple, apple_problem: None });
    lab.brief_when(&id, "about", |b| b.about.as_deref() == Some("Apple about."));
    // Turned off again: the next try finds out, and that is no failure.
    std::fs::write(lab.path("apple-problem"), WHY).unwrap();
    lab.ok(Request::RefreshBrief { id: id.clone() });
    assert_eq!(settings_event(&mut sub).apple_problem.as_deref(), Some(WHY));
    std::thread::sleep(A_WHILE);
    let b = lab.brief(&id).unwrap();
    assert_eq!((b.about.as_deref(), b.failed, b.writing), (Some("Apple about."), false, false));
    assert_eq!(lab.lines("claude-calls").len(), 0);
    // Only the user's switch selects Claude, which then writes what waited.
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    lab.brief_when(&id, "Claude's about", |b| b.about.as_deref() == Some("Haiku about."));
}

#[test]
fn without_the_helper_nothing_starts() {
    // As in every other test: none is named, and none is beside rlyehd.
    let lab = Lab::start_with(&[("CTHUX_BRIEF_BIN", "")], |lab| {
        let zprofile = lab.join("../zdot/.zprofile");
        let log = "echo login >> \"$CTHUX_HOME/lab/logins\"\n";
        std::fs::write(&zprofile, std::fs::read_to_string(&zprofile).unwrap() + log).unwrap();
    });
    let id = lab.claude("landing");
    let mut sub = lab.subscribe();
    assert_eq!(lab.lines("logins"), ["login"], "the session's own shell");
    lab.prompt(&id, "Tidy up the price form, please");
    lab.stop(&id, "The hero is done.");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    assert_eq!(lab.settings().apple_problem.as_deref(), Some("This Mac doesn't support Apple Intelligence."));
    let end = Instant::now() + A_WHILE;
    while let Some(ev) = sub.event_by(end) {
        assert!(!matches!(ev, Event::BriefSettingsChanged { .. }), "{ev:?}");
    }
    let b = lab.brief(&id).unwrap();
    assert_eq!((b.about, b.failed, b.writing), (None, false, false));
    assert_eq!(lab.lines("logins").len(), 1);
}

#[test]
fn a_switch_while_apple_writes_calls_nobody_twice() {
    let lab = Lab::start();
    lab.touch("apple-hang");
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    lab.remove("apple-hang");
    let b = lab.brief_when(&id, "about", |b| b.about.is_some());
    assert_eq!(b.written_by, Some(BriefWriter::Apple));
    std::thread::sleep(A_WHILE);
    assert_eq!((lab.lines("apple-calls").len(), lab.lines("claude-calls").len()), (1, 0));
}

#[test]
fn a_brief_that_waits_for_the_writer_says_so() {
    let lab = Lab::start();
    lab.issue(&HERO);
    lab.touch("apple-hang");
    let first = lab.claude("first");
    lab.prompt(&first, "Tidy up the price form, please");
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    let mut sub = lab.subscribe();
    let second = lab.claude("second");
    assert_eq!(lab.drop_issue(&second, "#858"), Response::Ok);
    let b = brief_event(&mut sub, |b| b.session == second);
    assert_eq!((b.writing, b.about, lab.lines("apple-calls").len()), (true, None, 1));
    lab.remove("apple-hang");
    lab.brief_when(&second, "about", |b| b.about.is_some() && !b.writing);
    let both_say = |sub: &mut Ctl, writing: bool| {
        let mut said = std::collections::HashSet::new();
        while said.len() < 2 {
            said.insert(brief_event(sub, |b| b.writing == writing).session);
        }
        assert!(lab.briefs().iter().all(|b| b.writing == writing));
    };
    // Apple's model goes, and nothing is on its way any more.
    lab.touch("apple-hang");
    lab.ok(Request::RefreshBrief { id: first.clone() });
    lab.ok(Request::RefreshBrief { id: second.clone() });
    for id in [&first, &second] {
        lab.brief_when(id, "it to be wanted", |b| b.writing);
    }
    let mut sub = lab.subscribe();
    std::fs::write(lab.path("apple-problem"), "Turn on Apple Intelligence in System Settings.").unwrap();
    lab.remove("apple-hang");
    both_say(&mut sub, false);
    // Claude can write them.
    lab.touch("claude-hang");
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    both_say(&mut sub, true);
    lab.remove("claude-hang");
}

#[test]
fn a_writer_that_fails_shows() {
    let lab = Lab::start();
    lab.touch("apple-fails");
    let id = lab.claude("landing");
    lab.prompt(&id, "Tidy up the price form, please");
    let b = lab.brief_when(&id, "the failure", |b| b.failed);
    assert_eq!(b.about.as_deref(), Some("Tidy up the price form, please"));
    assert_eq!(lab.settings().apple_problem, None);
    lab.remove("apple-fails");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    lab.brief_when(&id, "about", |b| !b.failed && b.about.as_deref() == Some("Apple about."));
    assert_eq!(lab.lines("claude-calls").len(), 0);
    // Claude: fails, then isn't there at all. What was written stays.
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    lab.touch("claude-fails");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    lab.brief_when(&id, "Claude's failure", |b| b.failed);
    lab.remove("claude-fails");
    lab.ok(Request::RefreshBrief { id: id.clone() });
    lab.brief_when(&id, "Claude's about", |b| !b.failed && b.about.as_deref() == Some("Haiku about."));
    std::fs::remove_file(lab.d.stubs().join("claude")).unwrap();
    lab.ok(Request::RefreshBrief { id: id.clone() });
    let b = lab.brief_when(&id, "Claude to be missing", |b| b.failed);
    assert_eq!(b.about.as_deref(), Some("Haiku about."));
}

// ---- sub-issues ----

/// The next `Event::SubBrief`: the key, and what it says.
fn sub_brief(sub: &mut Ctl) -> (String, Option<String>) {
    let deadline = Instant::now() + T;
    loop {
        if let Event::SubBrief { key, about, .. } = sub.event_by(deadline).expect("no brief of a sub-issue") {
            return (key, about);
        }
    }
}

/// Key, brief, and whether one is on its way.
fn told(l: &SubIssueList) -> Vec<(&str, Option<&str>, bool)> {
    l.issues.iter().map(|s| (s.issue.key.as_str(), s.about.as_deref(), s.writing)).collect()
}

fn some(key: &str, about: &str) -> (String, Option<String>) {
    (key.into(), Some(about.into()))
}

#[test]
fn sub_issues_come_at_once_and_their_briefs_later() {
    let lab = Lab::start();
    lab.subs(811, &[&ORDERS, &Issue { open: false, ..HERO }, &TYPES]);
    lab.touch("apple-hang");
    let mut sub = lab.subscribe();
    let l = lab.list_subs("#811");
    assert_eq!(told(&l), [("#803", None, true), ("#804", None, true)]);
    assert_eq!(l.issues[0].start.as_deref(), Some("The orders in the admin."));
    lab.remove("apple-hang");
    assert_eq!(sub_brief(&mut sub), some("#803", "Apple about."));
    assert_eq!(sub_brief(&mut sub), some("#804", "Apple about."));
    assert_eq!(lab.read("material"), "Customer types\n\nWhat a customer can be.");
    // Known by now.
    assert_eq!(told(&lab.list_subs("#811")), [("#803", Some("Apple about."), false), ("#804", Some("Apple about."), false)]);
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("apple-calls").len(), 2);
}

#[test]
fn a_changed_sub_issue_or_another_writer_gets_a_new_brief() {
    let lab = Lab::start();
    let mut sub = lab.subscribe();
    lab.subs(811, &[&ORDERS]);
    lab.list_subs("#811");
    sub_brief(&mut sub);
    lab.subs(811, &[&Issue { body: "Another text.", ..ORDERS }]);
    assert_eq!(told(&lab.list_subs("#811")), [("#803", None, true)]);
    sub_brief(&mut sub);
    lab.ok(Request::SetBriefWriter { writer: BriefWriter::Claude });
    assert_eq!(told(&lab.list_subs("#811")), [("#803", None, true)]);
    assert_eq!(sub_brief(&mut sub), some("#803", "Haiku about."));
}

#[test]
fn a_brief_of_a_sub_issue_that_fails_says_so() {
    let lab = Lab::start();
    let mut sub = lab.subscribe();
    lab.subs(811, &[&ORDERS]);
    lab.touch("apple-fails");
    lab.list_subs("#811");
    assert_eq!(sub_brief(&mut sub), ("#803".into(), None));
    lab.remove("apple-fails");
    assert_eq!(told(&lab.list_subs("#811")), [("#803", None, true)]);
    assert_eq!(sub_brief(&mut sub), some("#803", "Apple about."));
}

#[test]
fn without_apples_model_a_sub_issue_has_only_its_text() {
    let lab = Lab::start();
    let mut sub = lab.subscribe();
    lab.subs(811, &[&ORDERS, &TYPES]);
    // Found out while writing: none of them comes any more.
    std::fs::write(lab.path("apple-problem"), "Turn on Apple Intelligence in System Settings.").unwrap();
    lab.list_subs("#811");
    let mut keys = [sub_brief(&mut sub), sub_brief(&mut sub)];
    keys.sort();
    assert_eq!(keys, [("#803".into(), None), ("#804".into(), None)]);
    // Known from now on.
    assert_eq!(told(&lab.list_subs("#811")), [("#803", None, false), ("#804", None, false)]);
    assert_eq!(lab.lines("claude-calls").len(), 0);
}

#[test]
fn dropped_briefs_of_sub_issues_are_not_written() {
    let lab = Lab::start();
    lab.subs(811, &[&ORDERS, &TYPES, &HERO]);
    lab.touch("apple-hang");
    lab.list_subs("#811");
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    lab.drop_sub_briefs();
    lab.remove("apple-hang");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("apple-calls").len(), 1);
}

#[test]
fn sub_issues_of_a_new_parent_take_the_place_of_the_last() {
    let lab = Lab::start();
    lab.subs(811, &[&ORDERS, &TYPES]);
    lab.subs(900, &[&HERO]);
    lab.touch("apple-hang");
    lab.list_subs("#811");
    wait_for("the writer", || lab.lines("apple-calls").len() == 1);
    let mut sub = lab.subscribe();
    lab.list_subs("#900");
    lab.remove("apple-hang");
    assert_eq!(sub_brief(&mut sub).0, "#803", "was being written");
    assert_eq!(sub_brief(&mut sub).0, "#858");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.lines("apple-calls").len(), 2);
}

#[test]
fn sub_issues_that_cannot_be_read_say_why() {
    let lab = Lab::start();
    let ask = |workspace: &str| error_text(lab.d.ctl().request(&Request::ListSubIssues { workspace: workspace.into(), key: "#811".into() }));
    assert_eq!(ask("nope"), "no workspace \"nope\"");
    assert_eq!(ask(&lab.shop.id), "Couldn't read #811.");
    std::fs::write(lab.path("gh/exit"), "4").unwrap();
    assert_eq!(ask(&lab.shop.id), "Couldn't read #811. Run gh auth login in a terminal, then try again.");
}

fn ready(lab: &Lab, id: &str, steps: &[&str]) -> u64 {
    let steps = steps.iter().map(|s| s.to_string()).collect();
    match lab.d.ctl().request(&Request::AskUser { by: id.into(), text: "The list".into(), about: None, anyway: false, steps }) {
        Response::Asked { number: Some(n), .. } => n,
        r => panic!("not registered: {r:?}"),
    }
}

fn verdict(lab: &Lab, id: &str, number: u64, text: &str, unsent: bool) -> Response {
    lab.d.ctl().request(&Request::SendVerdict { id: id.into(), number, text: text.into(), unsent })
}

fn open_numbers(lab: &Lab, id: &str) -> Vec<u64> {
    match lab.d.ctl().request(&Request::ListAsked { by: id.into() }) {
        Response::Asked { open, .. } => open.iter().map(|q| q.number).collect(),
        r => panic!("no list: {r:?}"),
    }
}

#[test]
fn a_verdict_is_typed_once_and_closes_the_work() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &["Open it"]);
    let other = ready(&lab, &id, &["Try it"]);
    assert_eq!(verdict(&lab, &id, n, "Signoff: sent back.\nThe list\r\x1b[31m is @empty", false), Response::Ok);
    wait_for("the verdict", || lab.typed("w") == "Signoff: sent back. The list is @empty \r");
    assert_eq!(open_numbers(&lab, &id), [other]);
    assert!(matches!(verdict(&lab, &id, n, "again", false), Response::Error { .. }));
    assert_eq!(lab.typed("w"), "Signoff: sent back. The list is @empty \r");
}

#[test]
fn of_two_verdicts_at_once_one_is_typed() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &["Open it"]);
    let answers: Vec<Response> = std::thread::scope(|s| {
        let both = ["Signoff: approved.", "Signoff: sent back."].map(|text| s.spawn(|| verdict(&lab, &id, n, text, false)));
        both.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(answers.iter().filter(|a| **a == Response::Ok).count(), 1, "{answers:?}");
    wait_for("the verdict", || lab.typed("w").ends_with('\r'));
    assert_eq!(lab.typed("w").matches("Signoff:").count(), 1);
}

#[test]
fn a_verdict_is_sent_whatever_it_ends_with() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &["Open it"]);
    assert!(matches!(verdict(&lab, &id, n, &"x".repeat(1601), false), Response::Error { .. }));
    assert_eq!(verdict(&lab, &id, n, "Signoff: C:\\", false), Response::Ok);
    wait_for("the verdict", || lab.typed("w") == "Signoff: C:\\ \r");
}

#[test]
fn a_verdict_is_not_typed_where_it_must_not_be() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &["Open it"]);
    let blocked = |unsent, why| assert_eq!(verdict(&lab, &id, n, "Signoff: approved.", unsent), Response::Blocked { blocked: why });
    blocked(true, Blocked::UnsentText);
    lab.used_a_tool(&id);
    blocked(false, Blocked::Working);
    lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
    blocked(false, Blocked::NeedsYou);
    lab.stop(&id, "Done.");

    let question = ready(&lab, &id, &[]);
    assert!(matches!(verdict(&lab, &id, question, "yes", false), Response::Error { .. }), "a question isn't work to sign off");
    assert_eq!(lab.typed("w"), "");
    assert_eq!(open_numbers(&lab, &id), [n, question]);
}

#[test]
fn a_verdict_is_typed_into_an_orchestrator_too() {
    let lab = Lab::start();
    let id = lab.claude("w");
    lab.ok(Request::SetOrchestrator { id: id.clone(), on: true, answers: false, instructions: None });
    let n = ready(&lab, &id, &["Open it"]);
    assert_eq!(verdict(&lab, &id, n, "Signoff: approved.", false), Response::Ok);
    wait_for("the verdict", || lab.typed("w") == "Signoff: approved.\r");
    assert!(matches!(lab.drop_issue(&id, "#858"), Response::Error { .. }), "an issue still isn't");
}

fn answer(lab: &Lab, id: &str, numbers: &[u64], asked: Option<&str>, text: &str, unsent: bool) -> Response {
    lab.d.ctl().request(&Request::SendAnswer { id: id.into(), numbers: numbers.to_vec(), asked: asked.map(Into::into), text: text.into(), unsent })
}

#[test]
fn an_answer_is_typed_once_and_closes_what_it_names() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let [a, b, c] = [(); 3].map(|_| ready(&lab, &id, &[]));
    assert_eq!(answer(&lab, &id, &[a, c], None, "Answer to question 1:\nyes", false), Response::Ok);
    wait_for("the answer", || lab.typed("w") == "Answer to question 1: yes\r");
    assert_eq!(open_numbers(&lab, &id), [b]);
    assert!(matches!(answer(&lab, &id, &[a, b], None, "again", false), Response::Error { .. }), "one of them is gone");
    assert_eq!(open_numbers(&lab, &id), [b]);
    assert_eq!(lab.typed("w"), "Answer to question 1: yes\r");
}

#[test]
fn a_plain_question_is_answered_only_if_it_is_still_that_one() {
    let lab = Lab::start();
    let id = lab.claude("w");
    lab.stop(&id, "Two ways.\n\nWhich one?");
    for asked in [Some("Another one?"), None] {
        assert!(matches!(answer(&lab, &id, &[], asked, "red", false), Response::Error { .. }), "{asked:?}");
    }
    assert_eq!(lab.typed("w"), "");
    assert_eq!(answer(&lab, &id, &[], Some("Which one?"), "red", false), Response::Ok);
    wait_for("the answer", || lab.typed("w") == "red\r");
    assert!(lab.sessions().iter().all(|s| s.question.is_none()));
}

#[test]
fn an_answer_is_not_typed_where_it_must_not_be() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &[]);
    let blocked = |unsent, why| assert_eq!(answer(&lab, &id, &[n], None, "yes", unsent), Response::Blocked { blocked: why });
    blocked(true, Blocked::UnsentText);
    lab.used_a_tool(&id);
    blocked(false, Blocked::Working);
    let writing = ready(&lab, &id, &[]);
    let refused = |n, text: &str| assert!(matches!(answer(&lab, &id, &[n], None, text, false), Response::Error { .. }), "{n}: {} characters", text.len());
    refused(writing, "yes");
    lab.hook(&id, json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write" }));
    blocked(false, Blocked::NeedsYou);
    lab.stop(&id, "Done.");

    let work = ready(&lab, &id, &["Open it"]);
    refused(work, "yes");
    refused(n, " \n ");
    refused(n, &"x".repeat(4001));
    assert_eq!(lab.typed("w"), "");
    assert_eq!(open_numbers(&lab, &id), [n, writing, work]);
}

#[test]
fn an_answer_is_typed_into_an_orchestrator_too() {
    let lab = Lab::start();
    let id = lab.claude("w");
    lab.ok(Request::SetOrchestrator { id: id.clone(), on: true, answers: false, instructions: None });
    let n = ready(&lab, &id, &[]);
    assert_eq!(answer(&lab, &id, &[n], None, "yes", false), Response::Ok);
    wait_for("the answer", || lab.typed("w") == "yes\r");
}

#[test]
fn of_two_answers_at_once_one_is_typed() {
    let lab = Lab::start();
    let id = lab.claude("w");
    let n = ready(&lab, &id, &[]);
    let answers: Vec<Response> = std::thread::scope(|s| {
        let both = ["yes", "no"].map(|text| s.spawn(|| answer(&lab, &id, &[n], None, text, false)));
        both.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(answers.iter().filter(|a| **a == Response::Ok).count(), 1, "{answers:?}");
    wait_for("the answer", || lab.typed("w").ends_with('\r'));
    assert!(["yes\r", "no\r"].contains(&lab.typed("w").as_str()));
}

/// What `gh` says about pull request 943 of the branch `work`.
fn pull_is(lab: &Lab, state: &str, draft: bool) {
    let p = json!({ "number": 943, "title": "The list", "url": "https://github.com/o/r/pull/943", "state": state, "isDraft": draft, "isCrossRepository": false });
    let fork = json!({ "number": 950, "title": "Fork", "url": "f", "state": "OPEN", "isDraft": false, "isCrossRepository": true });
    let v = json!({ "data": { "repository": { "defaultBranchRef": { "name": "trunk" }, "b0": { "nodes": [fork, p] }, "p943": p } } });
    std::fs::write(lab.path("gh/new"), v.to_string()).unwrap();
    std::fs::rename(lab.path("gh/new"), lab.path("gh/pulls.json")).unwrap();
}

fn pulls(lab: &Lab, id: &str) -> Vec<(u64, String, PullState)> {
    match lab.d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => {
            let s = sessions.into_iter().find(|s| s.id == id).unwrap();
            s.pulls.into_iter().map(|p| (p.number, p.title, p.state)).collect()
        }
        r => panic!("list: {r:?}"),
    }
}

fn on_branch(lab: &Lab, branch: &str) {
    let st = Command::new("git").args(["checkout", "-q", "-b", branch]).current_dir(&lab.shop.folder).env("HOME", lab.d.home.0.join("h")).status().unwrap();
    assert!(st.success());
}

/// claim: pr.looks
#[test]
fn a_created_pull_request_is_linked_and_its_merge_noticed() {
    let mut lab = Lab::start_with(&[("CTHUX_PULLS_MS", "100")], |_| {});
    let id = lab.claude("w");
    let bash = |command: &str, stdout: &str| {
        lab.hook(&id, json!({ "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": { "command": command }, "tool_response": { "stdout": stdout } }));
    };
    bash("gh pr view 943", "https://github.com/o/r/pull/943");
    assert_eq!(pulls(&lab, &id), []);
    // GitHub can't be asked: it is linked all the same.
    bash("gh pr create --fill", "https://github.com/o/r/pull/943");
    assert_eq!(pulls(&lab, &id), [(943, String::new(), PullState::Open)]);
    pull_is(&lab, "OPEN", true);
    wait_for("its title", || pulls(&lab, &id) == [(943, "The list".into(), PullState::Draft)]);
    lab.stop(&id, "Done.");
    pull_is(&lab, "MERGED", false);
    let merged = [(943, "The list".to_string(), PullState::Merged)];
    wait_for("the merge", || pulls(&lab, &id) == merged);
    lab.hook(&id, json!({ "hook_event_name": "SessionStart", "source": "clear" }));
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    assert_eq!(pulls(&lab, &id), merged);
}

#[test]
fn a_pull_request_is_found_by_the_branch() {
    let lab = Lab::start_with(&[("CTHUX_PULLS_MS", "100")], |_| {});
    pull_is(&lab, "OPEN", false);
    let id = lab.claude("w");
    let lead = lab.claude("lead");
    lab.ok(Request::SetOrchestrator { id: lead.clone(), on: true, answers: false, instructions: None });
    lab.move_to(&id, "");
    lab.move_to(&lead, "");
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(lab.read("gh/pull-calls"), "", "nothing to ask about on the main branch");
    on_branch(&lab, "work");
    wait_for("the pull request", || pulls(&lab, &id) == [(943, "The list".into(), PullState::Open)]);
    assert_eq!(pulls(&lab, &lead), [], "an orchestrator only visits");
    let visitor = lab.claude("visitor");
    lab.used_a_tool(&visitor);
    lab.move_to(&visitor, "");
    let looks = lab.lines("gh/pull-calls").len();
    wait_for("a few looks", || lab.lines("gh/pull-calls").len() > looks + 3);
    assert_eq!(pulls(&lab, &visitor), [], "in the middle of a turn it may only visit");
    lab.stop(&visitor, "Done.");
    wait_for("the end of the turn", || pulls(&lab, &visitor).len() == 1);
    assert!(lab.read("gh/pull-calls").contains("b0=work"));
}

/// claim: issues.no-gh
#[test]
fn pull_requests_are_read_as_soon_as_gh_is_there() {
    // Only the test makes it look: at the end of a turn, or with a list.
    let lab = Lab::start_with(&[("CTHUX_PULLS_MS", "3600000")], |_| {});
    let (gh, away) = (lab.d.stubs().join("gh"), lab.path("gh-away"));
    std::fs::rename(&gh, &away).unwrap();
    pull_is(&lab, "OPEN", false);
    on_branch(&lab, "work");
    let id = lab.claude("w");
    lab.move_to(&id, "");
    lab.stop(&id, "Done.");
    let said = || std::fs::read_to_string(lab.d.home.0.join("rlyehd.log")).unwrap().matches("can't read pull requests without gh").count();
    wait_for("the log", || said() == 1);
    std::fs::rename(&away, &gh).unwrap();
    assert_eq!(pulls(&lab, &id), []);
    assert_eq!(lab.list_issues(&[], false).problem, None);
    wait_for("the pull request", || pulls(&lab, &id) == [(943, "The list".into(), PullState::Open)]);
    assert_eq!(said(), 1);
}

#[test]
fn the_default_branch_has_no_pull_request() {
    let lab = Lab::start_with(&[("CTHUX_PULLS_MS", "100")], |_| {});
    pull_is(&lab, "OPEN", false);
    on_branch(&lab, "trunk");
    let id = lab.claude("w");
    lab.move_to(&id, "");
    wait_for("a few looks", || lab.lines("gh/pull-calls").len() > 3);
    assert_eq!(pulls(&lab, &id), []);
}

#[test]
fn a_merged_pull_request_is_not_linked_by_the_branch() {
    let lab = Lab::start_with(&[("CTHUX_PULLS_MS", "100")], |_| {});
    pull_is(&lab, "MERGED", false);
    on_branch(&lab, "work");
    let id = lab.claude("w");
    lab.move_to(&id, "");
    wait_for("a few looks", || lab.lines("gh/pull-calls").len() > 3);
    assert_eq!(pulls(&lab, &id), []);
}

#[test]
fn claude_started_again_elsewhere_works_there() {
    let lab = Lab::start_with(&[("CTHUX_PULLS_MS", "100")], |_| {});
    pull_is(&lab, "OPEN", false);
    let id = lab.claude("w");
    lab.move_to(&id, "gone");
    on_branch(&lab, "work");
    lab.started_in(&id, "");
    wait_for("the pull request", || pulls(&lab, &id).len() == 1);
}

#[test]
fn the_address_of_a_sessions_repository() {
    let lab = Lab::start();
    let of = |id: &str| match lab.d.ctl().request(&Request::RepoAddress { id: id.into() }) {
        Response::RepoAddress { url } => url,
        r => panic!("repo address: {r:?}"),
    };
    let main = lab.created_in("main", Agent::Claude, "");
    assert_eq!(of(&main).as_deref(), Some("https://github.com/o/r"));
    let other = lab.path("other");
    std::fs::create_dir_all(&other).unwrap();
    lab.hook(&main, json!({ "hook_event_name": "CwdChanged", "new_cwd": other }));
    assert_eq!(of(&main), None, "where it works now, there is no repository");
    assert_eq!(of("nobody"), None);
}
