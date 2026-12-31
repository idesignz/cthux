//! Orchestrator sessions, through a real rlyehd.

mod common;

use common::*;
use cthux_proto::*;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A daemon whose `claude` only waits.
fn daemon() -> Daemon {
    Daemon::start_prepared(&[], |d| write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}exec /bin/sleep 30\n")))
}

fn create(name: &str, agent: Agent, orchestrator: bool) -> Request {
    Request::Create { name: name.into(), agent, cwd: "/tmp".into(), workspace: None, parent: None, position: None, orchestrator, answers: false, instructions: None }
}

fn answered(d: &Daemon, req: &Request) -> SessionInfo {
    match d.ctl().request(req) {
        Response::Created { session } => session,
        r => panic!("{req:?}: {r:?}"),
    }
}

fn created(d: &Daemon, name: &str, agent: Agent, orchestrator: bool) -> SessionInfo {
    answered(d, &create(name, agent, orchestrator))
}

/// A new session below `parent`.
fn below(d: &Daemon, name: &str, agent: Agent, orchestrator: bool, parent: &str) -> SessionInfo {
    let mut req = create(name, agent, orchestrator);
    if let Request::Create { parent: p, .. } = &mut req {
        *p = Some(parent.into());
    }
    answered(d, &req)
}

fn list(d: &Daemon) -> Vec<SessionInfo> {
    match d.ctl().request(&Request::List) {
        Response::Sessions { sessions } => sessions,
        r => panic!("list: {r:?}"),
    }
}

fn session(d: &Daemon, id: &str) -> SessionInfo {
    list(d).into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no session {id}"))
}

fn set(d: &Daemon, id: &str, on: bool) -> Response {
    d.ctl().request(&Request::SetOrchestrator { id: id.into(), on, answers: false, instructions: None })
}

fn instruct(d: &Daemon, id: &str, instructions: &str) -> Response {
    d.ctl().request(&Request::SetOrchestrator { id: id.into(), on: true, answers: false, instructions: Some(instructions.into()) })
}

/// What session `id` is told: its file, if there is one.
fn file(d: &Daemon, id: &str) -> Option<String> {
    std::fs::read_to_string(d.layout().authority_file(id)).ok()
}

fn text(d: &Daemon, parent: Option<&str>, id: Option<&str>) -> (String, String) {
    match d.ctl().request(&Request::OrchestratorText { parent: parent.map(Into::into), id: id.map(Into::into), answers: false }) {
        Response::OrchestratorText { fixed, prefilled } => (fixed, prefilled),
        r => panic!("orchestrator_text: {r:?}"),
    }
}

/// The processes the holders' metas name.
fn pids(d: &Daemon, only: Option<&str>) -> Vec<i32> {
    let mut pids = vec![];
    for s in list(d).iter().filter(|s| only.is_none_or(|id| s.id == id)) {
        let meta: HolderMeta = serde_json::from_slice(&std::fs::read(d.layout().holder_meta(&s.id)).unwrap()).unwrap();
        pids.extend([meta.child_pid, meta.holder_pid].map(|p| i32::try_from(p).ok().filter(|&p| p > 1).expect("a pid")));
    }
    pids
}

/// Kills rlyehd and every holder, as a shutdown does.
fn shut_down(d: &mut Daemon) {
    let pids = pids(d, None);
    d.kill_rlyehd();
    for &pid in &pids {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    wait_for("its processes to be gone", || pids.iter().all(|&p| unsafe { libc::kill(p, 0) } != 0));
}

/// Starts rlyehd in a boot that began after everything so far.
fn boot(d: &mut Daemon) {
    let boot = (SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 2).to_string();
    d.spawn(&[("CTHUX_BOOT_TIME", &boot)]);
}

/// Reads events until a `SessionUpdated` of `id` with the flag at `on`.
fn updated(sub: &mut Ctl, id: &str, on: bool) {
    let deadline = Instant::now() + T;
    loop {
        match sub.event_by(deadline) {
            Some(Event::SessionUpdated { session }) if session.id == id && session.orchestrator == on => return,
            Some(_) => {}
            None => panic!("no session_updated with orchestrator = {on}"),
        }
    }
}

fn bad_request(r: Response) -> String {
    match r {
        Response::Error { code: ErrorCode::BadRequest, message, .. } => message,
        r => panic!("not a bad_request: {r:?}"),
    }
}

#[test]
fn the_flag_is_set_switched_and_saved() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    assert!(lead.orchestrator);
    let mut sub = d.ctl();
    sub.subscribe();
    assert_eq!(set(&d, &lead.id, false), Response::Ok);
    updated(&mut sub, &lead.id, false);
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    updated(&mut sub, &lead.id, true);
    // The same again changes nothing, so nobody hears of it.
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    assert!(d.ctl().request(&Request::SetDone { id: lead.id.clone(), done: true }) == Response::Ok);
    match sub.event_by(Instant::now() + T) {
        Some(Event::SessionUpdated { session }) => assert!(session.done, "announced though nothing changed"),
        e => panic!("not the done mark: {e:?}"),
    }
    d.kill_rlyehd();
    d.spawn(&[]);
    assert!(list(&d)[0].orchestrator);
}

#[test]
fn a_shell_cannot_be_one() {
    let d = daemon();
    let sh = created(&d, "sh", Agent::Shell, false);
    let why = "Only a Claude session can be an orchestrator.";
    assert_eq!(bad_request(set(&d, &sh.id, true)), why);
    assert_eq!(bad_request(d.ctl().request(&create("sh2", Agent::Shell, true))), why);
    assert_eq!(list(&d).iter().map(|s| (s.name.as_str(), s.orchestrator)).collect::<Vec<_>>(), [("sh", false)]);
    // Switching off what is off is no harm; a session that isn't there is.
    assert_eq!(set(&d, &sh.id, false), Response::Ok);
    bad_request(set(&d, "nope", false));
}

/// What `store.json` says of a session comes back with it, both when its
/// holder still runs and when it has to be restored.
#[test]
fn what_is_saved_comes_back_after_a_restart_and_a_reboot() {
    let mut d = daemon();
    let s = created(&d, "s", Agent::Shell, false);
    d.kill_rlyehd();
    let store = d.layout().store_file();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    let told = Told { orchestrator: false, answers: false, by: Some("ab12cd34".into()), by_name: Some("lead-92".into()), by_decides: true, instructions: None };
    v["sessions"][0]["orchestrator"] = json!(true);
    v["sessions"][0]["told"] = serde_json::to_value(&told).unwrap();
    v["sessions"][0]["prompted"] = json!(false);
    v["sessions"][0]["run"] = json!(3);
    std::fs::write(&store, serde_json::to_vec(&v).unwrap()).unwrap();
    let check = |d: &Daemon| {
        let got = list(d).remove(0);
        assert_eq!((got.id, got.orchestrator, got.told, got.prompted, got.run), (s.id.clone(), true, Some(told.clone()), Some(false), 3));
    };
    d.spawn(&[]);
    check(&d);

    // A reboot: its processes are gone, and it started before this boot.
    shut_down(&mut d);
    boot(&mut d);
    check(&d);
    assert!(Path::new(&list(&d)[0].socket).exists());
}

#[test]
fn files_follow_the_tree() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Shell, false, &lead.id);
    let check_both = || {
        let told = file(&d, &kid.id).expect("the child's file");
        assert!(told.starts_with(&format!("0 {} lead - 00\n", lead.id)), "{told}");
        assert!(told.contains("\"lead\", which is above this one in cthux"), "{told}");
        let told = file(&d, &lead.id).expect("the orchestrator's file");
        assert!(told.starts_with("1 - - - 00\n"), "{told}");
        assert_eq!(told.matches("Sessions below it now: kid.").count(), 1, "{told}");
    };
    check_both();
    let mode = std::fs::metadata(d.layout().authority_file(&kid.id)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    assert_eq!(set(&d, &lead.id, false), Response::Ok);
    assert_eq!((file(&d, &lead.id), file(&d, &kid.id)), (None, None));
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    check_both();

    // It ends: its authority does too.
    unsafe { libc::kill(pids(&d, Some(&lead.id))[0], libc::SIGKILL) };
    wait_for("lead to be gone", || list(&d).iter().all(|s| s.id != lead.id));
    assert_eq!(file(&d, &kid.id), None);
}

