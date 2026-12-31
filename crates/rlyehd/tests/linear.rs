//! Issues from Linear through a real `rlyehd`, with stand-ins for Linear,
//! `gh` and `claude` (`tests/fixtures/stubs`).

mod common;

use common::{wait_for, Daemon, T};
use cthux_proto::*;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Long enough for something unwanted to show.
const A_WHILE: Duration = Duration::from_millis(500);

/// A daemon with a workspace `web` in a repository of the GitHub project
/// `o/r`. The stand-ins read from and log to the folder `lab` in its home.
struct Lab {
    d: Daemon,
    web: WorkspaceInfo,
}

fn team(id: &str, key: &str) -> LinearTeam {
    LinearTeam { id: id.into(), key: key.into(), name: "Webshop".into() }
}

fn shop() -> IssueSource {
    IssueSource::Linear { team: team("t1", "SHOP") }
}

fn node(n: u32, title: &str) -> Value {
    json!({
        "identifier": format!("SHOP-{n}"), "title": title, "url": format!("https://linear.app/acme/issue/SHOP-{n}/x"),
        "updatedAt": "2026-01-01T00:00:00.000Z", "description": "The text.", "archivedAt": null,
        "assignee": null, "parent": null, "state": { "type": "started" }, "children": { "nodes": [] },
    })
}

fn page(nodes: &[Value]) -> Value {
    json!({ "nodes": nodes, "pageInfo": { "hasNextPage": false, "endCursor": null } })
}

impl Lab {
    fn start() -> Lab {
        let stubs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs");
        let helper = stubs.join("cthux-brief").display().to_string();
        let env = [("CTHUX_BRIEF_BIN", helper.as_str()), ("CTHUX_STARTUP_DEADLINE_MS", "600000")];
        let d = Daemon::start_prepared(&env, |d| {
            for stub in ["gh", "claude"] {
                std::os::unix::fs::symlink(stubs.join(stub), d.stubs().join(stub)).unwrap();
            }
            let path = format!("path=('{}' /usr/bin /bin /usr/sbin /sbin)\n", d.stubs().display());
            std::fs::write(d.zdot().join(".zprofile"), path).unwrap();
            for dir in ["gh", "linear"] {
                std::fs::create_dir_all(d.home.0.join("lab").join(dir)).unwrap();
            }
        });
        let repo = d.home.0.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for args in [&["init", "-q", "."][..], &["remote", "add", "origin", "git@github.com:o/r.git"]] {
            assert!(Command::new("git").args(args).current_dir(&repo).env("HOME", d.home.0.join("h")).status().unwrap().success());
        }
        let web = match d.ctl().request(&Request::CreateWorkspace { name: "web".into(), folder: repo }) {
            Response::WorkspaceCreated { workspace } => workspace,
            r => panic!("{r:?}"),
        };
        let lab = Lab { d, web };
        lab.answer("Viewer", json!({ "viewer": { "name": "Ada", "organization": { "name": "Acme" } } }));
        lab.list(&[]);
        lab
    }

    /// Connected, and `web` has its issues from the team SHOP.
    fn with_shop() -> Lab {
        let lab = Lab::start();
        assert_eq!(lab.connect("lin_api_good"), LinearStatus::Connected { name: "Ada".into(), organisation: "Acme".into() });
        lab.source(shop());
        lab
    }

