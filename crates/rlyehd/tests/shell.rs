//! zsh integration: cthux's `.zshenv` hands `ZDOTDIR` back to the user, and
//! through a real `rlyehd` a zsh session reports its state and folder and
//! tracks `claude` typed by hand.

mod common;

use common::{write_exec, CLAUDE_HELP, Ctl, Daemon, Holder, Home, T};
use cthux_proto::*;
use rlyehd::agent::AgentAdapter;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

// ---- .zshenv ----

/// `zsh -i -c` started as rlyehd starts it, with nothing else in its
/// environment but `env`: prints `$ZDOTDIR|$ENV_MARK|$RC_MARK`.
fn marks(zdotdir: &Path, env: &[(&str, &Path)]) -> String {
    let out = Command::new("/bin/zsh")
        .args(["-i", "-c", r#"print -r -- "$ZDOTDIR|$ENV_MARK|$RC_MARK""#])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("ZDOTDIR", zdotdir)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn zshenv_restores_user_zdotdir() {
    let home = Home::new();
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &[]).unwrap();
    let zdotdir = bin.join("zdotdir");
    let dotfiles = |dir: &Path| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(".zshenv"), "ENV_MARK=1\n").unwrap();
        std::fs::write(dir.join(".zshrc"), "RC_MARK=1\n").unwrap();
    };
    let (u, h, empty) = (home.0.join("u"), home.0.join("h"), home.0.join("empty"));
    dotfiles(&u);
    dotfiles(&h);
    std::fs::create_dir_all(&empty).unwrap();
    // The user's ZDOTDIR: its files are read, and it is ZDOTDIR again.
    assert_eq!(marks(&zdotdir, &[("CTHUX_USER_ZDOTDIR", &u), ("HOME", &empty)]), format!("{}|1|1\n", u.display()));
    // None: the files in HOME are read, and ZDOTDIR is unset.
    assert_eq!(marks(&zdotdir, &[("HOME", &h)]), "|1|1\n");
}

#[test]
fn hooks_ignore_the_users_options() {
    let home = Home::new();
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &[]).unwrap();
    let reports = home.0.join("reports");
    write_exec(&bin.join("cthux-hook"), &format!("#!/bin/sh\necho \"$1 $2 $3\" >> '{}'\n", reports.display()));
    let shim = bin.join("shim").display().to_string();
    let u = home.0.join("u");
    std::fs::create_dir_all(&u).unwrap();
    // ksh_arrays changes what `$path` and `${(@)path…}` mean; the shim is
    // already on PATH, but not first.
    let path = format!("/x/a:{shim}:/x/b:/usr/bin:/bin");
    std::fs::write(u.join(".zshrc"), format!("setopt ksh_arrays\nPATH='{path}'\n")).unwrap();
    // A real interactive shell: its first prompt runs precmd, then the commands.
    let mut child = Command::new("/bin/zsh")
        .arg("-i")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &home.0)
        .env("ZDOTDIR", bin.join("zdotdir"))
        .env("CTHUX_USER_ZDOTDIR", &u)
        .env("CTHUX_SESSION_ID", "ab12cd34")
        .env("CTHUX_HOME", &home.0)
        .current_dir(&home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let script = "print -r -- \"PATH=$PATH\"\n[[ -o ksh_arrays ]] && print -r -- ksh_arrays=on\n";
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), script.as_bytes()).unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    // The shim first, then every other entry, in order.
    assert_eq!(out, format!("PATH={shim}:/x/a:/x/b:/usr/bin:/bin\nksh_arrays=on\n"));
    let reported = std::fs::read_to_string(&reports).unwrap();
    assert!(reported.lines().next().is_some_and(|l| l.starts_with("event shell precmd")), "{reported}");
}