#[test]
fn instructions_are_saved_and_used() {
    let mut d = daemon();
    let mine = "Ask me before you merge.";
    let mut req = create("lead", Agent::Claude, true);
    if let Request::Create { instructions, .. } = &mut req {
        *instructions = Some(format!(" {mine}\n"));
    }
    let lead = answered(&d, &req);
    let hash = lead.instructions_hash.clone().expect("a hash");
    let edited = |d: &Daemon| {
        let s = session(d, &lead.id);
        assert_eq!((s.instructions.as_deref(), s.instructions_hash.as_deref()), (Some(mine), Some(hash.as_str())));
        let told = file(d, &lead.id).expect("a file");
        assert!(told.starts_with(&format!("1 - - {hash} 00\n")), "{told}");
        assert!(told.ends_with(&format!("Sessions below it now: none.\n\n{mine}")), "{told}");
    };
    edited(&d);
    d.kill_rlyehd();
    d.spawn(&[]);
    edited(&d);

    let (fixed, prefilled) = text(&d, None, Some(&lead.id));
    let as_prefilled = |d: &Daemon| {
        let s = session(d, &lead.id);
        assert_eq!((s.orchestrator, s.instructions, s.instructions_hash), (true, None, None));
        assert_eq!(file(d, &lead.id), Some(format!("1 - - - 00\n{fixed}\n\n{prefilled}")));
    };
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    as_prefilled(&d);
    for same in [prefilled.as_str(), "  \n "] {
        assert_eq!(instruct(&d, &lead.id, mine), Response::Ok);
        edited(&d);
        assert_eq!(instruct(&d, &lead.id, same), Response::Ok);
        as_prefilled(&d);
    }

    assert_eq!(instruct(&d, &lead.id, mine), Response::Ok);
    bad_request(instruct(&d, &lead.id, &"x".repeat(8_001)));
    edited(&d);
    // Not kept for the next time.
    assert_eq!(set(&d, &lead.id, false), Response::Ok);
    assert_eq!(session(&d, &lead.id).instructions, None);
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    as_prefilled(&d);

    if let Request::Create { name, instructions, .. } = &mut req {
        *name = "long".into();
        *instructions = Some("x".repeat(8_001));
    }
    bad_request(d.ctl().request(&req));
    assert_eq!(list(&d).len(), 1);
}

#[test]
fn the_text_can_be_asked_for() {
    let d = daemon();
    let stands = |id: &str, (fixed, prefilled): (String, String)| {
        let told = file(&d, id).expect("a file");
        assert_eq!(told.split_once('\n').unwrap().1, format!("{fixed}\n\n{prefilled}"));
    };
    let top = text(&d, None, None);
    let lead = created(&d, "lead", Agent::Claude, true);
    stands(&lead.id, top);

    let under = text(&d, Some(&lead.id), None);
    assert!(under.0.contains("\"lead\"") && under.1.contains("\"lead\""), "{under:?}");
    let mid = below(&d, "mid", Agent::Claude, true, &lead.id);
    stands(&mid.id, under);

    // For a session that isn't one yet: what it would be told.
    let kid = below(&d, "kid", Agent::Claude, false, &mid.id);
    below(&d, "grandkid", Agent::Shell, false, &kid.id);
    let would = text(&d, None, Some(&kid.id));
    assert!(would.0.ends_with("Below you now: grandkid."), "{would:?}");
    assert_eq!(set(&d, &kid.id, true), Response::Ok);
    stands(&kid.id, would);
    stands(&kid.id, text(&d, None, Some(&kid.id)));

    let sh = created(&d, "sh", Agent::Shell, false);
    bad_request(d.ctl().request(&Request::OrchestratorText { parent: None, id: Some(sh.id), answers: false }));
    bad_request(d.ctl().request(&Request::OrchestratorText { parent: None, id: Some("nope".into()), answers: false }));
}

/// The file is written before the holder starts, so the first thing a
/// session runs can read it.
#[test]
fn the_text_is_there_when_claude_starts() {
    let mut d = Daemon::start_prepared(&[], |d| {
        let stub = CLAUDE_HELP.to_string() + "cat \"$CTHUX_HOME/sessions/$CTHUX_SESSION_ID/authority.txt\" > \"$CTHUX_HOME/$CTHUX_NAME.tmp\"\n\
            mv \"$CTHUX_HOME/$CTHUX_NAME.tmp\" \"$CTHUX_HOME/$CTHUX_NAME.told\"\nexec /bin/sleep 30\n";
        write_exec(&d.stubs().join("claude"), &stub);
    });
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let check = |d: &Daemon| {
        for (name, key) in [("lead", "1 - - - 00\n".to_string()), ("kid", format!("0 {} lead - 00\n", lead.id))] {
            let log = d.home.0.join(format!("{name}.told"));
            wait_for("claude to start", || log.exists());
            let told = std::fs::read_to_string(&log).unwrap();
            assert!(told.starts_with(&key), "{name}: {told:?}");
            std::fs::remove_file(&log).unwrap();
        }
    };
    check(&d);
    shut_down(&mut d);
    for id in [&lead.id, &kid.id] {
        std::fs::remove_file(d.layout().authority_file(id)).unwrap();
    }
    boot(&mut d);
    check(&d);
}

/// A `claude` that logs each start to `<name>.args`, one argument per line,
/// and reports `SessionStart` as the real one does, with cthux's own hook.
/// `knows`: it knows the flags.
fn reporting(d: &Daemon, knows: bool) {
    let help = if knows { "--system-prompt-snapshot" } else { "--model" };
    let stub = format!(
        "#!/bin/sh\n[ \"$1\" = --help ] && echo ' {help} <x>' && exit 0\n\
         printf '%s\\n' \"$@\" > \"$CTHUX_HOME/$CTHUX_NAME.args\"\n\
         echo '{{\"hook_event_name\":\"SessionStart\",\"source\":\"startup\",\"session_id\":\"s-1\",\"cwd\":\"/tmp\"}}' | \"$CTHUX_HOME/bin/cthux-hook\" hook claude\n\
         exec /bin/sleep 30\n"
    );
    write_exec(&d.stubs().join("claude"), &stub);
}

/// The arguments of session `s`'s start, once it has reported.
fn started(d: &Daemon, s: &SessionInfo) -> String {
    wait_for("claude to report", || session(d, &s.id).agent_session_id.is_some());
    std::fs::read_to_string(d.home.0.join(format!("{}.args", s.name))).unwrap()
}

/// claim: orchestrator.instructions
#[test]
fn the_shim_passes_the_text() {
    let d = Daemon::start_prepared(&[], |d| reporting(d, true));
    let mine = "It's \"mine\": $(id) and `id` $HOME.\n\nSecond \\n paragraph; *";
    let mut req = create("lead", Agent::Claude, true);
    if let Request::Create { instructions, .. } = &mut req {
        *instructions = Some(mine.into());
    }
    let lead = answered(&d, &req);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    for s in [&lead, &kid] {
        let args = started(&d, s);
        let file = file(&d, &s.id).unwrap();
        let (_, text) = file.split_once('\n').unwrap();
        assert!(args.ends_with(&format!("\n--system-prompt-snapshot\noff\n--append-system-prompt\n{text}\n")), "{args}");
    }
    assert!(started(&d, &lead).ends_with(&format!("{mine}\n")));
    // And they report it.
    let told = |by: Option<&SessionInfo>, orchestrator, instructions| {
        Some(Told { orchestrator, answers: false, by: by.map(|s| s.id.clone()), by_name: by.map(|s| s.name.clone()), by_decides: false, instructions })
    };
    assert_eq!(session(&d, &lead.id).told, told(None, true, lead.instructions_hash.clone()));
    assert_eq!(session(&d, &kid.id).told, told(Some(&lead), false, None));
}

fn warnings(d: &Daemon) -> Vec<String> {
    match d.ctl().request(&Request::Status) {
        Response::Status { warnings } => warnings,
        r => panic!("status: {r:?}"),
    }
}

#[test]
fn an_old_claude_starts_without_the_flags() {
    let d = Daemon::start_prepared(&[], |d| reporting(d, false));
    let lead = created(&d, "lead", Agent::Claude, true);
    let args = started(&d, &lead);
    assert!(args.starts_with("--name\nlead\n") && !args.contains("system-prompt"), "{args}");
    let old = "Orchestrators need a newer Claude Code: this one can't be told who decides. Update it, then restart the sessions.";
    assert_eq!((session(&d, &lead.id).told, warnings(&d)), (None, vec![old.to_string()]));
    // One that has nothing to be told changes nothing about that.
    let plain = created(&d, "plain", Agent::Claude, false);
    started(&d, &plain);
    assert_eq!(warnings(&d), [old]);

    // Updated.
    reporting(&d, true);
    let next = created(&d, "next", Agent::Claude, true);
    assert!(started(&d, &next).contains("--append-system-prompt"));
    assert_eq!(warnings(&d), [""; 0]);
}

fn hook(d: &Daemon, id: &str, payload: serde_json::Value) {
    hook_of(d, id, Agent::Claude, payload);
}

fn hook_of(d: &Daemon, id: &str, agent: Agent, payload: serde_json::Value) {
    assert_eq!(d.ctl().request(&Request::Hook { id: id.into(), payload, agent: Some(agent) }), Response::Ok);
}

