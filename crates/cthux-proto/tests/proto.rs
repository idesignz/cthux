use cthux_proto::*;
use std::collections::HashSet;

const KINDS: [FrameKind; 9] = [
    FrameKind::Hello, FrameKind::Attach, FrameKind::Input, FrameKind::Resize,
    FrameKind::Replay, FrameKind::Output, FrameKind::Exited, FrameKind::Error, FrameKind::Watch,
];

fn drain(d: &mut FrameDecoder) -> Vec<Frame> {
    let mut v = vec![];
    while let Some(f) = d.next_frame().unwrap() {
        v.push(f);
    }
    v
}

#[test]
fn a_session_from_before_plain_questions_has_none() {
    let old = r#"{"id":"a","name":"a","agent":"claude","cwd":"/","state":"idle","socket":"/s","agent_session_id":null}"#;
    assert_eq!(serde_json::from_str::<SessionInfo>(old).unwrap().question, None);
}

#[test]
fn frame_roundtrip_all_kinds() {
    for kind in KINDS {
        for payload in [vec![], vec![0xff], vec![7u8; 1024 * 1024]] {
            let f = Frame { kind, payload };
            let mut buf = vec![];
            encode(&f, &mut buf);
            let mut d = FrameDecoder::new();
            d.push(&buf);
            assert_eq!(d.next_frame().unwrap(), Some(f));
            assert_eq!(d.next_frame().unwrap(), None);
        }
    }
}

#[test]
fn decoder_handles_split_and_coalesced_reads() {
    let frames = vec![
        Frame { kind: FrameKind::Input, payload: b"hello".to_vec() },
        Frame { kind: FrameKind::Output, payload: vec![] },
        Frame { kind: FrameKind::Replay, payload: vec![1, 2, 3] },
    ];
    let mut buf = vec![];
    for f in &frames {
        encode(f, &mut buf);
    }
    let mut d = FrameDecoder::new();
    let mut got = vec![];
    for b in &buf {
        d.push(&[*b]);
        got.extend(drain(&mut d));
    }
    assert_eq!(got, frames);
    let mut d = FrameDecoder::new();
    d.push(&buf);
    assert_eq!(drain(&mut d), frames);
}

#[test]
fn decoder_rejects_oversize_frame() {
    let mut d = FrameDecoder::new();
    let mut hdr = vec![FrameKind::Output as u8];
    hdr.extend_from_slice(&((MAX_FRAME + 1) as u32).to_be_bytes());
    d.push(&hdr);
    assert!(d.next_frame().is_err());
}

#[test]
fn size_hello_exited_payloads_roundtrip() {
    let s = Size { cols: 200, rows: 50 };
    assert_eq!(parse_size(&size_payload(s)).unwrap(), s);
    assert_eq!(parse_hello(&hello_payload()).unwrap(), 2);
    for c in [0, 1, -9] {
        assert_eq!(parse_exited(&exited_payload(c)).unwrap(), c);
    }
}

