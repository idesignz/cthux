//! Restoring a saved session after a restart or a logout: whether it comes
//! back (`gone`), and what its new holder runs (`plan`): `restore.zsh`,
//! which prints the saved output, then becomes what the adapters decide.
//! Holds nothing agent-specific.

use crate::agent::{adapter_for, LaunchCtx, LaunchSpec};
use crate::shell_integration;
use crate::spawn::{self, install_file};
use crate::store::StoredSession;
use anyhow::Context;
use cthux_proto::{Agent, Layout};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// The startup deadline of a restored session, at least: login is busy.
pub const RESTORE_DEADLINE: Duration = Duration::from_secs(30);

const SCRIPT: &str = include_str!("../assets/restore.zsh");

/// `bin/restore.zsh`, as `install` puts it.
pub fn script(bin_dir: &Path) -> PathBuf {
    bin_dir.join("restore.zsh")
}

/// `$CTHUX_BOOT_TIME`, else `kern.boottime` (unix seconds); `None` when
/// neither can be read (see `gone`).
pub fn boot_time() -> Option<u64> {
    let boot = boot_time_from(std::env::var("CTHUX_BOOT_TIME").ok(), kern_boottime);
    if boot.is_none() {
        eprintln!("rlyehd: can't read kern.boottime; keeping saved sessions that ended until it can");
    }
    boot
}

/// `var` as unix seconds, else what `kern` reads.
pub(crate) fn boot_time_from(var: Option<String>, kern: impl FnOnce() -> Option<u64>) -> Option<u64> {
    var.and_then(|v| v.parse().ok()).or_else(kern)
}

/// `kern.boottime` in unix seconds.
fn kern_boottime() -> Option<u64> {
    let mut tv = libc::timeval { tv_sec: 0, tv_usec: 0 };
    let mut len = std::mem::size_of::<libc::timeval>();
    let out = (&raw mut tv).cast::<libc::c_void>();
    let r = unsafe { libc::sysctlbyname(c"kern.boottime".as_ptr(), out, &mut len, std::ptr::null_mut(), 0) };
    if r != 0 || len != std::mem::size_of::<libc::timeval>() {
        return None;
    }
    u64::try_from(tv.tv_sec).ok().filter(|&t| t > 0)
}

/// The newest mtime of `run/<id>.{json,sock,exit.json}` (and their `.tmp`)
/// is before `boot`; true when there are none.
pub fn ended_before_boot(layout: &Layout, id: &str, boot: u64) -> bool {
    let boot = UNIX_EPOCH + Duration::from_secs(boot);
    let mut mtimes = spawn::run_files(layout, id).into_iter().filter_map(|p| std::fs::symlink_metadata(p).ok()?.modified().ok());
    mtimes.all(|t| t < boot)
}

/// What became of a saved session whose holder is gone (see `gone`).
#[derive(Debug, PartialEq)]
pub enum Gone {
    /// Its holder was killed, or it ended before this boot: it comes back.
    Restore,
    /// Its child exited in this boot: the user ended it, or it ended by
    /// itself. It stays gone.
    Ended,
    /// Its child exited, but the boot time is unknown: kept as it is, not
    /// restored, until a start that can tell.
    Unsure,
}

/// Whether saved session `id`, whose holder is gone, comes back, by its
/// files in `run/`. A holder writes `<id>.exit.json` (via its `.tmp`) when
/// its child exits; one without it was killed (at a logout or shutdown the
/// holder gets SIGTERM before its child ends), so the session comes back
/// whenever that was. With an exit file it comes back only if its files are
/// older than `boot`. `exited`: its holder answered `Exited` just now, so
/// its child exited in this boot.
pub fn gone(layout: &Layout, id: &str, boot: Option<u64>, exited: bool) -> Gone {
    let exit = layout.holder_exit(id);
    let mut exit_tmp = exit.clone().into_os_string();
    exit_tmp.push(".tmp");
    let has_exit = [exit, exit_tmp.into()].iter().any(|p| std::fs::symlink_metadata(p).is_ok());
    if !exited && !has_exit {
        return Gone::Restore;
    }
    match boot {
        None => Gone::Unsure,
        Some(b) if !exited && ended_before_boot(layout, id, b) => Gone::Restore,
        Some(_) => Gone::Ended,
    }
}