    fn path(&self, name: &str) -> PathBuf {
        self.d.home.0.join("lab").join(name)
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap_or_default()
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path("new"), text).unwrap();
        std::fs::rename(self.path("new"), self.path(name)).unwrap();
    }

    fn answer(&self, query: &str, data: Value) {
        self.write(&format!("linear/{query}.json"), &json!({ "data": data }).to_string());
    }

    fn list(&self, issues: &[Value]) {
        self.answer("Issues", json!({ "teams": { "nodes": [{ "id": "t1" }] }, "own": page(&[]), "all": page(issues) }));
        self.answer("Subs", json!({ "issues": page(&[]) }));
    }

    fn issue(&self, n: u32, title: &str) {
        self.answer(&format!("Issue-{n}"), json!({ "issues": { "nodes": [node(n, title)] } }));
    }

    fn github_issue(&self, n: u32) {
        let issue = json!({ "number": n, "title": "Old", "url": "u", "state": "OPEN", "body": "", "parent": null, "subIssuesSummary": { "completed": 0, "total": 0 } });
        self.write(&format!("gh/{n}.json"), &json!({ "data": { "repository": { "issue": issue } } }).to_string());
    }

    fn ask(&self, req: Request) -> Response {
        self.d.ctl().request(&req)
    }

    fn connect(&self, key: &str) -> LinearStatus {
        match self.ask(Request::ConnectLinear { key: Secret::new(key) }) {
            Response::Linear { status } => status,
            r => panic!("{r:?}"),
        }
    }

    fn status(&self) -> LinearStatus {
        match self.ask(Request::GetLinear) {
            Response::Linear { status } => status,
            r => panic!("{r:?}"),
        }
    }

    fn source(&self, source: IssueSource) {
        assert_eq!(self.ask(Request::SetIssueSource { workspace: self.web.id.clone(), source }), Response::Ok);
    }

    fn issues(&self) -> IssueList {
        self.issues_if(false)
    }

    /// `asked`: by the user, not by the clock.
    fn issues_if(&self, asked: bool) -> IssueList {
        match self.ask(Request::ListIssues { workspace: self.web.id.clone(), asked }) {
            Response::Issues { list } => list,
            r => panic!("{r:?}"),
        }
    }

    fn hook(&self, id: &str, payload: Value) {
        assert_eq!(self.ask(Request::Hook { id: id.into(), payload, agent: None }), Response::Ok);
    }

    /// A Claude session that is ready for a prompt.
    fn claude(&self, name: &str, folder: &str) -> String {
        let cwd = self.web.folder.join(folder);
        std::fs::create_dir_all(&cwd).unwrap();
        let req = Request::Create {
            name: name.into(),
            agent: Agent::Claude,
            cwd: cwd.clone(),
            workspace: Some(self.web.id.clone()),
            parent: None,
            position: None,
            orchestrator: false,
            answers: false,
            instructions: None,
        };
        let Response::Created { session } = self.ask(req) else { panic!("no session") };
        wait_for("claude to start", || self.path(&format!("typed-{name}")).exists());
        self.hook(&session.id, json!({ "hook_event_name": "SessionStart", "source": "startup", "cwd": cwd }));
        session.id
    }

    fn drop_on(&self, id: &str, key: &str) -> Response {
        self.ask(Request::StartIssue { id: id.into(), key: key.into(), unsent: false, replace: None })
    }

    fn linked(&self, id: &str) -> Option<String> {
        match self.ask(Request::ListBriefs) {
            Response::Briefs { briefs } => briefs.into_iter().find(|b| b.session == id)?.issue.map(|i| i.key),
            r => panic!("{r:?}"),
        }
    }

    fn workspace(&self) -> WorkspaceInfo {
        match self.ask(Request::ListWorkspaces) {
            Response::Workspaces { workspaces } => workspaces.into_iter().find(|w| w.id == self.web.id).unwrap(),
            r => panic!("{r:?}"),
        }
    }
}

// ---- setting it up ----

#[test]
fn a_refused_key_isnt_kept() {
    let lab = Lab::start();
    assert_eq!(lab.status(), LinearStatus::NotConnected);
    lab.write("linear/status", "401");
    assert_eq!(lab.connect("lin_api_bad"), LinearStatus::KeyRefused);
    std::fs::remove_file(lab.path("linear/status")).unwrap();
    assert_eq!(lab.status(), LinearStatus::NotConnected);
    assert_eq!(lab.connect("not a key"), LinearStatus::KeyRefused);
    let connected = LinearStatus::Connected { name: "Ada".into(), organisation: "Acme".into() };
    assert_eq!(lab.connect(" lin_api_good\n"), connected);
    lab.write("linear/status", "500");
    assert_eq!(lab.connect("lin_api_other"), LinearStatus::Failed);
    std::fs::remove_file(lab.path("linear/status")).unwrap();
    assert_eq!(std::fs::read_to_string(lab.d.home.0.join("linear-key")).unwrap(), "lin_api_good");
    assert_eq!(lab.status(), connected);
}