#[test]
fn run_once_runs_before_the_first_prompt() {
    let home = Home::new();
    let bin = home.0.join("bin");
    rlyehd::shell_integration::install(&bin, &rlyehd::agent::claude::ClaudeAdapter.shims()).unwrap();
    let log = home.0.join("hook.log");
    write_exec(&bin.join("cthux-hook"), &format!("#!/bin/sh\necho \"$1 $2 $3\" >> '{}'\n", log.display()));
    let stubs = home.0.join("stubs");
    std::fs::create_dir_all(&stubs).unwrap();
    let seen = home.0.join("claude.log");
    write_exec(&stubs.join("claude"), &format!("{CLAUDE_HELP}echo \"$* once=${{CTHUX_RUN_ONCE-unset}}\" >> '{}'\n", seen.display()));
    let out = home.0.join("out");
    let mut child = Command::new("/bin/zsh")
        .arg("-i")
        .env_clear()
        .env("PATH", format!("/usr/bin:/bin:{}", stubs.display()))
        .env("HOME", &home.0)
        .env("ZDOTDIR", bin.join("zdotdir"))
        .env("CTHUX_SESSION_ID", "ab12cd34")
        .env("CTHUX_HOME", &home.0)
        .env("CTHUX_NAME", "probe")
        .env("CTHUX_RUN_ONCE", format!("print -r -- once >> '{}'; claude", out.display()))
        .current_dir(&home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let script = format!("print -r -- second >> '{}'\nexit\n", out.display());
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), script.as_bytes()).unwrap();
    drop(child.stdin.take());
    let deadline = Instant::now() + 2 * T;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("zsh did not finish within {:?}", 2 * T);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "once\nsecond\n");
    assert_eq!(std::fs::read_to_string(&seen).unwrap(), "--name probe --settings ".to_string() + &format!("{} --system-prompt-snapshot off once=unset\n", bin.join("claude-settings.json").display()));
    let reported = std::fs::read_to_string(&log).unwrap();
    let at = |what: &str| reported.lines().position(|l| l.starts_with(what)).unwrap_or_else(|| panic!("no {what} in {reported}"));
    assert!(at("started claude") < at("event shell precmd"), "{reported}");
}

// ---- through a real rlyehd ----

fn session_of(e: &Event) -> Option<&str> {
    match e {
        Event::StateChanged { id, .. } => Some(id),
        Event::SessionUpdated { session } => Some(&session.id),
        _ => None,
    }
}

/// `id`'s state changes and updates, read until `done` holds for those read.
fn until(sub: &mut Ctl, id: &str, what: &str, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let deadline = Instant::now() + 2 * T;
    let mut seen = vec![];
    while !done(&seen) {
        let e = sub.event_by(deadline).unwrap_or_else(|| panic!("timed out waiting for {what}; saw {seen:#?}"));
        if session_of(&e) == Some(id) {
            seen.push(e);
        }
    }
    seen
}

fn has(seen: &[Event], p: impl Fn(&Event) -> bool) -> bool {
    seen.iter().any(p)
}

fn state(st: SessionState) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::StateChanged { state, .. } if *state == st)
}

fn running(agent: Agent) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::SessionUpdated { session } if session.running == Some(agent))
}

fn agent_cwd(p: impl Fn(Option<&Path>) -> bool) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::SessionUpdated { session } if p(session.agent_cwd.as_deref()))
}

/// A shell session `name` in `cwd`, attached once its first prompt reported.
fn shell(d: &Daemon, sub: &mut Ctl, name: &str, cwd: &Path) -> (SessionInfo, Holder) {
    let s = d.create(name, Agent::Shell, cwd);
    let mut h = Holder::connect(&s.socket);
    h.attach();
    until(sub, &s.id, "the first prompt", |seen| has(seen, agent_cwd(|c| c.is_some())));
    (s, h)
}

/// Types `claude` and waits until it has started and the shell is back:
/// the events of each part.
fn type_claude(sub: &mut Ctl, s: &SessionInfo, h: &mut Holder) -> (Vec<Event>, Vec<Event>) {
    h.input(b"claude\r");
    let started = until(sub, &s.id, "claude to start", |seen| {
        has(seen, state(SessionState::Unknown)) && has(seen, running(Agent::Claude))
    });
    let back = until(sub, &s.id, "the shell to come back", |seen| {
        has(seen, state(SessionState::Idle)) && has(seen, running(Agent::Shell))
    });
    (started, back)
}