/// What a restored session's plan depends on beyond its saved entry.
pub struct RestoreEnv<'a> {
    pub bin_dir: &'a Path,
    pub shell: &'a Path,
    pub user_home: &'a Path,
    pub user_zdotdir: Option<&'a OsStr>,
    pub session_dir: &'a Path,
}

/// How a saved session comes back.
#[derive(Debug, PartialEq)]
pub struct RestorePlan {
    pub cwd: PathBuf,
    pub running: Agent,
    pub spec: LaunchSpec,
    /// Shown under its saved output, one per line.
    pub notes: Vec<String>,
}

/// The agent session `s` can continue: none if it was never prompted, as
/// there is no conversation then.
pub fn resumable(s: &StoredSession) -> Option<&str> {
    s.agent_session_id.as_deref().filter(|_| s.prompted != Some(false))
}

/// The folder that session `s` comes back in while its node's own agent runs
/// in it: only where its agent session started can that go on.
pub fn own_folder(s: &StoredSession) -> &Path {
    resumable(s).and(s.agent_session_cwd.as_ref()).unwrap_or(&s.cwd)
}

/// What the restored session runs, inside `restore.zsh`.
enum Runs<'a> {
    /// The shell's launch.
    Shell,
    /// The node's own agent again, continuing `resume`.
    Agent(Option<&'a str>),
}

/// How saved session `s` comes back, by what ran in it last (`running`,
/// else its node's agent):
/// - the shell: in the first of these folders that `is_dir`: its last one,
///   the one it started in, the workspace's, the user's home;
/// - its node's agent: that agent's `relaunch`, continuing its agent session
///   in the folder that session started in (else the node's);
/// - another agent (typed in a shell node): the shell in that folder, which
///   runs the agent's `resume_command` once if it is zsh.
///
/// An agent session whose folder is gone is not continued: a shell starts
/// in the workspace's folder or home, and a note says how to continue it.
/// Without an agent session (see `resumable`), the shell (or the node's
/// agent, afresh) starts as in the first case. Err: no folder to start in
/// at all.
pub fn plan(
    s: &StoredSession,
    workspace_folder: Option<&Path>,
    env: &RestoreEnv,
    is_dir: impl Fn(&Path) -> bool,
) -> anyhow::Result<RestorePlan> {
    let running = s.running.unwrap_or(s.agent);
    let home: Vec<&Path> = workspace_folder.into_iter().chain([env.user_home]).collect();
    let mut notes = vec![];
    let mut run_once = None;
    let adapter = adapter_for(running);
    // The first folder of `folders`, then of `home`, that exists; a note when
    // it is not the first of `folders`.
    let pick = |folders: &[&Path], notes: &mut Vec<String>| -> anyhow::Result<PathBuf> {
        let all = || folders.iter().chain(&home);
        let Some(cwd) = all().find(|p| is_dir(p)) else {
            let tried: Vec<String> = all().map(|p| p.display().to_string()).collect();
            anyhow::bail!("none of its folders is there ({})", tried.join(", "));
        };
        if let Some(first) = folders.first().filter(|f| *f != cwd) {
            notes.push(format!("{} is gone; started in {}", shown(first), shown(cwd)));
        }
        Ok(cwd.to_path_buf())
    };
    let last_folders = || s.agent_cwd.as_deref().into_iter().chain([s.cwd.as_path()]).collect::<Vec<_>>();
    let (cwd, runs) = match resumable(s) {
        _ if running == Agent::Shell => (pick(&last_folders(), &mut notes)?, Runs::Shell),
        None if running == s.agent => (pick(&[own_folder(s)], &mut notes)?, Runs::Agent(None)),
        None => (pick(&last_folders(), &mut notes)?, Runs::Shell),
        Some(id) => {
            let typed_in = || s.agent_session_cwd.as_ref().or(s.agent_cwd.as_ref()).unwrap_or(&s.cwd);
            let folder = if running == s.agent { own_folder(s) } else { typed_in() };
            let command = adapter.resume_command(id);
            if !is_dir(folder) {
                let how = command.map(|c| format!(" To continue it, run: cd {} && {c}", shell_word(&shown(folder))));
                notes.push(format!("couldn't resume {}: {} is gone.{}", adapter.label(), shown(folder), how.unwrap_or_default()));
                (pick(&[], &mut notes)?, Runs::Shell)
            } else if running == s.agent {
                (folder.to_path_buf(), Runs::Agent(Some(id)))
            } else {
                match command {
                    Some(c) if shell_integration::is_zsh(env.shell) => run_once = Some(c),
                    Some(c) => notes.push(format!("to continue {}, run: {c}", adapter.label())),
                    None => {}
                }
                (folder.to_path_buf(), Runs::Shell)
            }
        }
    };
    let ctx = LaunchCtx {
        id: s.id.clone(),
        name: s.name.clone(),
        cwd: cwd.clone(),
        session_dir: env.session_dir.to_path_buf(),
        bin_dir: env.bin_dir.to_path_buf(),
        shell: env.shell.to_path_buf(),
        prompt: None,
    };
    let (inner, running) = match runs {
        Runs::Shell => (adapter_for(Agent::Shell).launch(&ctx)?, Agent::Shell),
        Runs::Agent(resume) => (adapter.relaunch(&ctx, resume)?, running),
    };
    let mut args = vec![
        "-f".to_string(),
        script(env.bin_dir).display().to_string(),
        env.session_dir.join("restore.bin").display().to_string(),
        "--".to_string(),
        inner.program.display().to_string(),
    ];
    args.extend(inner.args);
    let mut spec_env = inner.env;
    spec_env.extend(shell_integration::session_env(env.shell, env.user_zdotdir, env.bin_dir));
    spec_env.extend(run_once.map(|c| ("CTHUX_RUN_ONCE".to_string(), c)));
    Ok(RestorePlan { cwd, running, spec: LaunchSpec { program: "/bin/zsh".into(), args, env: spec_env }, notes })
}