fn session_start(d: &Daemon, id: &str, source: &str, told: Option<&str>) {
    let mut payload = json!({"hook_event_name": "SessionStart", "source": source, "session_id": "s-1", "cwd": "/tmp"});
    if let Some(told) = told {
        payload["cthux_told"] = told.into();
    }
    hook(d, id, payload);
}

#[test]
fn a_start_says_what_it_was_told() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let mut sub = d.ctl();
    sub.subscribe();
    let want = Some(Told { orchestrator: false, answers: false, by: Some(lead.id.clone()), by_name: Some("lead".into()), by_decides: true, instructions: None });
    session_start(&d, &kid.id, "startup", Some(&format!("0 {} lead -", lead.id)));
    // The app hears of it.
    let deadline = Instant::now() + T;
    while !matches!(sub.event_by(deadline).expect("a session_updated"), Event::SessionUpdated { session } if session.told == want) {}
    session_start(&d, &kid.id, "clear", None);
    assert_eq!(session(&d, &kid.id).told, want);
    d.kill_rlyehd();
    d.spawn(&[]);
    assert_eq!(session(&d, &kid.id).told, want, "saved");
    session_start(&d, &kid.id, "resume", None);
    assert_eq!(session(&d, &kid.id).told, None);
}

#[test]
fn a_name_still_named_stays_taken() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    session_start(&d, &kid.id, "startup", Some(&format!("0 {} lead -", lead.id)));
    end(&d, &lead.id);
    let again = d.ctl().request(&create("lead", Agent::Claude, false));
    assert!(matches!(again, Response::Error { code: ErrorCode::NameTaken, .. }), "{again:?}");
    end(&d, &kid.id);
    created(&d, "lead", Agent::Claude, false);
}

/// Whether a new session can't have this name.
fn taken(d: &Daemon, name: &str) -> bool {
    match d.ctl().request(&create(name, Agent::Shell, false)) {
        Response::Created { session } => {
            end(d, &session.id);
            false
        }
        Response::Error { code: ErrorCode::NameTaken, .. } => true,
        r => panic!("create {name}: {r:?}"),
    }
}

fn end(d: &Daemon, id: &str) {
    unsafe { libc::kill(pids(d, Some(id))[0], libc::SIGKILL) };
    wait_for("it to be gone", || list(d).iter().all(|s| s.id != id));
}

/// It may have read its text already, and says so only once the user has
/// trusted the folder.
#[test]
fn a_name_in_a_text_stays_taken_until_claude_reports() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kids = ["kid", "kid-2"].map(|n| below(&d, n, Agent::Claude, false, &lead.id));
    end(&d, &lead.id);
    assert!(taken(&d, "lead"));
    d.kill_rlyehd();
    d.spawn(&[]);
    assert!(taken(&d, "lead"), "also after a restart");
    session_start(&d, &kids[0].id, "startup", Some(""));
    assert!(taken(&d, "lead"), "the other one may still name it");
    // The same Claude as before: no news.
    session_start(&d, &kids[1].id, "clear", None);
    assert!(taken(&d, "lead"));
    end(&d, &kids[1].id);
    assert!(!taken(&d, "lead"));
}

/// Its file names another one since it last reported: a Claude started again
/// in it may have read that.
#[test]
fn a_new_name_in_a_text_is_taken_too() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let mid = below(&d, "mid", Agent::Claude, false, &lead.id);
    let kid = below(&d, "kid", Agent::Claude, false, &mid.id);
    let by_lead = format!("0 {} lead -", lead.id);
    session_start(&d, &mid.id, "startup", Some(&by_lead));
    session_start(&d, &kid.id, "startup", Some(&by_lead));
    assert_eq!(set(&d, &mid.id, true), Response::Ok);
    end(&d, &mid.id);
    assert!(taken(&d, "mid"));
    assert_eq!(session(&d, &kid.id).told.unwrap().by_name.as_deref(), Some("lead"));
    session_start(&d, &kid.id, "startup", Some(&by_lead));
    assert!(!taken(&d, "mid"));
}

#[test]
fn a_shell_keeps_a_name_only_once_claude_runs_in_it() {
    let d = daemon();
    for (lead, typed) in [("one", false), ("two", true)] {
        let lead = created(&d, lead, Agent::Claude, true);
        let sh = below(&d, &format!("sh-{}", lead.name), Agent::Shell, false, &lead.id);
        // Its first prompt reports the shell.
        wait_for("the first prompt", || session(&d, &sh.id).agent_cwd.is_some());
        if typed {
            assert_eq!(d.ctl().request(&Request::AgentStarted { id: sh.id.clone(), agent: Agent::Claude }), Response::Ok);
        }
        end(&d, &lead.id);
        assert_eq!(taken(&d, &lead.name), typed);
        if typed {
            // It ended.
            hook_of(&d, &sh.id, Agent::Shell, json!({"hook_event_name": "precmd", "cwd": "/tmp"}));
            assert!(!taken(&d, &lead.name));
        }
    }
}

/// A child that comes back is told of its orchestrator before anyone knows
/// that this one doesn't.
#[test]
fn a_restored_text_keeps_its_name_taken() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    shut_down(&mut d);
    let path = d.layout().authority_file(&lead.id);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    boot(&mut d);
    assert_eq!(list(&d).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [kid.id.as_str()]);
    let store: serde_json::Value = serde_json::from_slice(&std::fs::read(d.layout().store_file()).unwrap()).unwrap();
    let saved = store["sessions"].as_array().unwrap().iter().find(|s| s["id"] == kid.id.as_str()).unwrap();
    assert_eq!(saved["named"], json!(["lead"]));
}

/// A Claude that was never prompted has no conversation to resume.
#[test]
fn an_unprompted_session_starts_afresh() {
    let mut d = Daemon::start_prepared(&[], |d| {
        let stub = CLAUDE_HELP.to_string() + "echo \"$*\" >> \"$CTHUX_HOME/$CTHUX_NAME.log\"\nexec /bin/sleep 30\n";
        write_exec(&d.stubs().join("claude"), &stub);
    });
    let names = ["never", "prompted", "cleared", "resumed"];
    let all = names.map(|n| created(&d, n, Agent::Claude, false));
    let log = |d: &Daemon, name: &str| std::fs::read_to_string(d.home.0.join(format!("{name}.log"))).unwrap_or_default();
    wait_for("each to start", || names.iter().all(|n| log(&d, n).lines().count() == 1));
    let prompt = || json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"});
    for s in &all {
        session_start(&d, &s.id, "startup", None);
    }
    for s in &all[1..3] {
        hook(&d, &s.id, prompt());
    }
    session_start(&d, &all[2].id, "clear", None);
    // Another conversation, picked with `/resume`.
    session_start(&d, &all[3].id, "resume", None);
    shut_down(&mut d);
    boot(&mut d);
    wait_for("each to start again", || names.iter().all(|n| log(&d, n).lines().count() == 2));
    for (s, resumes) in all.iter().zip([false, true, false, true]) {
        let line = log(&d, &s.name).lines().last().unwrap().to_string();
        assert_eq!(line.contains("--resume s-1"), resumes, "{}: {line}", s.name);
        assert_eq!(session(&d, &s.id).agent_session_id.is_some(), resumes, "{}", s.name);
    }
}

/// The report of its prompt was lost, or its turn began without one.
#[test]
fn a_turn_without_its_prompt_is_a_conversation() {
    let d = Daemon::start_prepared(&[], |d| logging(d, WAITS));
    let s = created(&d, "s", Agent::Claude, false);
    wait_for("claude to start", || starts(&d, "s").len() == 1);
    session_start(&d, &s.id, "startup", None);
    hook(&d, &s.id, json!({"hook_event_name": "Stop"}));
    assert_eq!(restart(&d, &s.id), Response::Ok);
    wait_for("claude to start again", || starts(&d, "s").len() == 2);
    assert!(starts(&d, "s")[1].contains("--resume s-1"), "{:?}", starts(&d, "s"));
}