#[test]
fn disconnecting_forgets_the_key() {
    let lab = Lab::with_shop();
    assert_eq!(lab.ask(Request::DisconnectLinear), Response::Ok);
    assert_eq!(lab.status(), LinearStatus::NotConnected);
    assert!(!lab.d.home.0.join("linear-key").exists());
    assert_eq!(lab.issues().problem, Some(IssueProblem::SignedOut));
    assert_eq!(lab.workspace().issues, shop(), "the team stays");
}

#[test]
fn the_key_is_in_no_file_and_no_log() {
    let lab = Lab::with_shop();
    lab.issue(7, "Footer");
    let id = lab.claude("w", "");
    assert_eq!(lab.drop_on(&id, "SHOP-7"), Response::Ok);
    lab.write("linear/status", "500");
    lab.issues();
    let out = Command::new("grep").args(["-rlF", "lin_api_good"]).arg(&lab.d.home.0).output().unwrap();
    let files = String::from_utf8(out.stdout).unwrap();
    assert_eq!(files.trim(), lab.d.home.0.join("linear-key").to_str().unwrap());
}

#[test]
fn teams_are_listed_by_name() {
    let lab = Lab::with_shop();
    let of = |id: &str, name: &str| json!({ "id": id, "key": id.to_uppercase(), "name": name });
    lab.answer("Teams", json!({ "teams": page(&[of("b", "Webshop"), of("a", "app")]) }));
    match lab.ask(Request::ListLinearTeams) {
        Response::LinearTeams { teams, problem: None } => assert_eq!(teams.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["app", "Webshop"]),
        r => panic!("{r:?}"),
    }
}

#[test]
fn the_source_and_the_key_are_kept_over_a_restart() {
    let mut lab = Lab::with_shop();
    lab.d.kill_rlyehd();
    lab.d.spawn(&[]);
    assert_eq!(lab.workspace().issues, shop());
    lab.list(&[node(7, "Footer")]);
    assert_eq!(lab.issues().issues[0].key, "SHOP-7");
}

#[test]
fn a_new_source_forgets_the_links() {
    let lab = Lab::with_shop();
    lab.issue(7, "Footer");
    let id = lab.claude("w", "");
    assert_eq!(lab.drop_on(&id, "SHOP-7"), Response::Ok);
    lab.source(shop());
    assert_eq!(lab.linked(&id).as_deref(), Some("SHOP-7"), "the same source changes nothing");
    let mut sub = lab.d.ctl();
    sub.subscribe();
    lab.source(IssueSource::Github);
    assert_eq!(lab.linked(&id), None);
    let deadline = Instant::now() + T;
    while !matches!(sub.event_by(deadline).expect("no event"), Event::WorkspaceUpdated { workspace } if workspace.issues == IssueSource::Github) {}
    assert!(matches!(lab.ask(Request::List), Response::Sessions { sessions } if sessions.iter().any(|s| s.id == id)));
    // Nothing blocks the next one.
    lab.github_issue(12);
    assert_eq!(lab.drop_on(&id, "#12"), Response::Ok);
}

#[test]
fn a_new_source_looks_at_the_folders() {
    let lab = Lab::start();
    lab.connect("lin_api_good");
    lab.issue(469, "Search");
    let id = lab.claude("w", ".claude/worktrees/shop-469");
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.linked(&id), None);
    lab.source(shop());
    wait_for("the link", || lab.linked(&id).as_deref() == Some("SHOP-469"));
}

#[test]
fn an_answer_of_the_old_source_links_nothing() {
    let lab = Lab::start();
    lab.connect("lin_api_good");
    lab.github_issue(12);
    lab.write("gh/hang", "");
    let id = lab.claude("w", "");
    lab.hook(&id, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "work on #12" }));
    wait_for("the lookup", || lab.read("gh/calls").contains("12"));
    lab.source(shop());
    std::fs::remove_file(lab.path("gh/hang")).unwrap();
    std::thread::sleep(A_WHILE);
    assert_eq!(lab.linked(&id), None);
}