#[test]
fn shell_session_reports_state_and_folder() {
    let d = Daemon::start();
    let mut sub = d.ctl();
    sub.subscribe();
    let w = d.home.0.join("w");
    std::fs::create_dir_all(&w).unwrap();
    let (s, mut h) = shell(&d, &mut sub, "s", &w);
    h.input(b"cd /tmp\r");
    until(&mut sub, &s.id, "agent_cwd /tmp", |seen| has(seen, agent_cwd(|c| c == Some(Path::new("/tmp")))));
    h.input(b"sleep 1\r");
    until(&mut sub, &s.id, "working", |seen| has(seen, state(SessionState::Working)));
    until(&mut sub, &s.id, "idle", |seen| has(seen, state(SessionState::Idle)));
}

#[test]
fn typed_claude_in_a_shell_session_is_tracked() {
    let d = Daemon::start();
    let args = d.home.0.join("claude-args");
    write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}printf '%s\\n' \"$*\" > '{}'\n", args.display()));
    let mut sub = d.ctl();
    sub.subscribe();
    let (s, mut h) = shell(&d, &mut sub, "s", Path::new("/tmp"));
    let (started, _) = type_claude(&mut sub, &s, &mut h);
    assert!(state(SessionState::Working)(&started[0]), "preexec comes first: {started:#?}");
    let settings = d.layout().bin_dir().join("claude-settings.json");
    assert_eq!(std::fs::read_to_string(&args).unwrap(), format!("--name s --settings {} --system-prompt-snapshot off\n", settings.display()));
}

#[test]
fn typed_claude_beats_a_path_prepending_zshrc() {
    let d = Daemon::start();
    let args = d.home.0.join("claude-args");
    let stub = |dir: &Path, who: &str| {
        std::fs::create_dir_all(dir).unwrap();
        write_exec(&dir.join("claude"), &format!("{CLAUDE_HELP}printf '{who} %s\\n' \"$*\" > '{}'\n", args.display()));
    };
    stub(&d.stubs(), "stub");
    // The user's own claude, put first on PATH by their .zshrc.
    let mine = d.home.0.join("mine");
    stub(&mine, "mine");
    std::fs::write(d.zdot().join(".zshrc"), format!("path=('{}' $path)\nRC_MARK=1\n", mine.display())).unwrap();
    let mut sub = d.ctl();
    sub.subscribe();
    let (s, mut h) = shell(&d, &mut sub, "s", Path::new("/tmp"));
    type_claude(&mut sub, &s, &mut h);
    // cthux's wrapper ran (name and settings forced, `started` reported),
    // and it ran the claude the user's PATH prefers.
    let settings = d.layout().bin_dir().join("claude-settings.json");
    assert_eq!(std::fs::read_to_string(&args).unwrap(), format!("mine --name s --settings {} --system-prompt-snapshot off\n", settings.display()));
    // The user's .zshrc was read, and the prompt put the shim back in front.
    h.input(b"print -r -- \"rc=$RC_MARK first=$path[1]\"\r");
    let shim = d.layout().bin_dir().join("shim");
    h.output_until(&mut vec![], format!("rc=1 first={}", shim.display()).as_bytes());
}

#[test]
fn hooks_never_get_the_terminal_as_stdin() {
    let d = Daemon::start();
    write_exec(&d.stubs().join("claude"), &format!("{CLAUDE_HELP}exit 0\n"));
    // The installed hook, wrapped: each call records whether its stdin is
    // the terminal (an older hook reads stdin), else how much it could read.
    let hook = d.layout().bin_dir().join("cthux-hook");
    let real = d.home.0.join("real-hook");
    std::fs::rename(&hook, &real).unwrap();
    let calls = d.home.0.join("hook-stdin");
    let wrapper = format!(
        "#!/bin/sh\nif [ -t 0 ]; then s=tty; else s=\"read $(wc -c | tr -d ' ')\"; fi\necho \"$1 ${{3:-$2}}: $s\" >> '{}'\nexec '{}' \"$@\"\n",
        calls.display(),
        real.display()
    );
    write_exec(&hook, &wrapper);
    let mut sub = d.ctl();
    sub.subscribe();
    let (s, mut h) = shell(&d, &mut sub, "s", Path::new("/tmp"));
    type_claude(&mut sub, &s, &mut h);
    let calls = std::fs::read_to_string(&calls).unwrap();
    for want in ["event precmd: read 0", "event preexec: read 0", "started claude: read 0"] {
        assert!(calls.lines().any(|l| l == want), "no `{want}` in:\n{calls}");
    }
    assert!(calls.lines().all(|l| l.ends_with(": read 0")), "{calls}");
}