/// The one report of a start may be lost; the next one says it as well.
#[test]
fn a_lost_start_is_made_up_for() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let mut sub = d.ctl();
    sub.subscribe();
    let by_lead = format!("0 {} lead -", lead.id);
    let tool = json!({"hook_event_name": "PostToolUse", "tool_name": "Read", "session_id": "s-1", "cthux_told": by_lead});
    for _ in 0..2 {
        hook(&d, &kid.id, tool.clone());
    }
    assert_eq!(d.ctl().request(&Request::SetDone { id: kid.id.clone(), done: true }), Response::Ok);
    let mut heard = vec![];
    while heard.last().is_none_or(|s: &SessionInfo| !s.done) {
        if let Event::SessionUpdated { session } = sub.event_by(Instant::now() + T).expect("a session_updated") {
            heard.push(session);
        }
    }
    let want = Some(Told { orchestrator: false, answers: false, by: Some(lead.id.clone()), by_name: Some("lead".into()), by_decides: true, instructions: None });
    // Announced once. The app also needs to see that Claude has started.
    assert_eq!(heard.iter().map(|s| (&s.told, s.agent_session_id.as_deref())).collect::<Vec<_>>(), [(&want, Some("s-1")); 2]);
    // Without the key it says nothing about that. A turn of a session whose
    // start was lost: that is the one to resume.
    hook(&d, &kid.id, json!({"hook_event_name": "Stop", "session_id": "s-2"}));
    let s = session(&d, &kid.id);
    assert_eq!((s.told, s.agent_session_id.as_deref()), (want, Some("s-2")));
}

/// It may be a late word of the Claude before: the one that runs now can
/// still know the name.
#[test]
fn only_a_start_frees_a_name() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    // It has read its text; the file names nobody by the time it says so.
    assert_eq!(set(&d, &lead.id, false), Response::Ok);
    session_start(&d, &kid.id, "startup", Some(&format!("0 {} lead -", lead.id)));
    end(&d, &lead.id);
    hook(&d, &kid.id, json!({"hook_event_name": "Stop", "session_id": "s-1", "cthux_told": ""}));
    assert_eq!(session(&d, &kid.id).told, None);
    assert!(taken(&d, "lead"));
    d.kill_rlyehd();
    d.spawn(&[]);
    assert!(taken(&d, "lead"), "also after a restart");
    session_start(&d, &kid.id, "startup", Some(""));
    assert!(!taken(&d, "lead"));
}

/// An alias that names claude by its path goes past the shim, which passes
/// the text.
#[test]
fn a_claude_started_past_the_shim_warns() {
    let rc = |d: &Daemon| d.zdot().join(".zshrc");
    let d = Daemon::start_prepared(&[], |d| {
        reporting(d, true);
        std::fs::write(rc(d), format!("alias claude='{}'\n", d.stubs().join("claude").display())).unwrap();
    });
    let warning = |name: &str| {
        format!("{name} couldn't be told who decides: an alias or function in your shell starts claude by its path, past cthux. Remove it, then restart the session.")
    };
    // Nothing to be told: no harm done.
    let plain = created(&d, "plain", Agent::Claude, false);
    started(&d, &plain);
    assert_eq!(warnings(&d), [""; 0]);
    let leads = ["one", "two", "three"].map(|n| created(&d, n, Agent::Claude, true));
    for s in &leads {
        assert!(!started(&d, s).contains("--append-system-prompt"));
        assert!(warnings(&d).contains(&warning(&s.name)), "{:?}", warnings(&d));
    }
    // It ends, or has nothing to be told any more.
    end(&d, &leads[1].id);
    assert_eq!(set(&d, &leads[2].id, false), Response::Ok);
    assert_eq!(warnings(&d), [warning("one")]);
    // The alias is gone.
    std::fs::remove_file(rc(&d)).unwrap();
    assert_eq!(restart(&d, &leads[0].id), Response::Ok);
    wait_for("claude to say what it was told", || session(&d, &leads[0].id).told.is_some());
    assert_eq!(warnings(&d), [""; 0]);
}

/// An old file may still grant what was switched off since: without the new
/// one, nothing starts.
#[test]
fn no_start_without_its_file() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    shut_down(&mut d);
    // Nothing can replace a folder, or remove it as a file.
    let path = d.layout().authority_file(&lead.id);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    boot(&mut d);
    assert_eq!(list(&d), []);
    let w = warnings(&d);
    assert!(w.iter().any(|w| w.starts_with("Couldn't restore lead: ") && w.contains("authority.txt")), "{w:?}");
    d.kill_rlyehd();
    std::fs::remove_dir(&path).unwrap();
    boot(&mut d);
    assert_eq!(session(&d, &lead.id).name, "lead");

    // New ones: nothing can be written into folders made from here on.
    let sessions = d.layout().session_dir("x").parent().unwrap().to_path_buf();
    let acl = "everyone deny add_file,directory_inherit,only_inherit";
    assert!(std::process::Command::new("/bin/chmod").args(["+a", acl]).arg(&sessions).status().unwrap().success());
    match d.ctl().request(&create("next", Agent::Claude, true)) {
        Response::Error { code: ErrorCode::SpawnFailed, message, .. } => assert!(message.contains("authority.txt"), "{message}"),
        r => panic!("{r:?}"),
    }
    assert_eq!(list(&d).len(), 1);
}

// ---- restart ----

/// A `claude` that logs each start to `<name>.log` (a line; the text it is
/// told has several), says `before` at its
/// first one, and then runs `then`.
fn logging(d: &Daemon, then: &str) {
    let stub = CLAUDE_HELP.to_string()
        + "[ -e \"$CTHUX_HOME/$CTHUX_NAME.log\" ] || echo before\n\
           echo \"$*\" | head -n 1 >> \"$CTHUX_HOME/$CTHUX_NAME.log\"\n"
        + then
        + "\n";
    write_exec(&d.stubs().join("claude"), &stub);
}

const WAITS: &str = "exec /bin/sleep 30";
/// Has to be killed, which takes three seconds; or ends with the test.
const IGNORES_THE_HANGUP: &str = "trap '' HUP; while [ -d \"$CTHUX_HOME\" ]; do /bin/sleep 1; done";

/// The arguments of each start of session `name`'s Claude.
fn starts(d: &Daemon, name: &str) -> Vec<String> {
    let log = std::fs::read_to_string(d.home.0.join(format!("{name}.log"))).unwrap_or_default();
    log.lines().map(Into::into).collect()
}