#[test]
fn a_drop_during_the_change_types_nothing() {
    let lab = Lab::start();
    lab.connect("lin_api_good");
    lab.github_issue(12);
    lab.write("gh/hang", "");
    let id = lab.claude("w", "");
    let requests = [
        Request::StartIssue { id: id.clone(), key: "#12".into(), unsent: false, replace: None },
        Request::CreateForIssue { workspace: lab.web.id.clone(), key: "#12".into(), position: None, parent: None, anyway: false, lead: vec![] },
    ];
    std::thread::scope(|s| {
        let drops = requests.map(|r| s.spawn(|| lab.ask(r)));
        wait_for("both to read", || lab.read("gh/calls").lines().count() == 2);
        lab.source(shop());
        std::fs::remove_file(lab.path("gh/hang")).unwrap();
        for d in drops {
            match d.join().unwrap() {
                Response::Error { message, .. } => assert_eq!(message, "The issues of this workspace come from somewhere else now. Drop it again."),
                r => panic!("{r:?}"),
            }
        }
    });
    assert_eq!((lab.read("typed-w").as_str(), lab.linked(&id)), ("", None));
}

// ---- working with its issues ----

#[test]
fn a_drop_types_the_phrase_and_links() {
    let lab = Lab::with_shop();
    lab.issue(754, "Cart");
    let id = lab.claude("w", "");
    assert_eq!(lab.drop_on(&id, "SHOP-754"), Response::Ok);
    wait_for("the phrase", || lab.read("typed-w") == "work on linear issue SHOP-754\r");
    assert_eq!(lab.linked(&id).as_deref(), Some("SHOP-754"));
}

#[test]
fn a_canvas_drop_names_the_session_for_the_issue() {
    let lab = Lab::with_shop();
    lab.issue(754, "Cart");
    let req = Request::CreateForIssue { workspace: lab.web.id.clone(), key: "SHOP-754".into(), position: None, parent: None, anyway: false, lead: vec![] };
    let Response::Created { session } = lab.ask(req) else { panic!("no session") };
    assert_eq!(session.name, "shop-754");
    wait_for("the prompt", || lab.read("prompt-shop-754") == "work on linear issue SHOP-754");
}

#[test]
fn a_mention_and_a_folder_name_the_issue() {
    let lab = Lab::with_shop();
    lab.issue(469, "Search");
    lab.issue(754, "Cart");
    let folder = lab.claude("w", ".claude/worktrees/shop-469");
    wait_for("the link", || lab.linked(&folder).as_deref() == Some("SHOP-469"));
    let told = lab.claude("v", "");
    lab.hook(&told, json!({ "hook_event_name": "UserPromptSubmit", "prompt": "work on shop-754" }));
    wait_for("the link", || lab.linked(&told).as_deref() == Some("SHOP-754"));
}

#[test]
fn a_revoked_key_is_told() {
    let lab = Lab::with_shop();
    lab.list(&[node(7, "Footer")]);
    assert_eq!((lab.issues().issues.len(), lab.issues().problem), (1, None));
    lab.write("linear/status", "401");
    assert_eq!(lab.issues().problem, Some(IssueProblem::KeyRefused));
    assert_eq!(lab.status(), LinearStatus::KeyRefused);
}

/// claim: linear.denied
#[test]
fn a_denied_key_is_only_asked_for_again_by_the_user() {
    let mut lab = Lab::with_shop();
    let key = lab.d.home.0.join("linear-key");
    lab.d.kill_rlyehd();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o000)).unwrap();
    lab.d.spawn(&[]);
    assert_eq!(lab.issues().problem, Some(IssueProblem::KeyDenied));
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(lab.issues().problem, Some(IssueProblem::KeyDenied));
    assert_eq!(lab.issues_if(true).problem, None);
}