/// Folder `p` for a note, without control characters: they would reach the
/// terminal.
fn shown(p: &Path) -> String {
    p.display().to_string().chars().filter(|c| !c.is_control()).collect()
}

/// `s` as one shell word: as it is when it holds only `[A-Za-z0-9/._+-]`,
/// else in single quotes.
fn shell_word(s: &str) -> String {
    let plain = !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._+-".contains(&b));
    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// Installs `bin/restore.zsh`, only when its content differs.
pub fn install(bin_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(bin_dir).with_context(|| format!("create {}", bin_dir.display()))?;
    install_file(&script(bin_dir), SCRIPT.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cthux_proto::SessionState;
    use std::fs::File;
    use std::time::{SystemTime, UNIX_EPOCH};

    const ID: &str = "0b1c2d3e-0000-4000-8000-000000000001";

    fn saved(agent: Agent, running: Option<Agent>) -> StoredSession {
        StoredSession {
            id: "ab12cd34".into(),
            name: "s1".into(),
            agent,
            cwd: "/c".into(),
            state: SessionState::Idle,
            agent_session_id: None,
            workspace: None,
            parent: None,
            position: None,
            done: false,
            title: None,
            agent_cwd: None,
            activity: None,
            running,
            agent_session_cwd: None,
            created_at: None,
            question: None,
            orchestrator: false,
            answers: false,
            told: None,
            prompted: None,
            run: 0,
            instructions: None,
            named: vec![],
            restarting: false,
            old_run: None,
            asked: vec![],
            pulls: vec![],
            waiting_since: None,
            open_dialogs: 0,
            ended_at: None,
        }
    }

    fn env(shell: &str) -> RestoreEnv<'_> {
        RestoreEnv {
            bin_dir: Path::new("/h/bin"),
            shell: Path::new(shell),
            user_home: Path::new("/u"),
            user_zdotdir: None,
            session_dir: Path::new("/h/sessions/ab12cd34"),
        }
    }

    /// What `agent`'s adapter runs (`relaunch` for an agent, `launch` for
    /// the shell), as `[program, args…]` and its env.
    fn inner(agent: Agent, shell: &str, resume: Option<&str>) -> (Vec<String>, Vec<(String, String)>) {
        let ctx = LaunchCtx {
            id: "ab12cd34".into(),
            name: "s1".into(),
            cwd: "/".into(),
            session_dir: "/h/sessions/ab12cd34".into(),
            bin_dir: "/h/bin".into(),
            shell: shell.into(),
            prompt: None,
        };
        let a = adapter_for(agent);
        let spec = match agent {
            Agent::Shell => a.launch(&ctx).unwrap(),
            _ => a.relaunch(&ctx, resume).unwrap(),
        };
        (std::iter::once(spec.program.display().to_string()).chain(spec.args).collect(), spec.env)
    }

    fn env_var<'a>(p: &'a RestorePlan, k: &str) -> Option<&'a str> {
        p.spec.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    struct Want<'a> {
        cwd: &'a str,
        running: Agent,
        /// What `restore.zsh` execs: this adapter's launch.
        runs: Agent,
        shell: &'a str,
        resume: Option<&'a str>,
        run_once: Option<&'a str>,
        notes: &'a [&'a str],
    }

    fn check(what: &str, s: &StoredSession, workspace: Option<&str>, dirs: &[&str], want: Want) {
        let is_dir = |p: &Path| dirs.iter().any(|d| Path::new(d) == p);
        let p = plan(s, workspace.map(Path::new), &env(want.shell), is_dir).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        assert_eq!(p.cwd, Path::new(want.cwd), "{what}: cwd");
        assert_eq!(p.running, want.running, "{what}: running");
        assert_eq!(p.spec.program, Path::new("/bin/zsh"), "{what}: program");
        let (runs, runs_env) = inner(want.runs, want.shell, want.resume);
        let mut args = vec!["-f", "/h/bin/restore.zsh", "/h/sessions/ab12cd34/restore.bin", "--"];
        args.extend(runs.iter().map(String::as_str));
        assert_eq!(p.spec.args, args, "{what}: args");
        assert_eq!(p.spec.env[..runs_env.len()], runs_env[..], "{what}: the adapter's env first");
        assert_eq!(env_var(&p, "CTHUX_RESUME"), want.resume, "{what}: CTHUX_RESUME");
        assert_eq!(env_var(&p, "CTHUX_RUN_ONCE"), want.run_once, "{what}: CTHUX_RUN_ONCE");
        assert_eq!(p.notes, want.notes, "{what}: notes");
    }

    fn shell_in<'a>(cwd: &'a str, notes: &'a [&'a str]) -> Want<'a> {
        Want { cwd, running: Agent::Shell, runs: Agent::Shell, shell: "/bin/zsh", resume: None, run_once: None, notes }
    }

    #[test]
    fn plan_table() {
        use Agent::{Claude, Shell};
        let resume_note = format!("couldn't resume Claude: /s is gone. To continue it, run: cd /s && claude --resume {ID}");
        let run_once = format!("claude --resume {ID}");

        // Row 1: the shell runs (in any node): the first folder of its last
        // one, the one it started in, the workspace's, the user's home.
        let sh = StoredSession { agent_cwd: Some("/a".into()), ..saved(Shell, None) };
        check("a shell in its last folder", &sh, Some("/w"), &["/a", "/c", "/w", "/u"], shell_in("/a", &[]));
        check("its last folder is gone", &sh, Some("/w"), &["/c", "/w"], shell_in("/c", &["/a is gone; started in /c"]));
        check("only the home is left", &sh, Some("/w"), &["/u"], shell_in("/u", &["/a is gone; started in /u"]));
        let never_reported = saved(Shell, Some(Shell));
        check("no last folder, its own is gone", &never_reported, Some("/w"), &["/w", "/u"], shell_in("/w", &["/c is gone; started in /w"]));
        check("no workspace folder", &never_reported, None, &["/u"], shell_in("/u", &["/c is gone; started in /u"]));
        // A Claude node whose claude ended, back in its shell: no resume.
        let dropped = StoredSession { agent_session_id: Some(ID.into()), agent_cwd: Some("/a".into()), ..saved(Claude, Some(Shell)) };
        check("a Claude node in its shell", &dropped, Some("/w"), &["/a"], shell_in("/a", &[]));

        // Row 2: the node's own agent, resumed where its session started.
        let node = StoredSession {
            agent_session_id: Some(ID.into()),
            agent_session_cwd: Some("/s".into()),
            agent_cwd: Some("/a".into()),
            ..saved(Claude, Some(Claude))
        };
        let resumed = |cwd| Want { cwd, running: Claude, runs: Claude, shell: "/bin/zsh", resume: Some(ID), run_once: None, notes: &[] };
        check("a Claude node resumes", &node, Some("/w"), &["/s", "/a", "/c", "/w"], resumed("/s"));
        let no_session_cwd = StoredSession { agent_session_cwd: None, running: None, ..node.clone() };
        check("running unset; no session folder: its own", &no_session_cwd, Some("/w"), &["/c"], resumed("/c"));
        let fresh = StoredSession { agent_session_id: None, ..node.clone() };
        let started = |cwd, notes| Want { cwd, running: Claude, runs: Claude, shell: "/bin/zsh", resume: None, run_once: None, notes };
        check("no session to resume", &fresh, Some("/w"), &["/s", "/c"], started("/c", &[]));
        let unprompted = StoredSession { prompted: Some(false), ..node.clone() };
        check("a session never prompted", &unprompted, Some("/w"), &["/s", "/c"], started("/c", &[]));
        let prompted = StoredSession { prompted: Some(true), ..node.clone() };
        check("a prompted one", &prompted, Some("/w"), &["/s", "/c"], resumed("/s"));
        check("no session, its folder is gone", &fresh, Some("/w"), &["/w"], started("/w", &["/c is gone; started in /w"]));
        let notes = [resume_note.as_str()];
        check("its session's folder is gone", &node, Some("/w"), &["/a", "/c", "/w"], shell_in("/w", &notes));
        let no_command = StoredSession { agent_session_id: Some("-x".into()), ..node.clone() };
        check("gone, with no command to give", &no_command, Some("/w"), &["/w"], shell_in("/w", &["couldn't resume Claude: /s is gone."]));

        // Row 3: another agent ran in a shell node: the shell, which runs it
        // once (zsh), or a note.
        let typed = StoredSession { agent: Shell, ..node.clone() };
        let in_shell = |cwd, run_once| Want { cwd, running: Shell, runs: Shell, shell: "/bin/zsh", resume: None, run_once, notes: &[] };
        check("typed claude resumes in its shell", &typed, Some("/w"), &["/s", "/a", "/c"], in_shell("/s", Some(&run_once)));
        let no_session_cwd = StoredSession { agent_session_cwd: None, ..typed.clone() };
        check("no session folder: its last one", &no_session_cwd, Some("/w"), &["/a", "/c"], in_shell("/a", Some(&run_once)));
        let bash_note = format!("to continue Claude, run: claude --resume {ID}");
        let bash = Want { shell: "/bin/bash", notes: &[&bash_note], ..in_shell("/s", None) };
        check("not zsh: a note", &typed, Some("/w"), &["/s"], bash);
        check("typed claude's folder is gone", &typed, Some("/w"), &["/a", "/c", "/w"], shell_in("/w", &notes));
        let typed_fresh = StoredSession { agent_session_id: None, ..typed.clone() };
        check("typed, no session: as row 1", &typed_fresh, Some("/w"), &["/s", "/c"], shell_in("/c", &["/a is gone; started in /c"]));

        // Notes show folder names without control characters; the command
        // to paste quotes a folder that needs it.
        let odd = StoredSession { agent_cwd: Some("/a\x1b]0;x\x07b".into()), ..saved(Shell, None) };
        check("control characters in a note", &odd, Some("/w"), &["/c"], shell_in("/c", &["/a]0;xb is gone; started in /c"]));
        let spaced = StoredSession { agent_session_cwd: Some("/my dir/it's\x07".into()), ..node.clone() };
        let quoted = format!("couldn't resume Claude: /my dir/it's is gone. To continue it, run: cd '/my dir/it'\\''s' && claude --resume {ID}");
        check("a folder to quote", &spaced, Some("/w"), &["/w"], shell_in("/w", &[&quoted]));
        let plain = StoredSession { agent_session_cwd: Some("/a-b/c_d/e.f+g/0".into()), ..node.clone() };
        let unquoted = format!("couldn't resume Claude: /a-b/c_d/e.f+g/0 is gone. To continue it, run: cd /a-b/c_d/e.f+g/0 && claude --resume {ID}");
        check("a folder that needs no quotes", &plain, Some("/w"), &["/w"], shell_in("/w", &[&unquoted]));
    }

    #[test]
    fn plan_fails_with_no_folder_at_all() {
        let e = plan(&saved(Agent::Shell, None), Some(Path::new("/w")), &env("/bin/zsh"), |_| false).unwrap_err();
        assert!(format!("{e:#}").contains("/c"), "{e:#}");
    }

    #[test]
    fn plan_env_adds_the_shell_integration_then_run_once() {
        let root = std::env::temp_dir().join(format!("rlyehd-restore-env-{}", std::process::id()));
        let bin = root.join("bin");
        crate::shell_integration::install(&bin, &[]).unwrap();
        let typed = StoredSession {
            agent_session_id: Some(ID.into()),
            agent_session_cwd: Some("/s".into()),
            ..saved(Agent::Shell, Some(Agent::Claude))
        };
        let env = RestoreEnv { bin_dir: &bin, user_zdotdir: Some(OsStr::new("/u/zdot")), ..env("/bin/zsh") };
        let p = plan(&typed, None, &env, |_| true).unwrap();
        let zdotdir = bin.join("zdotdir").display().to_string();
        let keys: Vec<&str> = p.spec.env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["ZDOTDIR", "CTHUX_USER_ZDOTDIR", "CTHUX_RUN_ONCE"]);
        assert_eq!((env_var(&p, "ZDOTDIR"), env_var(&p, "CTHUX_USER_ZDOTDIR")), (Some(zdotdir.as_str()), Some("/u/zdot")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn set_mtime(p: &Path, secs: u64) {
        File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    #[test]
    fn ended_before_boot_by_mtime() {
        let home = std::env::temp_dir().join(format!("rlyehd-restore-boot-{}", std::process::id()));
        let layout = Layout { home: home.clone() };
        std::fs::create_dir_all(layout.run_dir()).unwrap();
        let boot = 1_800_000_000;
        assert!(ended_before_boot(&layout, "ab12cd34", boot), "no files");
        let files = [layout.holder_meta("ab12cd34"), layout.holder_socket("ab12cd34"), layout.holder_exit("ab12cd34")];
        for f in &files {
            std::fs::write(f, b"").unwrap();
            set_mtime(f, boot - 60);
        }
        assert!(ended_before_boot(&layout, "ab12cd34", boot));
        // Another session's file says nothing about this one.
        let other = layout.holder_exit("cd34ab12");
        std::fs::write(&other, b"").unwrap();
        assert!(ended_before_boot(&layout, "ab12cd34", boot));
        // One file after boot: it ended in this boot.
        set_mtime(&files[2], boot + 5);
        assert!(!ended_before_boot(&layout, "ab12cd34", boot));
        set_mtime(&files[2], boot - 60);
        let tmp = layout.run_dir().join("ab12cd34.exit.json.tmp");
        std::fs::write(&tmp, b"").unwrap();
        set_mtime(&tmp, boot);
        assert!(!ended_before_boot(&layout, "ab12cd34", boot), "at boot is not before it");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn what_became_of_a_saved_session_whose_holder_is_gone() {
        let home = std::env::temp_dir().join(format!("rlyehd-restore-gone-{}", std::process::id()));
        let layout = Layout { home: home.clone() };
        std::fs::create_dir_all(layout.run_dir()).unwrap();
        let boot = 1_800_000_000;
        let (meta, exit) = (layout.holder_meta("ab12cd34"), layout.holder_exit("ab12cd34"));
        let at = |id, boot, exited| gone(&layout, id, boot, exited);
        assert_eq!(at("ab12cd34", Some(boot), false), Gone::Restore, "no files");
        assert_eq!(at("ab12cd34", None, false), Gone::Restore, "no files, boot unknown");
        // Killed in this boot (a logout): no exit file.
        std::fs::write(&meta, b"").unwrap();
        set_mtime(&meta, boot + 5);
        assert_eq!(at("ab12cd34", Some(boot), false), Gone::Restore);
        assert_eq!(at("ab12cd34", None, false), Gone::Restore);
        // Its child exited in this boot.
        std::fs::write(&exit, b"").unwrap();
        set_mtime(&exit, boot + 5);
        assert_eq!(at("ab12cd34", Some(boot), false), Gone::Ended);
        assert_eq!(at("ab12cd34", None, false), Gone::Unsure);
        // Its exit file as a `.tmp` counts too.
        std::fs::rename(&exit, layout.run_dir().join("ab12cd34.exit.json.tmp")).unwrap();
        assert_eq!(at("ab12cd34", Some(boot), false), Gone::Ended);
        // Before this boot: it comes back.
        for f in spawn::run_files(&layout, "ab12cd34").iter().filter(|f| f.exists()) {
            set_mtime(f, boot - 60);
        }
        assert_eq!(at("ab12cd34", Some(boot), false), Gone::Restore);
        // A holder that answered `Exited` ended now, whatever its files say.
        assert_eq!(at("ab12cd34", Some(boot), true), Gone::Ended);
        assert_eq!(at("ab12cd34", None, true), Gone::Unsure);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn boot_time_from_the_variable_else_the_kernel() {
        assert_eq!(boot_time_from(Some("1800000000".into()), || Some(1)), Some(1_800_000_000));
        assert_eq!(boot_time_from(Some("soon".into()), || Some(1)), Some(1));
        assert_eq!(boot_time_from(None, || Some(1)), Some(1));
        assert_eq!(boot_time_from(None, || None), None);
    }

    #[test]
    fn kern_boottime_is_in_the_past() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let boot = kern_boottime().expect("kern.boottime");
        assert!(boot > 1_000_000_000 && boot <= now, "{boot}");
    }

    #[test]
    fn the_script_prints_the_dump_then_runs_the_program() {
        let root = std::env::temp_dir().join(format!("rlyehd-restore-script-{}", std::process::id()));
        let bin = root.join("bin");
        install(&bin).unwrap();
        install(&bin).unwrap();
        let script = bin.join("restore.zsh");
        assert_eq!(std::fs::read_to_string(&script).unwrap(), include_str!("../assets/restore.zsh"));
        let dump = root.join("restore.bin");
        std::fs::write(&dump, b"saved\x1b[0m\r\n").unwrap();
        let run = |dump: &Path| {
            let out = std::process::Command::new("/bin/zsh")
                .arg("-f")
                .arg(&script)
                .arg(dump)
                .args(["--", "/bin/echo", "a b", "-n"])
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            out.stdout
        };
        assert_eq!(run(&dump), b"saved\x1b[0m\r\na b -n\n");
        // No dump (it could not be written): just the program.
        assert_eq!(run(&root.join("missing")), b"a b -n\n");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