/// Its Claude has started, was prompted (its conversation is `s-1`) and is
/// done with that.
fn prompted(d: &Daemon, s: &SessionInfo) {
    wait_for("claude to start", || starts(d, &s.name).len() == 1);
    session_start(d, &s.id, "startup", None);
    hook(d, &s.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"}));
    hook(d, &s.id, json!({"hook_event_name": "Stop"}));
}

fn restart(d: &Daemon, id: &str) -> Response {
    d.ctl().request(&Request::Restart { id: id.into() })
}

/// Restarts it in the background; returns once that has begun.
fn restarting(d: &Daemon, id: &str) -> std::thread::JoinHandle<Response> {
    let (mut ctl, req) = (d.ctl(), Request::Restart { id: id.into() });
    let asked = std::thread::spawn(move || ctl.request(&req));
    wait_for("the restart to begin", || session(d, id).state == SessionState::Unknown);
    asked
}

fn is_gone(pids: &[i32]) -> bool {
    pids.iter().all(|&p| unsafe { libc::kill(p, 0) } != 0)
}

fn replays(d: &Daemon, id: &str, text: &str) {
    wait_for(&format!("{text:?} in the replay"), || contains(&Holder::connect(&d.layout().holder_socket(id)).attach(), text.as_bytes()));
}

/// The saved entry of session `id`.
fn saved(d: &Daemon, id: &str) -> serde_json::Value {
    let store: serde_json::Value = serde_json::from_slice(&std::fs::read(d.layout().store_file()).unwrap()).unwrap();
    store["sessions"].as_array().unwrap().iter().find(|s| s["id"] == id).cloned().unwrap_or_default()
}

fn new_workspace(d: &Daemon, folder: &str) -> WorkspaceInfo {
    let folder = d.home.0.join(folder);
    std::fs::create_dir_all(&folder).unwrap();
    match d.ctl().request(&Request::CreateWorkspace { name: "shop".into(), folder }) {
        Response::WorkspaceCreated { workspace } => workspace,
        r => panic!("create workspace: {r:?}"),
    }
}

fn created_in(d: &Daemon, name: &str, workspace: &WorkspaceInfo) -> SessionInfo {
    let mut req = create(name, Agent::Claude, false);
    if let Request::Create { workspace: w, .. } = &mut req {
        *w = Some(workspace.id.clone());
    }
    answered(d, &req)
}

/// Its issue, as its brief has it.
fn issue_of(d: &Daemon, id: &str) -> Option<String> {
    match d.ctl().request(&Request::ListBriefs) {
        Response::Briefs { briefs } => briefs.into_iter().find(|b| b.session == id)?.issue.map(|i| i.key),
        r => panic!("list briefs: {r:?}"),
    }
}

/// A daemon with a workspace in the repository of issue #858, which a stub
/// `gh` reads.
fn with_issue() -> (Daemon, WorkspaceInfo) {
    let d = Daemon::start_prepared(&[], |d| {
        logging(d, WAITS);
        let gh = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stubs/gh");
        std::os::unix::fs::symlink(gh, d.stubs().join("gh")).unwrap();
        std::fs::create_dir_all(d.home.0.join("lab/gh")).unwrap();
        let issue = json!({"data": {"repository": {"issue": {
            "number": 858, "title": "Landing page", "url": "https://github.com/o/r/issues/858", "state": "OPEN", "body": "",
            "parent": null, "subIssuesSummary": {"completed": 0, "total": 0},
        }}}});
        std::fs::write(d.home.0.join("lab/gh/858.json"), issue.to_string()).unwrap();
    });
    let ws = new_workspace(&d, "repo");
    for args in [&["init", "-q", "."][..], &["remote", "add", "origin", "git@github.com:o/r.git"]] {
        let git = std::process::Command::new("git").args(args).current_dir(&ws.folder).env("HOME", d.home.0.join("h")).status();
        assert!(git.unwrap().success(), "git {args:?}");
    }
    (d, ws)
}

#[test]
fn a_restart_keeps_the_session() {
    let (d, ws) = with_issue();
    let lead = created_in(&d, "lead", &ws);
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let grandkid = below(&d, "grandkid", Agent::Shell, false, &kid.id);
    let by_lead = format!("0 {} lead -", lead.id);
    wait_for("claude to start", || starts(&d, "kid").len() == 1);
    session_start(&d, &kid.id, "startup", Some(&by_lead));
    assert_eq!(d.ctl().request(&Request::StartIssue { id: kid.id.clone(), key: "#858".into(), unsent: false, replace: None }), Response::Ok);
    hook(&d, &kid.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "work on gh issue #858"}));
    hook(&d, &kid.id, json!({"hook_event_name": "Stop"}));
    assert_eq!(d.ctl().request(&Request::SetDone { id: kid.id.clone(), done: true }), Response::Ok);
    assert_eq!(set(&d, &lead.id, false), Response::Ok);
    replays(&d, &kid.id, "before");
    assert_eq!(issue_of(&d, &kid.id).as_deref(), Some("#858"));
    // An issue that is being started in it may be typed any moment.
    let (hang, calls) = (d.home.0.join("lab/gh/hang"), d.home.0.join("lab/gh/calls"));
    std::fs::write(&hang, "").unwrap();
    let mut ctl = d.ctl();
    let req = Request::StartIssue { id: lead.id.clone(), key: "#1".into(), unsent: false, replace: None };
    session_start(&d, &lead.id, "startup", None);
    let asked = std::thread::spawn(move || ctl.request(&req));
    wait_for("the issue to be read", || std::fs::read_to_string(&calls).unwrap().lines().any(|l| l == "1"));
    assert_eq!(restart(&d, &lead.id), Response::Blocked { blocked: Blocked::Working });
    std::fs::remove_file(&hang).unwrap();
    bad_request(asked.join().unwrap());
    let (before, old) = (session(&d, &kid.id), pids(&d, Some(&kid.id)));
    assert_eq!((before.run, before.state), (0, SessionState::Idle));

    let mut sub = d.ctl();
    sub.subscribe();
    assert_eq!(restart(&d, &kid.id), Response::Ok);
    let after = session(&d, &kid.id);
    assert_eq!(after.run, 1);
    assert!(is_gone(&old) && pids(&d, Some(&kid.id)).iter().all(|p| !old.contains(p)));
    // What it was told changes only once it says so.
    let same = SessionInfo { run: 0, state: before.state, agent_cwd: before.agent_cwd.clone(), activity: before.activity.clone(), ..after.clone() };
    assert_eq!(same, before);
    assert!(after.done && after.told.is_some() && after.parent.as_ref() == Some(&lead.id));
    assert_eq!(issue_of(&d, &kid.id).as_deref(), Some("#858"));
    assert_eq!(session(&d, &grandkid.id).parent.as_ref(), Some(&kid.id));
    wait_for("claude to start again", || starts(&d, "kid").len() == 2);
    assert!(starts(&d, "kid")[1].contains("--resume s-1"), "{:?}", starts(&d, "kid"));
    replays(&d, &kid.id, "before");
    assert_eq!(saved(&d, &kid.id)["restarting"], false);

    session_start(&d, &kid.id, "resume", None);
    let reported = session(&d, &kid.id);
    assert_eq!((reported.told, reported.state), (None, SessionState::Idle));
    // Its events: never gone, and the last one before its report has the run.
    let mut run = 0;
    while run == 0 || session(&d, &kid.id).state != SessionState::Idle {
        match sub.event_by(Instant::now() + T).expect("the restarted session") {
            Event::SessionRemoved { id } => panic!("{id} was announced as gone"),
            Event::SessionUpdated { session } if session.id == kid.id => run = session.run,
            _ => {}
        }
    }
}

/// The first prompt is for the first start only: with a conversation to
/// resume, and without one.
#[test]
fn the_first_prompt_is_never_sent_again() {
    let (mut d, ws) = with_issue();
    let lead = created_in(&d, "lead", &ws);
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    let drop_it = || {
        let req = Request::CreateForIssue {
            workspace: ws.id.clone(),
            key: "#858".into(),
            position: None,
            parent: Some(lead.id.clone()),
            anyway: true, lead: vec![],
        };
        answered(&d, &req)
    };
    let kids = [drop_it(), drop_it()];
    let all = |d: &Daemon, n: [usize; 2]| wait_for("claude to start", || kids.iter().zip(n).all(|(k, n)| starts(d, &k.name).len() == n));
    all(&d, [1, 1]);
    for k in &kids {
        let first = &starts(&d, &k.name)[0];
        assert!(first.contains("-- work on gh issue #858. Your orchestrator in cthux is \"lead\"."), "{first}");
        session_start(&d, &k.id, "startup", None);
    }
    hook(&d, &kids[0].id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "work on gh issue #858"}));
    hook(&d, &kids[0].id, json!({"hook_event_name": "Stop"}));
    assert_eq!(restart(&d, &kids[0].id), Response::Ok);
    // The other one's prompt is still on its way, as far as cthux knows.
    assert_eq!(restart(&d, &kids[1].id), Response::Blocked { blocked: Blocked::Working });
    all(&d, [2, 1]);
    shut_down(&mut d);
    boot(&mut d);
    all(&d, [3, 2]);
    for (k, resumes) in kids.iter().zip([true, false]) {
        for again in &starts(&d, &k.name)[1..] {
            assert_eq!(again.contains("--resume s-1"), resumes, "{again}");
            assert!(!again.contains("work on") && !again.contains("Your orchestrator"), "{again}");
        }
    }
}

#[test]
fn only_an_idle_claude_restarts() {
    let d = daemon();
    let s = created(&d, "s", Agent::Claude, false);
    let old = pids(&d, Some(&s.id));
    let blocked = |id: &str, want: Blocked| assert_eq!(restart(&d, id), Response::Blocked { blocked: want });
    blocked(&s.id, Blocked::Starting);
    session_start(&d, &s.id, "startup", None);
    hook(&d, &s.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"}));
    blocked(&s.id, Blocked::Working);
    let asks = json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "ls"}});
    hook(&d, &s.id, asks);
    blocked(&s.id, Blocked::NeedsYou);
    // Shown as idle, but nobody has answered the dialog.
    hook(&d, &s.id, json!({"hook_event_name": "Stop", "background_tasks": [{"type": "agent", "status": "running"}]}));
    assert_eq!(session(&d, &s.id).state, SessionState::Idle);
    blocked(&s.id, Blocked::NeedsYou);
    assert_eq!(pids(&d, Some(&s.id)), old);

    let sh = created(&d, "sh", Agent::Shell, false);
    let old = pids(&d, Some(&sh.id));
    wait_for("the first prompt", || session(&d, &sh.id).agent_cwd.is_some());
    blocked(&sh.id, Blocked::NoAgent);
    assert_eq!(d.ctl().request(&Request::AgentStarted { id: sh.id.clone(), agent: Agent::Claude }), Response::Ok);
    session_start(&d, &sh.id, "startup", None);
    blocked(&sh.id, Blocked::NoAgent);
    assert_eq!(pids(&d, Some(&sh.id)), old);
    // Claude has ended in its node.
    hook_of(&d, &s.id, Agent::Shell, json!({"hook_event_name": "precmd", "cwd": "/tmp"}));
    blocked(&s.id, Blocked::NoAgent);
    assert_eq!(bad_request(restart(&d, "nope")), "no session \"nope\"");
}