#[test]
fn a_renamed_team_keeps_its_place() {
    let lab = Lab::with_shop();
    lab.issue(7, "Footer");
    let id = lab.claude("w", "");
    assert_eq!(lab.drop_on(&id, "SHOP-7"), Response::Ok);
    let named = |key: &str, name: &str| IssueSource::Linear { team: LinearTeam { id: "t1".into(), key: key.into(), name: name.into() } };
    lab.source(named("SHOP", "Shop"));
    assert_eq!((lab.workspace().issues, lab.linked(&id).as_deref()), (named("SHOP", "Shop"), Some("SHOP-7")));
    // Its issues have other keys now.
    lab.source(named("STORE", "Shop"));
    assert_eq!((lab.workspace().issues, lab.linked(&id)), (named("STORE", "Shop"), None));
}

#[test]
fn a_team_out_of_sight_is_told() {
    let lab = Lab::with_shop();
    lab.answer("Issues", json!({ "teams": { "nodes": [] }, "own": page(&[]), "all": page(&[]) }));
    assert_eq!(lab.issues().problem, Some(IssueProblem::TeamGone));
}

#[test]
fn a_missing_issue_starts_nothing() {
    let lab = Lab::with_shop();
    lab.answer("Issue-9", json!({ "issues": { "nodes": [] } }));
    let id = lab.claude("w", "");
    assert!(matches!(lab.drop_on(&id, "SHOP-9"), Response::Error { message, .. } if message == "Couldn't read SHOP-9."));
}

#[test]
fn a_long_list_is_read_in_pages_and_uncountable_subs_arent_counted() {
    let lab = Lab::with_shop();
    let sub = json!({ "state": { "type": "started" }, "parent": { "identifier": "SHOP-1" } });
    let more = |nodes: Vec<Value>| json!({ "nodes": nodes, "pageInfo": { "hasNextPage": true, "endCursor": "c" } });
    let first = (1..=250).map(|n| node(n, "A")).collect();
    let second = (251..=500).map(|n| node(n, "B")).collect();
    lab.answer("Issues", json!({ "teams": { "nodes": [{ "id": "t1" }] }, "own": page(&[]), "all": more(first) }));
    lab.answer("More", json!({ "all": more(second) }));
    lab.answer("Subs", json!({ "issues": page(&[sub.clone()]) }));
    let list = lab.issues();
    assert_eq!((list.issues.len(), list.more, list.problem), (500, true, None));
    let first = |list: IssueList| list.issues.into_iter().find(|i| i.key == "SHOP-1").unwrap().subs;
    assert_eq!(first(lab.issues()), Some(SubIssues { done: 0, total: 1 }));
    lab.answer("Subs", json!({ "issues": more(vec![sub]) }));
    assert_eq!(first(lab.issues()), None);
}

/// claim: linear.pulls
#[test]
fn pull_requests_are_still_found_on_github() {
    let lab = Lab::with_shop();
    let id = lab.claude("w", "");
    let pull = json!({ "number": 943, "title": "The list", "url": "https://github.com/o/r/pull/943", "state": "OPEN", "isDraft": false });
    lab.write("gh/pulls.json", &json!({ "data": { "repository": { "defaultBranchRef": { "name": "main" }, "p943": pull } } }).to_string());
    lab.hook(&id, json!({
        "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": { "command": "gh pr create" },
        "tool_response": { "stdout": "https://github.com/o/r/pull/943\n" },
    }));
    wait_for("the pull request", || match lab.ask(Request::List) {
        Response::Sessions { sessions } => sessions.iter().any(|s| s.id == id && s.pulls.iter().any(|p| p.title == "The list")),
        r => panic!("{r:?}"),
    });
}

#[test]
fn linear_sub_issues_are_listed() {
    let lab = Lab::with_shop();
    let mut sub = node(2, "Pay by invoice");
    sub["team"] = json!({ "id": "t1" });
    sub["state"] = json!({ "type": "unstarted", "name": "Todo" });
    lab.answer("OpenSubs", json!({ "subs": page(&[sub]), "below": page(&[]) }));
    match lab.ask(Request::ListSubIssues { workspace: lab.web.id.clone(), key: "SHOP-1".into() }) {
        Response::SubIssues { list } => {
            let s = &list.issues[0];
            assert_eq!((s.issue.key.as_str(), s.issue.status.as_deref(), s.start.as_deref(), s.writing), ("SHOP-2", Some("Todo"), Some("The text."), true));
        }
        r => panic!("{r:?}"),
    }
}