#[test]
fn control_json_shapes() {
    let r = Request::Create { name: "issue-1".into(), agent: Agent::Claude, cwd: "/tmp".into(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None };
    assert_eq!(
        serde_json::to_string(&r).unwrap(),
        r#"{"op":"create","name":"issue-1","agent":"claude","cwd":"/tmp"}"#
    );
    let e = Event::StateChanged { id: "ab12cd34".into(), state: SessionState::NeedsYou };
    assert_eq!(
        serde_json::to_string(&e).unwrap(),
        r#"{"type":"state_changed","id":"ab12cd34","state":"needs_you"}"#
    );
}

#[test]
fn version_and_shutdown_json_shapes() {
    assert_eq!(serde_json::to_string(&Request::Version).unwrap(), r#"{"op":"version"}"#);
    assert_eq!(serde_json::to_string(&Request::Shutdown).unwrap(), r#"{"op":"shutdown"}"#);
    let v = Response::Version { version: "0.1.0".into(), build: "0123abcd".into(), proto: CONTROL_PROTO_VERSION, pid: 42 };
    let json = r#"{"type":"version","version":"0.1.0","build":"0123abcd","proto":21,"pid":42}"#;
    assert_eq!(serde_json::to_string(&v).unwrap(), json);
    assert_eq!(serde_json::from_str::<Response>(json).unwrap(), v);
}

#[test]
fn build_id_is_a_sha256_prefix() {
    assert_eq!(build_id(b"abc"), "ba7816bf8f01cfea");
    assert_ne!(build_id(b"abc"), build_id(b"abd"));
}

#[test]
fn unknown_event_types_parse_as_unknown() {
    // A newer rlyehd may send event types this build doesn't know; they
    // must not end the subscription.
    let e: Event = serde_json::from_str(r#"{"type":"session_moved","id":"ab12cd34","to":3}"#).unwrap();
    assert_eq!(e, Event::Unknown);
    let e: Event = serde_json::from_str(r#"{"type":"session_removed","id":"ab12cd34"}"#).unwrap();
    assert_eq!(e, Event::SessionRemoved { id: "ab12cd34".into() });
}

#[test]
fn validate_name_accepts() {
    for n in ["main", "issue-1", "a.b_c-9", &"a".repeat(40)] {
        assert!(validate_name(n).is_ok(), "{n}");
    }
}

#[test]
fn validate_name_rejects() {
    for n in ["", "-x", "a b", "a'b; rm -rf ~", "ü", "🐙", &"a".repeat(41)] {
        assert!(validate_name(n).is_err(), "{n}");
    }
}

#[test]
fn suggest_name_finds_first_free() {
    assert_eq!(suggest_name(&["issue-1", "issue-1-2"], "issue-1"), "issue-1-3");
}

#[test]
fn socket_path_limit() {
    let long = Layout { home: format!("/{}", "x".repeat(89)).into() };
    assert!(check_socket_path(&long.holder_socket("ab12cd34")).is_err());
    let ok = Layout { home: "/tmp/c".into() };
    assert!(check_socket_path(&ok.holder_socket("ab12cd34")).is_ok());
}

#[test]
fn session_ids_are_8_hex() {
    let mut seen = HashSet::new();
    for _ in 0..1000 {
        let id = new_session_id();
        assert_eq!(id.len(), 8);
        assert!(id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        assert!(seen.insert(id));
    }
}

#[test]
fn decoder_skips_unknown_kind() {
    let a = Frame { kind: FrameKind::Input, payload: b"one".to_vec() };
    let b = Frame { kind: FrameKind::Output, payload: b"two".to_vec() };
    let mut buf = vec![];
    encode(&a, &mut buf);
    buf.push(200);
    buf.extend_from_slice(&3u32.to_be_bytes());
    buf.extend_from_slice(b"xyz");
    encode(&b, &mut buf);
    // Coalesced.
    let mut d = FrameDecoder::new();
    d.push(&buf);
    assert_eq!(drain(&mut d), vec![a.clone(), b.clone()]);
    // Byte by byte.
    let mut d = FrameDecoder::new();
    let mut got = vec![];
    for x in &buf {
        d.push(&[*x]);
        got.extend(drain(&mut d));
    }
    assert_eq!(got, vec![a, b]);
}

#[test]
fn suggest_name_respects_max_len() {
    let wanted = "a".repeat(40);
    let s = suggest_name(&[wanted.as_str()], &wanted);
    assert!(s.len() <= 40, "{s}");
    assert!(validate_name(&s).is_ok(), "{s}");
    assert!(s.ends_with("-2"), "{s}");
    // Multi-digit suffixes still fit.
    let taken: Vec<String> = (2..=10).map(|n| format!("{}-{n}", &wanted[..40 - 1 - n.to_string().len()])).collect();
    let mut taken_refs: Vec<&str> = taken.iter().map(|s| s.as_str()).collect();
    taken_refs.push(&wanted);
    let s = suggest_name(&taken_refs, &wanted);
    assert!(s.len() <= 40 && validate_name(&s).is_ok(), "{s}");
    assert!(s.ends_with("-11"), "{s}");
    assert!(!taken_refs.contains(&s.as_str()));
}

const PLAN1_SESSION: &str = r#"{"id":"ab12cd34","name":"s1","agent":"shell","cwd":"/tmp","state":"idle","socket":"/x.sock","agent_session_id":null}"#;

#[test]
fn plan1_session_json_still_parses() {
    let s: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert!(s.workspace.is_none() && s.parent.is_none() && s.position.is_none());
    assert!(!s.done && s.agent_cwd.is_none() && s.activity.is_none());
}

#[test]
fn plan1_create_request_still_parses() {
    let r: Request = serde_json::from_str(r#"{"op":"create","name":"s1","agent":"shell","cwd":"/tmp"}"#).unwrap();
    assert_eq!(
        r,
        Request::Create { name: "s1".into(), agent: Agent::Shell, cwd: "/tmp".into(), workspace: None, parent: None, position: None, orchestrator: false, answers: false, instructions: None }
    );
}

#[test]
fn new_shapes() {
    let r = Request::SetPosition { id: "ab12cd34".into(), position: Pos { x: 10, y: -4 } };
    assert_eq!(
        serde_json::to_string(&r).unwrap(),
        r#"{"op":"set_position","id":"ab12cd34","position":{"x":10,"y":-4}}"#
    );
    let session: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    let e = Event::SessionUpdated { session };
    assert!(serde_json::to_string(&e).unwrap().starts_with(r#"{"type":"session_updated""#));
    let ws = WorkspaceInfo { id: DEFAULT_WORKSPACE_ID.into(), name: "default".into(), folder: "/tmp".into(), tidy: false, issues: Default::default() };
    let r = Response::Workspaces { workspaces: vec![ws.clone()] };
    assert!(serde_json::to_string(&r).unwrap().starts_with(r#"{"type":"workspaces""#));
    assert!(serde_json::to_string(&Event::WorkspaceAdded { workspace: ws.clone() }).unwrap().contains(r#""type":"workspace_added""#));
    assert!(serde_json::to_string(&Response::WorkspaceCreated { workspace: ws }).unwrap().contains(r#""type":"workspace_created""#));
    assert_eq!(serde_json::to_string(&Request::ListWorkspaces).unwrap(), r#"{"op":"list_workspaces"}"#);
    assert_eq!(serde_json::to_string(&Request::SetDone { id: "a".into(), done: true }).unwrap(), r#"{"op":"set_done","id":"a","done":true}"#);
    assert_eq!(serde_json::to_string(&Request::SetTitle { id: "a".into(), title: Some("PDF".into()) }).unwrap(), r#"{"op":"set_title","id":"a","title":"PDF"}"#);
    assert_eq!(serde_json::from_str::<Request>(r#"{"op":"set_title","id":"a"}"#).unwrap(), Request::SetTitle { id: "a".into(), title: None });
}

#[test]
fn plan2_session_json_parses_with_running_none() {
    let s: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert_eq!(s.running, None);
}

#[test]
fn plan3_session_json_parses() {
    let s: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert_eq!(s.agent_session_cwd, None);
}

#[test]
fn v4_shapes() {
    assert_eq!(serde_json::to_string(&Request::Status).unwrap(), r#"{"op":"status"}"#);
    let st = Response::Status { warnings: vec!["a".into()] };
    let json = r#"{"type":"status","warnings":["a"]}"#;
    assert_eq!(serde_json::to_string(&st).unwrap(), json);
    assert_eq!(serde_json::from_str::<Response>(json).unwrap(), st);
    let ev = Event::Warnings { warnings: vec![] };
    let json = r#"{"type":"warnings","warnings":[]}"#;
    assert_eq!(serde_json::to_string(&ev).unwrap(), json);
    assert_eq!(serde_json::from_str::<Event>(json).unwrap(), ev);
    let l = Layout { home: "/h".into() };
    assert_eq!(l.scrollback_file("ab"), std::path::PathBuf::from("/h/sessions/ab/scrollback"));
    assert_eq!(l.restore_dump("ab"), std::path::PathBuf::from("/h/sessions/ab/restore.bin"));
}

#[test]
fn v5_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 5);
    assert_eq!(
        serde_json::to_string(&Request::SetTidy { workspace: "w".into(), tidy: true }).unwrap(),
        r#"{"op":"set_tidy","workspace":"w","tidy":true}"#
    );
    let ws = WorkspaceInfo { id: "w".into(), name: "W".into(), folder: "/tmp".into(), tidy: true, issues: Default::default() };
    let json = serde_json::to_string(&Event::WorkspaceUpdated { workspace: ws.clone() }).unwrap();
    assert!(json.starts_with(r#"{"type":"workspace_updated""#), "{json}");
    assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), Event::WorkspaceUpdated { workspace: ws });
    let plan4: WorkspaceInfo = serde_json::from_str(r#"{"id":"w","name":"W","folder":"/tmp"}"#).unwrap();
    assert!(!plan4.tidy);
    let s: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert_eq!(s.created_at, None);
}

#[test]
fn running_agent_falls_back_to_agent() {
    let mut s: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert_eq!(s.running_agent(), Agent::Shell);
    s.running = Some(Agent::Claude);
    assert_eq!(s.running_agent(), Agent::Claude);
}

#[test]
fn legacy_hook_request_parses() {
    let r: Request = serde_json::from_str(r#"{"op":"hook","id":"a","payload":{}}"#).unwrap();
    assert_eq!(r, Request::Hook { id: "a".into(), payload: serde_json::json!({}), agent: None });
    assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"op":"hook","id":"a","payload":{}}"#);
    let r = Request::Hook { id: "a".into(), payload: serde_json::json!({}), agent: Some(Agent::Claude) };
    assert!(serde_json::to_string(&r).unwrap().ends_with(r#""agent":"claude"}"#));
}

#[test]
fn message_shapes() {
    assert_eq!(
        serde_json::to_string(&Request::AgentStarted { id: "ab12cd34".into(), agent: Agent::Claude }).unwrap(),
        r#"{"op":"agent_started","id":"ab12cd34","agent":"claude"}"#
    );
    assert_eq!(serde_json::to_string(&Request::ListMessages).unwrap(), r#"{"op":"list_messages"}"#);
    let message = MessageInfo {
        id: 7,
        from: Some("ab12cd34".into()),
        from_name: "main".into(),
        to: None,
        to_name: "outsider".into(),
        text: "hi".into(),
        summary: Some("greeting".into()),
        at: 1_700_000_000_000,
        read: false,
    };
    let v = serde_json::to_value(Event::Message { message: message.clone() }).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"type":"message","message":{"id":7,"from":"ab12cd34","from_name":"main","to":null,
            "to_name":"outsider","text":"hi","summary":"greeting","at":1700000000000u64,"read":false}})
    );
    let e: Event = serde_json::from_value(v).unwrap();
    assert_eq!(e, Event::Message { message: message.clone() });
    assert_eq!(serde_json::from_str::<Event>(r#"{"type":"from_the_future"}"#).unwrap(), Event::Unknown);
    let r = serde_json::to_string(&Response::Messages { messages: vec![message] }).unwrap();
    assert!(r.starts_with(r#"{"type":"messages""#));
    assert_eq!(Layout { home: "/h".into() }.messages_file(), std::path::PathBuf::from("/h/messages.json"));
}

#[test]
fn watch_kind() {
    assert_eq!(FrameKind::from_u8(9).unwrap(), FrameKind::Watch);
}

#[test]
fn unknown_kind_is_skipped() {
    let hello = Frame { kind: FrameKind::Hello, payload: hello_payload() };
    let mut buf = vec![10u8];
    buf.extend_from_slice(&2u32.to_be_bytes());
    buf.extend_from_slice(b"zz");
    encode(&hello, &mut buf);
    let mut d = FrameDecoder::new();
    d.push(&buf);
    assert_eq!(drain(&mut d), vec![hello]);
}

#[test]
fn many_frames_in_one_push() {
    let frames: Vec<Frame> = (0..10_000u32)
        .map(|i| Frame { kind: FrameKind::Output, payload: format!("chunk-{i}").into_bytes() })
        .collect();
    let mut buf = vec![];
    for f in &frames {
        encode(f, &mut buf);
    }
    let mut d = FrameDecoder::new();
    d.push(&buf);
    assert_eq!(drain(&mut d), frames);
}

#[test]
fn v6_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 6);
    assert_eq!(
        serde_json::to_string(&Request::StartIssue { id: "a".into(), key: "#858".into(), unsent: true, replace: None }).unwrap(),
        r##"{"op":"start_issue","id":"a","key":"#858","unsent":true}"##
    );
    let r: Request = serde_json::from_str(r##"{"op":"start_issue","id":"a","key":"#858"}"##).unwrap();
    assert_eq!(r, Request::StartIssue { id: "a".into(), key: "#858".into(), unsent: false, replace: None });
    assert_eq!(serde_json::to_string(&Request::ListBriefs).unwrap(), r#"{"op":"list_briefs"}"#);
    assert_eq!(serde_json::to_string(&Request::DismissSuggestion { id: "a".into() }).unwrap(), r#"{"op":"dismiss_suggestion","id":"a"}"#);
    assert_eq!(
        serde_json::to_string(&Request::SetBriefWriter { writer: BriefWriter::Claude }).unwrap(),
        r#"{"op":"set_brief_writer","writer":"claude"}"#
    );
    let issue = IssueRef { key: "#799".into(), title: "T".into(), url: "https://x/799".into(), open: true, subs: None };
    let v = serde_json::to_value(Response::Blocked { blocked: Blocked::HasIssue { issue: issue.clone() } }).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"type":"blocked","blocked":{"reason":"has_issue","issue":
            {"key":"#799","title":"T","url":"https://x/799","open":true,"subs":null}}})
    );
    assert_eq!(serde_json::from_value::<Response>(v).unwrap(), Response::Blocked { blocked: Blocked::HasIssue { issue } });
    assert_eq!(serde_json::to_string(&Response::Blocked { blocked: Blocked::NoAgent }).unwrap(), r#"{"type":"blocked","blocked":{"reason":"no_agent"}}"#);
    for reason in ["no_agent", "needs_you", "starting", "working", "unsent_text", "not_open"] {
        let json = format!(r#"{{"reason":"{reason}"}}"#);
        let blocked: Blocked = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&blocked).unwrap(), json);
    }
    let e: Event = serde_json::from_str(r#"{"type":"brief","brief":{"session":"a"}}"#).unwrap();
    assert_eq!(e, Event::Brief { brief: BriefInfo { session: "a".into(), ..Default::default() } });
    let Event::Brief { brief } = e else { unreachable!() };
    assert_eq!(brief.issue, None);
    assert!(brief.done.is_empty() && brief.questions.is_empty() && brief.so_far.is_empty());
    assert!(!brief.writing && !brief.failed && !brief.not_picked_up);
    assert_eq!(brief.written_by, None);
    let list: IssueList = serde_json::from_str(r#"{"workspace":"w"}"#).unwrap();
    assert!(list.issues.is_empty() && !list.more && list.problem.is_none());
    assert_eq!(serde_json::to_string(&IssueProblem::SignedOut).unwrap(), r#""signed_out""#);
    assert_eq!(BriefWriter::default(), BriefWriter::Apple);
    let type_of = |v: serde_json::Value| v["type"].as_str().unwrap().to_string();
    let settings = BriefSettings { writer: BriefWriter::Apple, apple_problem: None };
    let responses = [
        (type_of(serde_json::to_value(Response::Issues { list }).unwrap()), "issues"),
        (type_of(serde_json::to_value(Response::Briefs { briefs: vec![] }).unwrap()), "briefs"),
        (type_of(serde_json::to_value(Response::BriefSettings { settings: settings.clone() }).unwrap()), "brief_settings"),
        (type_of(serde_json::to_value(Response::Blocked { blocked: Blocked::NoAgent }).unwrap()), "blocked"),
    ];
    let events = [
        (type_of(serde_json::to_value(Event::BriefSettingsChanged { settings }).unwrap()), "brief_settings_changed"),
        (type_of(serde_json::to_value(Event::Brief { brief: BriefInfo::default() }).unwrap()), "brief"),
    ];
    for (got, want) in responses.iter().chain(events.iter()) {
        assert_eq!(got, want);
    }
    for (r, _) in &responses {
        assert!(events.iter().all(|(e, _)| e != r), "{r} is both a response and an event type");
    }
    assert_eq!(serde_json::from_str::<Event>(r#"{"type":"brief_settings","settings":{}}"#).unwrap(), Event::Unknown);
    assert_eq!(serde_json::from_str::<Event>(r#"{"type":"from_the_future"}"#).unwrap(), Event::Unknown);
    let b: BriefInfo = serde_json::from_str(r#"{"session":"a","so_far":[{"text":"t","at":1}]}"#).unwrap();
    assert_eq!(b.so_far, vec![Report { text: "t".into(), at: 1 }]);
    let s: BriefSettings = serde_json::from_str(r#"{"writer":"apple"}"#).unwrap();
    assert_eq!(s.apple_problem, None);
    assert_eq!(Layout { home: "/h".into() }.briefs_file(), std::path::PathBuf::from("/h/briefs.json"));
}

#[test]
fn v7_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 7);
    for (position, json) in [
        (Some(Pos { x: 1, y: 2 }), r##"{"op":"create_for_issue","workspace":"w","key":"#858","position":{"x":1,"y":2}}"##),
        (None, r##"{"op":"create_for_issue","workspace":"w","key":"#858"}"##),
    ] {
        let r = Request::CreateForIssue { workspace: "w".into(), key: "#858".into(), position, parent: None, anyway: false, lead: vec![] };
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
}

#[test]
fn v8_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 8);
    let r = Request::RemoveWorkspace { id: "w".into() };
    let json = r#"{"op":"remove_workspace","id":"w"}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let e = Event::WorkspaceRemoved { id: "w".into() };
    let json = r#"{"type":"workspace_removed","id":"w"}"#;
    assert_eq!(serde_json::to_string(&e).unwrap(), json);
    assert_eq!(serde_json::from_str::<Event>(json).unwrap(), e);
}

#[test]
fn v9_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 9);
    let r = Request::CreateForIssue { workspace: "w".into(), key: "#858".into(), position: None, parent: Some("a".into()), anyway: true, lead: vec![] };
    let json = r##"{"op":"create_for_issue","workspace":"w","key":"#858","parent":"a","anyway":true}"##;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let r = Request::StartIssue { id: "a".into(), key: "#858".into(), unsent: false, replace: Some("#799".into()) };
    let json = r##"{"op":"start_issue","id":"a","key":"#858","unsent":false,"replace":"#799"}"##;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let issue = IssueRef { key: "#858".into(), title: "T".into(), url: "https://x/858".into(), open: true, subs: None };
    let r = Blocked::AlreadyOn { session: "b".into(), name: "web-858".into(), issue };
    let json = r##"{"reason":"already_on","session":"b","name":"web-858","issue":{"key":"#858","title":"T","url":"https://x/858","open":true,"subs":null}}"##;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Blocked>(json).unwrap(), r);
    let r = Request::SetOrchestrator { id: "a".into(), on: true, answers: false, instructions: None };
    let json = r#"{"op":"set_orchestrator","id":"a","on":true}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let r = Request::SetOrchestrator { id: "a".into(), on: true, answers: false, instructions: Some("Ask me.".into()) };
    let json = r#"{"op":"set_orchestrator","id":"a","on":true,"instructions":"Ask me."}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let r = Request::Restart { id: "a".into() };
    let json = r#"{"op":"restart","id":"a"}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let r = Request::OrchestratorText { parent: Some("p".into()), id: None, answers: false };
    let json = r#"{"op":"orchestrator_text","parent":"p"}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let r = Response::OrchestratorText { fixed: "F".into(), prefilled: "P".into() };
    let json = r#"{"type":"orchestrator_text","fixed":"F","prefilled":"P"}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Response>(json).unwrap(), r);
    // An older app's request: no orchestrator.
    let json = r#"{"op":"create","name":"s","agent":"claude","cwd":"/tmp"}"#;
    assert!(matches!(serde_json::from_str::<Request>(json).unwrap(), Request::Create { orchestrator: false, answers: false, instructions: None, .. }));
    // An older rlyehd's session.
    let json = r#"{"id":"a","name":"s","agent":"claude","cwd":"/w","state":"idle","socket":"/s","agent_session_id":null}"#;
    let s: SessionInfo = serde_json::from_str(json).unwrap();
    assert_eq!((s.orchestrator, s.told, s.prompted, s.run), (false, None, None, 0));
    assert_eq!((s.instructions, s.instructions_hash), (None, None));
}

/// Before there was a choice, every orchestrator decided.
#[test]
fn without_the_new_fields_an_orchestrator_decides() {
    let json = r#"{"id":"a","name":"s","agent":"claude","cwd":"/w","state":"idle","socket":"/s","agent_session_id":null,"orchestrator":true}"#;
    assert!(serde_json::from_str::<SessionInfo>(json).unwrap().answers);
    let told: Told = serde_json::from_str(r#"{"orchestrator":false,"by":"ab","by_name":"lead"}"#).unwrap();
    assert!(told.answers && told.by_decides);
}

#[test]
fn v10_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 10);
    for (parent, json) in [(Some("p".into()), r#"{"op":"set_parent","id":"a","parent":"p"}"#), (None, r#"{"op":"set_parent","id":"a"}"#)] {
        let r = Request::SetParent { id: "a".into(), parent };
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
}

#[test]
fn issue_session_names() {
    let long = "a".repeat(40);
    for (workspace, key, want) in [
        ("web", "#858", "web-858"),
        ("WEB", "#858", "web-858"),
        ("My  Shop!", "#7", "my-shop-7"),
        ("Umzüge Groß", "#7", "umzuege-gross-7"),
        ("🚚 / 東京", "#858", "issue-858"),
        ("shop", "SHOP-12", "shop-12"),
        ("Web", "SHOP-12", "shop-12"),
        (long.as_str(), "#12345", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-12345"),
        // Cut right after a dash.
        ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbb", "#12345", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaa-12345"),
    ] {
        let name = issue_session_name(workspace, key);
        assert_eq!(name, want);
        assert!(validate_name(&name).is_ok(), "{name}");
        // What a taken name turns into keeps the whole number.
        assert_eq!(suggest_name(&[want], want), format!("{want}-2"));
    }
}

#[test]
fn v11_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 11);
    for (r, json) in [
        (Request::MarkChild { by: "a".into(), name: "kid".into(), done: true }, r#"{"op":"mark_child","by":"a","name":"kid","done":true}"#),
        (Request::CloseChild { by: "a".into(), name: "kid".into() }, r#"{"op":"close_child","by":"a","name":"kid"}"#),
        (Request::SetUnsent { id: "a".into(), unsent: true }, r#"{"op":"set_unsent","id":"a","unsent":true}"#),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
}

/// Without `answers`, an orchestrator leaves questions to the user.
#[test]
fn v12_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 12);
    for (r, json) in [
        (Request::SetOrchestrator { id: "a".into(), on: true, answers: true, instructions: None }, r#"{"op":"set_orchestrator","id":"a","on":true,"answers":true}"#),
        (Request::SetOrchestrator { id: "a".into(), on: true, answers: false, instructions: None }, r#"{"op":"set_orchestrator","id":"a","on":true}"#),
        (Request::OrchestratorText { parent: None, id: Some("a".into()), answers: true }, r#"{"op":"orchestrator_text","id":"a","answers":true}"#),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
}

#[test]
fn v13_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 13);
    for (r, json) in [
        (Request::AskUser { by: "a".into(), text: "Which?".into(), about: None, anyway: false, steps: vec![] }, r#"{"op":"ask_user","by":"a","text":"Which?"}"#),
        (Request::AskUser { by: "a".into(), text: "Which?".into(), about: Some("kid".into()), anyway: true, steps: vec![] }, r#"{"op":"ask_user","by":"a","text":"Which?","about":"kid","anyway":true}"#),
        (Request::CloseAsked { by: "a".into(), numbers: vec![1, 2] }, r#"{"op":"close_asked","by":"a","numbers":[1,2]}"#),
        (Request::ListAsked { by: "a".into() }, r#"{"op":"list_asked","by":"a"}"#),
        (Request::DismissQuestion { id: "a".into(), number: Some(3) }, r#"{"op":"dismiss_question","id":"a","number":3}"#),
        (Request::DismissQuestion { id: "a".into(), number: None }, r#"{"op":"dismiss_question","id":"a"}"#),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
    let open = vec![AskedQuestion { number: 3, text: "Which?".into(), steps: vec![], about: Some("b".into()), about_name: Some("kid".into()), at: 7, stage: AskedStage::Writing, context: None }];
    let r = Response::Asked { number: Some(3), open };
    let json = r#"{"type":"asked","number":3,"open":[{"number":3,"text":"Which?","steps":[],"about":"b","about_name":"kid","at":7,"stage":"writing"}]}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Response>(json).unwrap(), r);
    for (stage, json) in [(AskedStage::Open, r#""open""#), (AskedStage::Replied, r#""replied""#)] {
        assert_eq!(serde_json::to_string(&stage).unwrap(), json);
    }
    let old = serde_json::from_str::<SessionInfo>(PLAN1_SESSION).unwrap();
    assert_eq!((old.asked, old.waiting_since, old.dialog), (vec![], None, 0));
}

#[test]
fn v14_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 14);
    for (r, json) in [
        (
            Request::AskUser { by: "a".into(), text: "The list".into(), about: None, anyway: false, steps: vec!["Open it".into()] },
            r#"{"op":"ask_user","by":"a","text":"The list","steps":["Open it"]}"#,
        ),
        (
            Request::SendVerdict { id: "a".into(), number: 3, text: "Signoff: approved.".into(), unsent: true },
            r#"{"op":"send_verdict","id":"a","number":3,"text":"Signoff: approved.","unsent":true}"#,
        ),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
    let old = r#"{"number":3,"text":"Which?","about":null,"about_name":null,"at":7,"stage":"open"}"#;
    assert_eq!(serde_json::from_str::<AskedQuestion>(old).unwrap().steps, [""; 0]);
}

#[test]
fn v15_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 15);
    let p = PullRequest { repo: "o/r".into(), number: 9, url: "u".into(), title: "T".into(), state: PullState::Merged };
    let json = r#"{"repo":"o/r","number":9,"url":"u","title":"T","state":"merged"}"#;
    assert_eq!(serde_json::to_string(&p).unwrap(), json);
    assert_eq!(serde_json::from_str::<PullRequest>(json).unwrap(), p);
    for (state, json) in [(PullState::Open, r#""open""#), (PullState::Draft, r#""draft""#), (PullState::Closed, r#""closed""#)] {
        assert_eq!(serde_json::to_string(&state).unwrap(), json);
    }
    assert_eq!(serde_json::from_str::<SessionInfo>(PLAN1_SESSION).unwrap().pulls, []);
}

#[test]
fn v16_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 16);
    let r = Request::SendNotice { id: "a".into(), unsent: true };
    let json = r#"{"op":"send_notice","id":"a","unsent":true}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    let c = Clash { with: "b".into(), files: vec!["src/x".into()], count: 7 };
    let json = r#"{"with":"b","files":["src/x"],"count":7}"#;
    assert_eq!(serde_json::to_string(&c).unwrap(), json);
    assert_eq!(serde_json::from_str::<Clash>(json).unwrap(), c);
    let old: SessionInfo = serde_json::from_str(PLAN1_SESSION).unwrap();
    assert_eq!((old.clashes, old.notice), (vec![], false));
}

#[test]
fn v17_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 17);
    for (r, json) in [
        (
            Request::SendAnswer { id: "a".into(), numbers: vec![1, 3], asked: None, text: "yes".into(), unsent: true },
            r#"{"op":"send_answer","id":"a","numbers":[1,3],"text":"yes","unsent":true}"#,
        ),
        (
            Request::SendAnswer { id: "a".into(), numbers: vec![], asked: Some("Which?".into()), text: "red".into(), unsent: false },
            r#"{"op":"send_answer","id":"a","numbers":[],"asked":"Which?","text":"red","unsent":false}"#,
        ),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
    let q = AskedQuestion {
        number: 3,
        text: "Which?".into(),
        steps: vec![],
        about: None,
        about_name: None,
        at: 7,
        stage: AskedStage::Open,
        context: Some("Why".into()),
    };
    let json = r#"{"number":3,"text":"Which?","steps":[],"about":null,"about_name":null,"at":7,"stage":"open","context":"Why"}"#;
    assert_eq!(serde_json::to_string(&q).unwrap(), json);
    assert_eq!(serde_json::from_str::<AskedQuestion>(json).unwrap(), q);
    let old = r#"{"number":3,"text":"Which?","about":null,"about_name":null,"at":7,"stage":"open"}"#;
    assert_eq!(serde_json::from_str::<AskedQuestion>(old).unwrap().context, None);
    let old = r#"{"line":"Which?","text":"Which?"}"#;
    assert_eq!(serde_json::from_str::<OpenQuestion>(old).unwrap().context, None);
}

#[test]
fn v18_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 18);
    let decide = |decision| Request::AnswerDialog { id: "a".into(), dialog: 7, decision };
    for (r, json) in [
        (
            Request::HoldDialog { id: "a".into(), payload: serde_json::json!({"x": 1}), agent: Some(Agent::Claude) },
            r#"{"op":"hold_dialog","id":"a","payload":{"x":1},"agent":"claude"}"#,
        ),
        (Request::ListDialogs, r#"{"op":"list_dialogs"}"#),
        (decide(DialogDecision::Allow), r#"{"op":"answer_dialog","id":"a","dialog":7,"decision":{"decision":"allow"}}"#),
        (decide(DialogDecision::Deny { reason: Some("no".into()) }), r#"{"op":"answer_dialog","id":"a","dialog":7,"decision":{"decision":"deny","reason":"no"}}"#),
        (decide(DialogDecision::Choose { answers: vec!["Red".into()] }), r#"{"op":"answer_dialog","id":"a","dialog":7,"decision":{"decision":"choose","answers":["Red"]}}"#),
        (decide(DialogDecision::Terminal), r#"{"op":"answer_dialog","id":"a","dialog":7,"decision":{"decision":"terminal"}}"#),
    ] {
        assert_eq!(serde_json::to_string(&r).unwrap(), json);
        assert_eq!(serde_json::from_str::<Request>(json).unwrap(), r);
    }
    let deny = r#"{"decision":"deny"}"#;
    assert_eq!(serde_json::from_str::<DialogDecision>(deny).unwrap(), DialogDecision::Deny { reason: None });

    let detail = |detail| DialogAsk::Permission { tool: "T".into(), note: None, warnings: vec![], detail };
    for (ask, json) in [
        (detail(PermissionDetail::Command { command: "ls".into() }), r#"{"kind":"permission","tool":"T","note":null,"warnings":[],"detail":{"kind":"command","command":"ls"}}"#),
        (detail(PermissionDetail::Write { file: "/a".into(), content: "x".into() }), r#"{"kind":"permission","tool":"T","note":null,"warnings":[],"detail":{"kind":"write","file":"/a","content":"x"}}"#),
        (
            detail(PermissionDetail::Edit { file: "/a".into(), old: "x".into(), new: "y".into(), all: true }),
            r#"{"kind":"permission","tool":"T","note":null,"warnings":[],"detail":{"kind":"edit","file":"/a","old":"x","new":"y","all":true}}"#,
        ),
        (detail(PermissionDetail::Other { input: "{}".into() }), r#"{"kind":"permission","tool":"T","note":null,"warnings":[],"detail":{"kind":"other","input":"{}"}}"#),
        (
            DialogAsk::Choice {
                questions: vec![ChoiceQuestion {
                    text: "Which?".into(),
                    header: Some("H".into()),
                    multiple: false,
                    options: vec![ChoiceOption { label: "Red".into(), description: None }],
                }],
            },
            r#"{"kind":"choice","questions":[{"text":"Which?","header":"H","multiple":false,"options":[{"label":"Red","description":null}]}]}"#,
        ),
    ] {
        assert_eq!(serde_json::to_string(&ask).unwrap(), json);
        assert_eq!(serde_json::from_str::<DialogAsk>(json).unwrap(), ask);
    }

    let dialogs = vec![DialogInfo { id: 7, at: 9, background: true, said: None, cut: false, ask: detail(PermissionDetail::Command { command: "ls".into() }) }];
    let one = r#"{"id":7,"at":9,"background":true,"said":null,"cut":false,"ask":{"kind":"permission","tool":"T","note":null,"warnings":[],"detail":{"kind":"command","command":"ls"}}}"#;
    let ev = Event::Dialogs { session: "a".into(), dialogs: dialogs.clone() };
    assert_eq!(serde_json::to_string(&ev).unwrap(), format!(r#"{{"type":"dialogs","session":"a","dialogs":[{one}]}}"#));
    let r = Response::AllDialogs { sessions: vec![SessionDialogs { session: "a".into(), dialogs }] };
    assert_eq!(serde_json::to_string(&r).unwrap(), format!(r#"{{"type":"all_dialogs","sessions":[{{"session":"a","dialogs":[{one}]}}]}}"#));
    let r = Response::DialogOutput { output: Some("{}".into()) };
    assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"type":"dialog_output","output":"{}"}"#);
    assert_eq!(serde_json::from_str::<SessionInfo>(PLAN1_SESSION).unwrap().dialogs, 0);
    assert_eq!(serde_json::from_str::<SessionInfo>(PLAN1_SESSION).unwrap().dialogs_in_terminal, 0);
}

#[test]
fn v19_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 19);
    let r = Request::RepoAddress { id: "ab12cd34".into() };
    assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"op":"repo_address","id":"ab12cd34"}"#);
    let a = Response::RepoAddress { url: Some("https://github.com/o/r".into()) };
    assert_eq!(serde_json::to_string(&a).unwrap(), r#"{"type":"repo_address","url":"https://github.com/o/r"}"#);
    assert_eq!(serde_json::from_str::<Response>(r#"{"type":"repo_address","url":null}"#).unwrap(), Response::RepoAddress { url: None });
}

#[test]
fn a_workspace_without_a_source_uses_github() {
    let ws: WorkspaceInfo = serde_json::from_str(r#"{"id":"w","name":"W","folder":"/tmp"}"#).unwrap();
    assert_eq!(ws.issues, IssueSource::Github);
    assert!(!serde_json::to_string(&ws).unwrap().contains("issues"), "an older rlyehd can read it");
}

#[test]
fn a_linear_source_round_trips() {
    let json = r#"{"id":"w","name":"W","folder":"/tmp","tidy":false,"issues":{"tracker":"linear","team":{"id":"t1","key":"SHOP","name":"Webshop"}}}"#;
    let ws: WorkspaceInfo = serde_json::from_str(json).unwrap();
    assert_eq!(ws.issues, IssueSource::Linear { team: LinearTeam { id: "t1".into(), key: "SHOP".into(), name: "Webshop".into() } });
    assert_eq!(serde_json::to_string(&ws).unwrap(), json);
}

#[test]
fn a_secret_isnt_shown() {
    let req: Request = serde_json::from_str(r#"{"op":"connect_linear","key":"lin_api_x"}"#).unwrap();
    assert_eq!(req, Request::ConnectLinear { key: Secret::new("lin_api_x") });
    assert_eq!(format!("{req:?}"), "ConnectLinear { key: Secret(…) }");
}

#[test]
fn v20_shapes() {
    assert!(CONTROL_PROTO_VERSION >= 20);
    let team = LinearTeam { id: "t1".into(), key: "SHOP".into(), name: "Webshop".into() };
    let set = Request::SetIssueSource { workspace: "w".into(), source: IssueSource::Linear { team: team.clone() } };
    let json = r#"{"op":"set_issue_source","workspace":"w","source":{"tracker":"linear","team":{"id":"t1","key":"SHOP","name":"Webshop"}}}"#;
    assert_eq!(serde_json::to_string(&set).unwrap(), json);
    let status = Response::Linear { status: LinearStatus::Connected { name: "Ada".into(), organisation: "Acme".into() } };
    let json = r#"{"type":"linear","status":{"state":"connected","name":"Ada","organisation":"Acme"}}"#;
    assert_eq!(serde_json::to_string(&status).unwrap(), json);
    let teams = Response::LinearTeams { teams: vec![team], problem: Some(IssueProblem::KeyRefused) };
    assert_eq!(serde_json::from_str::<Response>(&serde_json::to_string(&teams).unwrap()).unwrap(), teams);
}

#[test]
fn v21_shapes() {
    assert_eq!(CONTROL_PROTO_VERSION, 21);
    let r = Request::ListSubIssues { workspace: "w".into(), key: "#11".into() };
    assert_eq!(serde_json::to_string(&r).unwrap(), r##"{"op":"list_sub_issues","workspace":"w","key":"#11"}"##);
    let r: Request = serde_json::from_str(r##"{"op":"create_for_issue","workspace":"w","key":"#11","lead":["#12"]}"##).unwrap();
    assert!(matches!(r, Request::CreateForIssue { lead, .. } if lead == ["#12"]));
    let r = Request::DropSubBriefs { workspace: "w".into() };
    assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"op":"drop_sub_briefs","workspace":"w"}"#);
    let e = Event::SubBrief { workspace: "w".into(), key: "#12".into(), about: None };
    assert_eq!(serde_json::to_string(&e).unwrap(), r##"{"type":"sub_brief","workspace":"w","key":"#12","about":null}"##);
    let json = r##"{"type":"sub_issues","list":{"issues":[{"issue":{"key":"#12","title":"T","url":"u","updated_at":""}}]}}"##;
    let Response::SubIssues { list } = serde_json::from_str(json).unwrap() else { panic!("another response") };
    let sub = &list.issues[0];
    assert_eq!((list.elsewhere, sub.issue.key.as_str(), &sub.start, &sub.about, sub.writing), (0, "#12", &None, &None, false));
}