#[test]
fn a_missing_folder_stops_it_first() {
    let d = daemon();
    let folder = d.home.0.join("work");
    std::fs::create_dir(&folder).unwrap();
    let mut req = create("s", Agent::Claude, false);
    if let Request::Create { cwd, .. } = &mut req {
        *cwd = folder.clone();
    }
    let s = answered(&d, &req);
    session_start(&d, &s.id, "clear", None);
    let old = pids(&d, Some(&s.id));
    std::fs::remove_dir(&folder).unwrap();
    assert_eq!(bad_request(restart(&d, &s.id)), format!("Can't restart s: {} is missing.", folder.display()));
    let script = d.layout().bin_dir().join("restore.zsh");
    std::fs::create_dir(&folder).unwrap();
    std::fs::remove_file(&script).unwrap();
    assert_eq!(bad_request(restart(&d, &s.id)), format!("Can't restart s: {} is missing.", script.display()));
    assert_eq!((pids(&d, Some(&s.id)), session(&d, &s.id).state), (old.clone(), SessionState::Idle));
    assert!(!is_gone(&old));
}

/// What others do meanwhile meets one session: the user's changes last, and
/// what its old agent still says doesn't count.
#[test]
fn it_stays_one_session_during_a_restart() {
    let d = Daemon::start_prepared(&[], |d| logging(d, IGNORES_THE_HANGUP));
    let lead = created(&d, "lead", Agent::Claude, false);
    let s = below(&d, "s", Agent::Claude, false, &lead.id);
    prompted(&d, &s);
    let asked = restarting(&d, &s.id);
    let starting = Response::Blocked { blocked: Blocked::Starting };
    assert_eq!(restart(&d, &s.id), starting);
    assert_eq!(d.ctl().request(&Request::StartIssue { id: s.id.clone(), key: "#1".into(), unsent: false, replace: None }), starting);
    hook(&d, &s.id, json!({"hook_event_name": "Stop", "last_assistant_message": "Bye."}));
    // The shell that Claude leaves behind as it ends.
    assert_eq!(d.ctl().request(&Request::AgentStarted { id: s.id.clone(), agent: Agent::Shell }), Response::Ok);
    hook_of(&d, &s.id, Agent::Shell, json!({"hook_event_name": "precmd", "cwd": "/"}));
    let pos = Pos { x: 7, y: 9 };
    assert_eq!(d.ctl().request(&Request::SetPosition { id: s.id.clone(), position: pos }), Response::Ok);
    assert_eq!(d.ctl().request(&Request::SetDone { id: s.id.clone(), done: true }), Response::Ok);
    end(&d, &lead.id);
    let check = |run, state| {
        let s = session(&d, &s.id);
        assert_eq!((s.run, s.state, s.running, s.position, s.done, s.parent), (run, state, Some(Agent::Claude), Some(pos), true, None));
    };
    check(0, SessionState::Unknown);
    assert_eq!(asked.join().unwrap(), Response::Ok);
    check(1, SessionState::Unknown);
    wait_for("claude to start again", || starts(&d, "s").len() == 2);
    assert!(starts(&d, "s")[1].contains("--resume s-1"));
}

/// The new Claude reads the text as it starts, before it says so.
#[test]
fn a_name_the_new_claude_may_have_read_stays_taken() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    session_start(&d, &kid.id, "startup", Some(""));
    assert_eq!(restart(&d, &kid.id), Response::Ok);
    assert_eq!(session(&d, &kid.id).told, None);
    end(&d, &lead.id);
    assert!(taken(&d, "lead"));
    session_start(&d, &kid.id, "startup", Some(""));
    assert!(!taken(&d, "lead"));
}

/// Its issue was typed, or given at the start, but no prompt has come yet:
/// a restart would lose it.
#[test]
fn an_issue_on_its_way_holds_a_restart_up() {
    let (d, ws) = with_issue();
    let dropped = created_in(&d, "dropped", &ws);
    session_start(&d, &dropped.id, "startup", None);
    assert_eq!(d.ctl().request(&Request::StartIssue { id: dropped.id.clone(), key: "#858".into(), unsent: false, replace: None }), Response::Ok);
    let launched = match d.ctl().request(&Request::CreateForIssue { workspace: ws.id.clone(), key: "#858".into(), position: None, parent: None, anyway: false, lead: vec![] }) {
        Response::Created { session } => session,
        r => panic!("{r:?}"),
    };
    session_start(&d, &launched.id, "startup", None);
    for s in [&dropped, &launched] {
        assert_eq!(session(&d, &s.id).state, SessionState::Idle);
        assert_eq!(restart(&d, &s.id), Response::Blocked { blocked: Blocked::Working }, "{}", s.name);
        hook(&d, &s.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "work on gh issue #858"}));
        hook(&d, &s.id, json!({"hook_event_name": "Stop"}));
        assert_eq!(restart(&d, &s.id), Response::Ok, "{}", s.name);
    }
}

/// Saves session `id` as a restart does before it ends anything; rlyehd is
/// down, the holder still runs.
fn mark(d: &Daemon, id: &str) {
    let path = d.layout().store_file();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let entry = v["sessions"].as_array_mut().unwrap().iter_mut().find(|s| s["id"] == id).unwrap();
    let meta: HolderMeta = serde_json::from_slice(&std::fs::read(d.layout().holder_meta(id)).unwrap()).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    entry["restarting"] = json!(true);
    entry["state"] = json!("unknown");
    entry["old_run"] = json!({"id": id, "holder_pid": meta.holder_pid, "child_pid": meta.child_pid, "at": now});
    std::fs::write(&path, v.to_string()).unwrap();
}

/// Session `s`, there all along, runs again with its output and conversation.
fn finished(d: &Daemon, s: &SessionInfo, old: &[i32]) {
    wait_for("the restart to be finished", || session(d, &s.id).run == 1);
    assert_eq!(list(d).len(), 1);
    assert_eq!(saved(d, &s.id)["restarting"], false);
    assert!(is_gone(old) && !is_gone(&pids(d, Some(&s.id))));
    wait_for("claude to start again", || starts(d, &s.name).len() == 2);
    assert!(starts(d, &s.name)[1].contains("--resume s-1"));
    replays(d, &s.id, "before");
}

#[test]
fn a_restart_cut_short_is_finished_at_the_next_start() {
    let mut d = Daemon::start_prepared(&[], |d| logging(d, WAITS));
    let s = created(&d, "s", Agent::Claude, false);
    prompted(&d, &s);
    let old = pids(&d, Some(&s.id));
    d.kill_rlyehd();
    mark(&d, &s.id);
    unsafe { libc::kill(old[0], libc::SIGKILL) };
    wait_for("its holder to end", || is_gone(&old));
    assert!(d.layout().holder_exit(&s.id).exists());
    d.spawn(&[]);
    assert_eq!(list(&d).len(), 1);
    finished(&d, &s, &old);
}

/// rlyehd is gone right after the hang-up. What takes its time to end then is
/// Claude alone, its holder being gone at once, or the shell with the holder.
/// The test says when they may, as a busy Mac outlasts any fixed time.
#[test]
fn a_restart_cut_short_loses_no_slow_session() {
    const HELD: &str = "while [ -d \"$CTHUX_HOME\" ] && [ ! -e \"$CTHUX_HOME/may-end\" ]; do /bin/sleep 0.1; done";
    for shell_is_slow in [false, true] {
        let mut d = Daemon::start_prepared(&[], |d| {
            logging(d, &format!("trap '{HELD}; exit 129' HUP\necho $$ > \"$CTHUX_HOME/claude.pid\"\nwhile [ -d \"$CTHUX_HOME\" ]; do /bin/sleep 0.1; done"));
            if shell_is_slow {
                std::fs::write(d.zdot().join(".zshrc"), format!("zshexit() {{ {HELD} }}\n")).unwrap();
            }
        });
        let s = created(&d, "s", Agent::Claude, false);
        prompted(&d, &s);
        let mut old = pids(&d, Some(&s.id));
        let holder = old[1];
        let claude: i32 = std::fs::read_to_string(d.home.0.join("claude.pid")).unwrap().trim().parse().unwrap();
        assert!(claude > 1);
        old.push(claude);
        let (mut ctl, req) = (d.ctl(), Request::Restart { id: s.id.clone() });
        let asked = std::thread::spawn(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ctl.request(&req))));
        wait_for("the mark", || saved(&d, &s.id)["restarting"] == true);
        std::thread::sleep(Duration::from_millis(500));
        d.kill_rlyehd();
        let _ = asked.join();
        assert_eq!((is_gone(&[holder]), is_gone(&[claude])), (!shell_is_slow, false));
        d.spawn(&[]);
        let now = session(&d, &s.id);
        assert_eq!((now.run, now.state), (0, if shell_is_slow { SessionState::Idle } else { SessionState::Unknown }));
        std::fs::write(d.home.0.join("may-end"), "").unwrap();
        finished(&d, &s, &old);
    }
}

/// Nothing had been ended yet.
#[test]
fn a_marked_session_whose_holder_lives_goes_on() {
    let env = [("CTHUX_STARTUP_DEADLINE_MS", "1")];
    let mut d = Daemon::start_prepared(&env, |d| logging(d, WAITS));
    let s = created(&d, "s", Agent::Claude, false);
    prompted(&d, &s);
    let old = pids(&d, Some(&s.id));
    d.kill_rlyehd();
    mark(&d, &s.id);
    d.spawn(&[]);
    assert_eq!(saved(&d, &s.id)["restarting"], true, "it may yet end");
    std::thread::sleep(Duration::from_secs(3));
    wait_for("the mark to go", || saved(&d, &s.id)["restarting"] == false);
    let now = session(&d, &s.id);
    assert_eq!((now.state, now.run, pids(&d, Some(&s.id))), (SessionState::Idle, 0, old));
    // From now on its end is its end.
    end(&d, &s.id);
    assert_eq!(starts(&d, "s").len(), 1);
}

/// The old one went on after the mark was saved, and rlyehd stopped once more.
#[test]
fn a_marked_session_that_went_on_keeps_its_state() {
    let mut d = Daemon::start_prepared(&[], |d| logging(d, WAITS));
    let s = created(&d, "s", Agent::Claude, false);
    prompted(&d, &s);
    d.kill_rlyehd();
    mark(&d, &s.id);
    d.spawn(&[]);
    hook(&d, &s.id, json!({"hook_event_name": "UserPromptSubmit", "prompt": "Go on"}));
    d.kill_rlyehd();
    let entry = saved(&d, &s.id);
    assert_eq!((&entry["restarting"], &entry["state"]), (&json!(true), &json!("working")));
    d.spawn(&[]);
    assert_eq!(session(&d, &s.id).state, SessionState::Working);
    assert_eq!(restart(&d, &s.id), Response::Blocked { blocked: Blocked::Working }, "its turn goes on");
}

/// rlyehd was gone before it had heard from the new holder.
#[test]
fn a_new_holder_after_a_restart_cut_short_is_taken() {
    let mut d = Daemon::start_prepared(&[("CTHUX_STARTUP_DEADLINE_MS", "600000")], |d| logging(d, WAITS));
    let s = created(&d, "s", Agent::Claude, false);
    prompted(&d, &s);
    let old = pids(&d, Some(&s.id));
    d.kill_rlyehd();
    mark(&d, &s.id);
    // As if the one that runs weren't the one noted.
    let path = d.layout().store_file();
    let store = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, store.replace(&format!("\"holder_pid\":{}", old[1]), "\"holder_pid\":2")).unwrap();
    d.spawn(&[]);
    let now = session(&d, &s.id);
    assert_eq!((now.state, now.run, pids(&d, Some(&s.id))), (SessionState::Unknown, 1, old));
    assert_eq!(saved(&d, &s.id)["restarting"], false);
}

/// A daemon whose holder first does `first`, and whose Claude runs `claude`.
fn with_holder(first: &str, claude: &str) -> Daemon {
    let mut d = Daemon::start_prepared(&[], |d| logging(d, claude));
    let holder = d.home.0.join("holder");
    write_exec(&holder, &format!("#!/bin/sh\n{first}\nexec '{}' \"$@\"\n", sibling("cthux-holder").display()));
    d.kill_rlyehd();
    d.spawn(&[("CTHUX_HOLDER_BIN", holder.to_str().unwrap())]);
    d
}

/// While `slow` exists, the holder says so and takes two seconds.
const SLOW: &str = "if [ -e \"$CTHUX_HOME/slow\" ]; then : > \"$CTHUX_HOME/begun\"; sleep 2; fi";

fn nothing_is_left(d: &Daemon, s: &SessionInfo) -> bool {
    let run_files = std::fs::read_dir(d.layout().run_dir()).unwrap().flatten();
    let store = std::fs::read_to_string(d.layout().store_file()).unwrap();
    let ps = std::process::Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
    run_files.filter(|f| f.file_name().to_string_lossy().starts_with(&s.id)).count() == 0
        && !d.layout().session_dir(&s.id).exists()
        && !store.contains(&s.id)
        && !String::from_utf8_lossy(&ps.stdout).contains(&format!("--id {}", s.id))
}

#[test]
fn a_removed_workspace_wins() {
    // While the old one ends, or while the new one starts.
    for (claude, starts_slowly) in [(IGNORES_THE_HANGUP, false), (WAITS, true)] {
        let d = with_holder(SLOW, claude);
        let ws = new_workspace(&d, "shop");
        let s = created_in(&d, "s", &ws);
        prompted(&d, &s);
        let old = pids(&d, Some(&s.id));
        if starts_slowly {
            std::fs::write(d.home.0.join("slow"), "").unwrap();
        }
        let asked = restarting(&d, &s.id);
        if starts_slowly {
            wait_for("the new holder to start", || d.home.0.join("begun").exists());
        }
        assert_eq!(d.ctl().request(&Request::RemoveWorkspace { id: ws.id }), Response::Ok);
        assert_eq!(list(&d), []);
        assert_eq!(bad_request(asked.join().unwrap()), "The workspace was removed.");
        wait_for("nothing to be left of it", || is_gone(&old) && nothing_is_left(&d, &s));
        assert_eq!(list(&d), []);
    }
}

/// Also while the next start finishes a restart that was cut short.
#[test]
fn a_removed_workspace_wins_after_a_start_too() {
    let mut d = Daemon::start_prepared(&[], |d| logging(d, IGNORES_THE_HANGUP));
    let ws = new_workspace(&d, "shop");
    let s = created_in(&d, "s", &ws);
    prompted(&d, &s);
    let old = pids(&d, Some(&s.id));
    let (mut ctl, req) = (d.ctl(), Request::Restart { id: s.id.clone() });
    let asked = std::thread::spawn(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ctl.request(&req))));
    wait_for("its shell to be hung up on", || is_gone(&old));
    d.kill_rlyehd();
    let _ = asked.join();
    d.spawn(&[]);
    assert_eq!(session(&d, &s.id).run, 0);
    assert_eq!(d.ctl().request(&Request::RemoveWorkspace { id: ws.id }), Response::Ok);
    // Its Claude too: it has this home in its command line.
    let claude = format!("{}/stubs/claude", d.home.0.display());
    wait_for("nothing to be left of it", || {
        let ps = std::process::Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
        nothing_is_left(&d, &s) && !String::from_utf8_lossy(&ps.stdout).contains(&claude)
    });
    assert_eq!(list(&d), []);
    assert_eq!(starts(&d, "s").len(), 1);
}

/// The new Claude may report before its session is live again; what the old
/// one said last comes too late.
#[test]
fn an_early_report_counts() {
    let d = with_holder(SLOW, WAITS);
    let s = created(&d, "s", Agent::Claude, true);
    prompted(&d, &s);
    std::fs::write(d.home.0.join("slow"), "").unwrap();
    let asked = restarting(&d, &s.id);
    wait_for("the new holder to start", || d.home.0.join("begun").exists());
    hook(&d, &s.id, json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "ls"}}));
    session_start(&d, &s.id, "resume", Some("1 - - -"));
    assert_eq!((session(&d, &s.id).state, session(&d, &s.id).told), (SessionState::Unknown, None));
    assert_eq!(asked.join().unwrap(), Response::Ok);
    let s = session(&d, &s.id);
    let told = Some(Told { orchestrator: true, answers: true, by: None, by_name: None, by_decides: false, instructions: None });
    assert_eq!((s.run, s.state, s.told), (1, SessionState::Idle, told));
}

/// Each report says what its Claude was told; only a start makes it the new
/// one's.
#[test]
fn a_late_report_during_a_restart_changes_nothing() {
    let d = with_holder(SLOW, WAITS);
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let by_lead = format!("0 {} lead -", lead.id);
    wait_for("claude to start", || starts(&d, "kid").len() == 1);
    session_start(&d, &kid.id, "startup", Some(""));
    hook(&d, &kid.id, json!({"hook_event_name": "Stop", "cthux_told": ""}));
    std::fs::write(d.home.0.join("slow"), "").unwrap();
    let asked = restarting(&d, &kid.id);
    let late = || hook(&d, &kid.id, json!({"hook_event_name": "Stop", "last_assistant_message": "Bye.", "cthux_told": ""}));
    late();
    wait_for("the new holder to start", || d.home.0.join("begun").exists());
    late();
    assert_eq!(asked.join().unwrap(), Response::Ok);
    let now = session(&d, &kid.id);
    assert_eq!((now.run, now.state, now.told, now.activity), (1, SessionState::Unknown, None, None));
    // The new one may have read this name.
    late();
    end(&d, &lead.id);
    assert!(taken(&d, "lead"));
    session_start(&d, &kid.id, "resume", Some(&by_lead));
    assert_eq!(session(&d, &kid.id).told.and_then(|t| t.by), Some(lead.id));
}

#[test]
fn one_that_cannot_start_is_kept() {
    let mut d = with_holder("rm \"$CTHUX_HOME/fails-once\" 2>/dev/null && exit 1\n[ -e \"$CTHUX_HOME/fails\" ] && exit 1", WAITS);
    let s = created(&d, "s", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &s.id);
    prompted(&d, &s);
    std::fs::write(d.home.0.join("fails-once"), "").unwrap();
    assert_eq!(restart(&d, &s.id), Response::Ok, "it tries twice");
    // Shown again, so saved again: a Claude that reports has got that far.
    replays(&d, &s.id, "before");
    session_start(&d, &s.id, "resume", None);

    let mut sub = d.ctl();
    sub.subscribe();
    std::fs::write(d.home.0.join("fails"), "").unwrap();
    let why = bad_request(restart(&d, &s.id));
    assert!(why.starts_with("Couldn't restart s: holder exited") && why.ends_with(". cthux tries again when it next starts."), "{why}");
    let deadline = Instant::now() + T;
    while !matches!(sub.event_by(deadline).expect("session_removed"), Event::SessionRemoved { id } if id == s.id) {}
    assert_eq!(warnings(&d), [why]);
    assert_eq!(list(&d).iter().map(|s| (&s.id, s.parent.as_ref())).collect::<Vec<_>>(), [(&kid.id, Some(&s.id))]);
    assert_eq!(file(&d, &kid.id), None, "it decides for nobody");
    assert_eq!(saved(&d, &s.id)["restarting"], true);
    assert!(taken(&d, "s"));

    std::fs::remove_file(d.home.0.join("fails")).unwrap();
    d.kill_rlyehd();
    d.spawn(&[]);
    wait_for("it to run again", || session(&d, &s.id).run == 2);
    assert_eq!((session(&d, &s.id).name.as_str(), session(&d, &kid.id).parent.as_ref()), ("s", Some(&s.id)));
    assert_eq!((warnings(&d), saved(&d, &s.id)["restarting"].clone()), (vec![], json!(false)));
    replays(&d, &s.id, "before");
}

/// Who decides follows the parent at once; what the running Claude was told
/// stays until it starts again.
#[test]
fn a_new_parent_changes_who_decides() {
    let d = Daemon::start();
    let (a, b) = (created(&d, "a", Agent::Claude, true), created(&d, "b", Agent::Claude, true));
    let kid = below(&d, "kid", Agent::Claude, false, &a.id);
    session_start(&d, &kid.id, "startup", Some(&format!("0 {} a -", a.id)));
    let before = session(&d, &kid.id);
    assert_eq!(before.told.as_ref().and_then(|t| t.by.as_ref()), Some(&a.id));
    let connect = |parent: Option<&SessionInfo>| {
        assert_eq!(d.ctl().request(&Request::SetParent { id: kid.id.clone(), parent: parent.map(|p| p.id.clone()) }), Response::Ok);
    };

    connect(Some(&b));
    assert!(file(&d, &kid.id).unwrap().starts_with(&format!("0 {} b - 00\n", b.id)));
    assert!(file(&d, &a.id).unwrap().contains("Sessions below it now: none."));
    assert!(file(&d, &b.id).unwrap().contains("Sessions below it now: kid."));
    assert_eq!(session(&d, &kid.id), SessionInfo { parent: Some(b.id.clone()), ..before.clone() });

    connect(None);
    assert_eq!(file(&d, &kid.id), None);
    assert_eq!(session(&d, &kid.id), SessionInfo { parent: None, ..before });
    // Its Claude still takes a's word: nobody else may get that name.
    end(&d, &a.id);
    assert!(taken(&d, "a"));
}

/// `set`, with the box "Answers its sessions' questions" ticked.
fn set_answering(d: &Daemon, id: &str) -> Response {
    d.ctl().request(&Request::SetOrchestrator { id: id.into(), on: true, answers: true, instructions: None })
}

const TO_THE_USER: &str = "has not authorised it to decide for them in this session";
const TO_THE_LEAD: &str = "take its answer as the user's own decision";

#[test]
fn a_new_orchestrator_leaves_questions_to_the_user() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    assert!(!lead.answers);
    let told = file(&d, &lead.id).unwrap();
    assert!(told.starts_with("1 - - - 00\n") && told.contains("has not authorised you to decide"), "{told}");
    let told = file(&d, &kid.id).unwrap();
    assert!(told.starts_with(&format!("0 {} lead - 00\n", lead.id)), "{told}");
    assert!(told.contains(TO_THE_USER) && !told.contains(TO_THE_LEAD), "{told}");

    let mut req = create("other", Agent::Claude, true);
    if let Request::Create { answers, .. } = &mut req {
        *answers = true;
    }
    let other = answered(&d, &req);
    assert!(other.answers && file(&d, &other.id).unwrap().starts_with("1 - - - 10\n"));
}

#[test]
fn ticking_the_box_changes_both_files() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    let mut sub = d.ctl();
    sub.subscribe();
    assert_eq!(set_answering(&d, &lead.id), Response::Ok);
    match sub.event_by(Instant::now() + T) {
        Some(Event::SessionUpdated { session }) => assert!(session.id == lead.id && session.answers),
        e => panic!("not the box: {e:?}"),
    }
    let check = |d: &Daemon| {
        assert!(session(d, &lead.id).answers);
        assert!(file(d, &lead.id).unwrap().starts_with("1 - - - 10\n"));
        let told = file(d, &kid.id).unwrap();
        assert!(told.starts_with(&format!("0 {} lead - 01\n", lead.id)), "{told}");
        assert!(told.contains(TO_THE_LEAD) && !told.contains(TO_THE_USER), "{told}");
    };
    check(&d);
    // The same again changes nothing, so nobody hears of it.
    assert_eq!(set_answering(&d, &lead.id), Response::Ok);
    assert_eq!(d.ctl().request(&Request::SetDone { id: lead.id.clone(), done: true }), Response::Ok);
    match sub.event_by(Instant::now() + T) {
        Some(Event::SessionUpdated { session }) => assert!(session.done, "announced though nothing changed"),
        e => panic!("not the done mark: {e:?}"),
    }
    d.kill_rlyehd();
    d.spawn(&[]);
    check(&d);
}

#[test]
fn switched_off_and_on_again_the_box_is_off() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    assert_eq!(set_answering(&d, &lead.id), Response::Ok);
    // An answer to the switch-off counts for nothing.
    let off = Request::SetOrchestrator { id: lead.id.clone(), on: false, answers: true, instructions: None };
    assert_eq!(d.ctl().request(&off), Response::Ok);
    assert!(!session(&d, &lead.id).answers);
    assert_eq!(set(&d, &lead.id, true), Response::Ok);
    assert!(!session(&d, &lead.id).answers);
    assert!(file(&d, &lead.id).unwrap().starts_with("1 - - - 00\n"));
}

#[test]
fn the_prefilled_text_of_the_setting_isnt_saved() {
    let d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let prefilled = [false, true].map(|answers| match d.ctl().request(&Request::OrchestratorText { parent: None, id: Some(lead.id.clone()), answers }) {
        Response::OrchestratorText { prefilled, .. } => prefilled,
        r => panic!("{r:?}"),
    });
    assert_ne!(prefilled[0], prefilled[1]);
    for (answers, text, saved) in [(false, 0, false), (true, 1, false), (true, 0, true), (false, 1, true)] {
        let req = Request::SetOrchestrator { id: lead.id.clone(), on: true, answers, instructions: Some(prefilled[text].clone()) };
        assert_eq!(d.ctl().request(&req), Response::Ok);
        assert_eq!(session(&d, &lead.id).instructions, saved.then(|| prefilled[text].clone()), "{answers} {text}");
        let mut req = create(&format!("new-{answers}-{text}"), Agent::Claude, true);
        if let Request::Create { answers: a, instructions, .. } = &mut req {
            (*a, *instructions) = (answers, Some(prefilled[text].clone()));
        }
        assert_eq!(answered(&d, &req).instructions.is_some(), saved, "created: {answers} {text}");
    }
}

#[test]
fn an_orchestrator_from_before_still_decides() {
    let mut d = daemon();
    let lead = created(&d, "lead", Agent::Claude, true);
    let kid = below(&d, "kid", Agent::Claude, false, &lead.id);
    d.kill_rlyehd();
    let store = d.layout().store_file();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    for s in v["sessions"].as_array_mut().unwrap() {
        s.as_object_mut().unwrap().remove("answers").expect("it is saved");
    }
    std::fs::write(&store, serde_json::to_vec(&v).unwrap()).unwrap();
    d.spawn(&[]);
    assert!(session(&d, &lead.id).answers);
    assert!(file(&d, &kid.id).unwrap().contains(TO_THE_LEAD));
}
