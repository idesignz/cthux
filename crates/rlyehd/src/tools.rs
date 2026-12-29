//! The user's own programs (`git`, ...). rlyehd is started by launchd
//! with a bare `PATH`, so programs are looked up on the `PATH` of the user's
//! login shell instead, learned once.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

/// Printed around the `PATH`, so that whatever a `.zshrc` prints is ignored.
const MARK: &str = "__cthux_path__";
/// How long the login shell has to print its `PATH`.
const SHELL_LIMIT: Duration = Duration::from_secs(10);
/// How long output still being written is awaited after the program ended:
/// a job it left running may hold the pipes open for good.
const GRACE: Duration = Duration::from_millis(200);
/// Used when the login shell gives no `PATH` and the daemon has none.
const FALLBACK_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The program is not on the user's `PATH`.
    NotFound,
    /// It ran past the time limit; it and its children were killed.
    TimedOut,
    /// It exited with a failure (`code` is `None` when a signal ended it).
    /// `stdout` is kept: some programs report their errors there.
    Failed { code: Option<i32>, stdout: Vec<u8>, stderr: String },
    Io(String),
}

pub struct Tools {
    shell: PathBuf,
    /// The environment children start from, minus session variables.
    inherited: Vec<(OsString, OsString)>,
    /// The login shell's `PATH`, once known.
    path: Mutex<Option<OsString>>,
}

impl Tools {
    /// Learns the `PATH` from `shell` (the user's login shell) on first use.
    pub fn new(shell: PathBuf) -> Tools {
        Tools::with_env(shell, std::env::vars_os().collect())
    }

    /// As `new`, with the environment given instead of this process's: tests
    /// point `HOME` and `ZDOTDIR` at a temp folder through it.
    fn with_env(shell: PathBuf, env: Vec<(OsString, OsString)>) -> Tools {
        let inherited = env.into_iter().filter(|(k, _)| !is_session_var(k)).collect();
        Tools { shell, inherited, path: Mutex::new(None) }
    }

    /// Tests that need no real login shell: `PATH` is `dir` plus the
    /// system's, also when it is learned again after a `NotFound`.
    #[cfg(test)]
    pub(crate) fn with_path(dir: &Path) -> Tools {
        use std::os::unix::fs::PermissionsExt;
        let shell = dir.join(".stub-shell");
        let body = format!("#!/bin/sh\nprintf '%s' '{MARK}{}:{FALLBACK_PATH}{MARK}'\n", dir.display());
        std::fs::write(&shell, body).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        Tools::with_env(shell, Vec::new())
    }

    /// Runs `program` (a name on the user's own `PATH`, or a path) and
    /// returns its stdout. It runs in its own process group with the user's
    /// `PATH` and without Claude's or cmux's session variables; past `limit`
    /// the whole group is killed. After `NotFound` the `PATH` is learned
    /// again on the next call, so a program installed since is found.
    pub async fn run(&self, program: &str, args: &[&str], cwd: &Path, stdin: &[u8], limit: Duration) -> Result<Vec<u8>, RunError> {
        let path = self.path().await;
        let Some(exe) = resolve(program, &path) else {
            *self.path.lock().unwrap() = None;
            return Err(RunError::NotFound);
        };
        let mut cmd = self.command(&exe, &path);
        cmd.args(args).current_dir(cwd);
        match exec(cmd, stdin, limit).await {
            // The same error says that the folder is missing.
            Err(RunError::NotFound) if !cwd.is_dir() => Err(RunError::Io(format!("no folder {}", cwd.display()))),
            Err(RunError::NotFound) => {
                *self.path.lock().unwrap() = None;
                Err(RunError::NotFound)
            }
            r => r,
        }
    }

    fn command(&self, exe: &Path, path: &OsStr) -> Command {
        let mut cmd = Command::new(exe);
        cmd.env_clear().envs(self.inherited.iter().map(|(k, v)| (k, v))).env("PATH", path);
        cmd
    }

    async fn path(&self) -> OsString {
        if let Some(p) = self.path.lock().unwrap().clone() {
            return p;
        }
        match self.learn().await {
            Some(p) => {
                *self.path.lock().unwrap() = Some(p.clone());
                p
            }
            // Not remembered: the next call tries again.
            None => self
                .inherited
                .iter()
                .find(|(k, _)| k == "PATH")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| FALLBACK_PATH.into()),
        }
    }

    async fn learn(&self) -> Option<OsString> {
        let script = format!("printf '%s%s%s' {MARK} \"$PATH\" {MARK}");
        let mut cmd = Command::new(&self.shell);
        cmd.env_clear().envs(self.inherited.iter().map(|(k, v)| (k, v))).args(["-l", "-i", "-c", &script]);
        let out = exec(cmd, b"", SHELL_LIMIT).await.ok()?;
        // The last pair: a `.zshrc` could print the marker itself.
        let end = rfind(&out, MARK.as_bytes())?;
        let at = rfind(&out[..end], MARK.as_bytes())? + MARK.len();
        let path = &out[at..end];
        (!path.is_empty()).then(|| OsStr::from_bytes(path).to_owned())
    }
}

fn is_session_var(k: &OsStr) -> bool {
    let k = k.as_bytes();
    // Not `CLAUDE_CONFIG_DIR`: it picks the user's sign-in.
    k == b"CTHUX_SESSION_ID"
        || k == b"CLAUDECODE"
        || k == b"CLAUDE_PID"
        || k == b"CLAUDE_EFFORT"
        || k.starts_with(b"CLAUDE_CODE_")
        || k.starts_with(b"CMUX_")
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// `program` as a path: itself when it has a `/`, else the first executable
/// of that name in a `PATH` folder.
fn resolve(program: &str, path: &OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if program.contains('/') {
        return Some(PathBuf::from(program));
    }
    std::env::split_paths(path).map(|d| d.join(program)).find(|p| {
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

async fn read_into<R: tokio::io::AsyncRead + Unpin>(s: Option<R>, buf: &mut Vec<u8>) {
    if let Some(mut s) = s {
        let _ = s.read_to_end(buf).await;
    }
}

/// Runs `cmd` in a process group of its own (a new session, in fact: no
/// terminal either) and collects its stdout.
async fn exec(mut cmd: Command, stdin: &[u8], limit: Duration) -> Result<Vec<u8>, RunError> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // SAFETY: only `setsid`, which is async-signal-safe, runs between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => RunError::NotFound,
        _ => RunError::Io(e.to_string()),
    })?;
    let pid = child.id();
    let mut sin = child.stdin.take();
    let mut sout = child.stdout.take();
    let mut serr = child.stderr.take();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let done = tokio::time::timeout(limit, async {
        let write = async {
            if let Some(s) = sin.as_mut() {
                // The program may exit without reading its input.
                let _ = s.write_all(stdin).await;
            }
            drop(sin.take());
        };
        let readers = async {
            tokio::join!(write, read_into(sout.take(), &mut out), read_into(serr.take(), &mut err));
        };
        tokio::pin!(readers);
        tokio::select! {
            status = child.wait() => {
                // A job the program left running may keep the pipes open
                // (it is not ours to kill): take what has arrived.
                let _ = tokio::time::timeout(GRACE, &mut readers).await;
                status
            }
            _ = &mut readers => child.wait().await,
        }
    })
    .await;
    match done {
        Ok(Ok(status)) if status.success() => Ok(out),
        Ok(Ok(status)) => Err(RunError::Failed {
            code: status.code(),
            stdout: out,
            stderr: String::from_utf8_lossy(&err).into_owned(),
        }),
        Ok(Err(e)) => Err(RunError::Io(e.to_string())),
        Err(_) => {
            if let Some(pid) = pid {
                // The group leader is not reaped yet, so the group still exists.
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
            let _ = child.wait().await;
            Err(RunError::TimedOut)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmp(name: &str) -> PathBuf {
        let d = PathBuf::from(format!("/tmp/cxt{}{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Tools whose login shell is the real zsh, reading its dotfiles from `home`.
    fn zsh_tools(home: &Path, extra: &[(&str, &str)]) -> Tools {
        let mut env: Vec<(OsString, OsString)> = vec![
            ("HOME".into(), home.into()),
            ("ZDOTDIR".into(), home.into()),
            ("PATH".into(), "/usr/bin:/bin".into()),
        ];
        env.extend(extra.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
        Tools::with_env(PathBuf::from("/bin/zsh"), env)
    }

    const LIMIT: Duration = Duration::from_secs(10);

    #[tokio::test]
    async fn finds_programs_on_the_login_shells_path() {
        let home = tmp("a");
        std::fs::create_dir(home.join("bin")).unwrap();
        script(&home.join("bin/stubtool"), "echo hello");
        std::fs::write(home.join(".zshrc"), format!("export PATH={}/bin:$PATH\n", home.display())).unwrap();
        let t = zsh_tools(&home, &[]);
        let out = t.run("stubtool", &[], &home, b"", LIMIT).await.unwrap();
        assert_eq!(out, b"hello\n");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn noise_in_zshrc_is_ignored() {
        let home = tmp("b");
        std::fs::create_dir(home.join("bin")).unwrap();
        script(&home.join("bin/stubtool"), "echo hello");
        std::fs::write(
            home.join(".zshrc"),
            format!("echo 'welcome back'\nexport PATH={}/bin:$PATH\necho '__cthux_path__junk'\n", home.display()),
        )
        .unwrap();
        let t = zsh_tools(&home, &[]);
        assert_eq!(t.run("stubtool", &[], &home, b"", LIMIT).await.unwrap(), b"hello\n");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn a_hanging_program_is_killed_with_its_children() {
        let dir = tmp("c");
        let stub = dir.join("hang");
        script(&stub, &format!("sleep 60 &\necho $! > {}/pid\nwait", dir.display()));
        let t = Tools::with_path(&dir);
        // 200 ms; when a loaded machine was too slow to start the stub, longer.
        let mut limit = Duration::from_millis(200);
        let pid: i32 = loop {
            let _ = std::fs::remove_file(dir.join("pid"));
            let r = t.run(stub.to_str().unwrap(), &[], &dir, b"", limit).await;
            assert_eq!(r, Err(RunError::TimedOut));
            if let Some(pid) = std::fs::read_to_string(dir.join("pid")).ok().and_then(|p| p.trim().parse().ok()) {
                break pid;
            }
            limit *= 2;
            assert!(limit < Duration::from_secs(10), "the stub never started");
        };
        let mut gone = false;
        for _ in 0..50 {
            if unsafe { libc::kill(pid, 0) } != 0 {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(gone, "the child sleep {pid} is still running");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_job_left_running_by_zshrc_does_not_hide_the_path() {
        let home = tmp("g");
        std::fs::create_dir(home.join("bin")).unwrap();
        script(&home.join("bin/stubtool"), "echo hello");
        std::fs::write(
            home.join(".zshrc"),
            format!("sleep 60 &\necho $! > {0}/jobpid\nexport PATH={0}/bin:$PATH\n", home.display()),
        )
        .unwrap();
        // What the same shell takes without the job, on this machine and under this load.
        let plain = tmp("g2");
        std::fs::write(plain.join(".zshrc"), format!("export PATH={}/bin:$PATH\n", home.display())).unwrap();
        let started = std::time::Instant::now();
        zsh_tools(&plain, &[]).run("stubtool", &[], &home, b"", LIMIT).await.unwrap();
        let base = started.elapsed();
        let _ = std::fs::remove_dir_all(&plain);
        let t = zsh_tools(&home, &[]);
        let started = std::time::Instant::now();
        let r = t.run("stubtool", &[], &home, b"", LIMIT).await;
        let took = started.elapsed();
        if let Some(pid) = std::fs::read_to_string(home.join("jobpid")).ok().and_then(|p| p.trim().parse::<i32>().ok()) {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        assert_eq!(r.unwrap(), b"hello\n");
        // The job runs for 60 s, the shell's time limit is 10.
        assert!(took < base + Duration::from_secs(2), "took {took:?}, without the job {base:?}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn a_missing_folder_is_not_a_missing_program() {
        let dir = tmp("h");
        script(&dir.join("tool"), "echo hi");
        let t = Tools::with_path(&dir);
        assert_eq!(t.run("tool", &[], &dir, b"", LIMIT).await.unwrap(), b"hi\n");
        let r = t.run("tool", &[], &dir.join("nowhere"), b"", LIMIT).await;
        assert!(matches!(r, Err(RunError::Io(_))), "{r:?}");
        assert!(t.path.lock().unwrap().is_some(), "the learned PATH was dropped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_program_installed_later_is_found() {
        let home = tmp("d");
        std::fs::create_dir(home.join("bin")).unwrap();
        std::fs::write(home.join("extra"), "").unwrap();
        std::fs::write(home.join(".zshrc"), "export PATH=\"$(cat $HOME/extra):$PATH\"\n").unwrap();
        let t = zsh_tools(&home, &[]);
        assert_eq!(t.run("latertool", &[], &home, b"", LIMIT).await, Err(RunError::NotFound));
        script(&home.join("bin/latertool"), "echo late");
        std::fs::write(home.join("extra"), format!("{}/bin", home.display())).unwrap();
        assert_eq!(t.run("latertool", &[], &home, b"", LIMIT).await.unwrap(), b"late\n");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn session_variables_do_not_leak() {
        let home = tmp("e");
        script(&home.join("printenv"), "/usr/bin/env");
        let t = zsh_tools(
            &home,
            &[
                ("CTHUX_SESSION_ID", "s1"),
                ("CLAUDECODE", "1"),
                ("CLAUDE_PID", "42"),
                ("CLAUDE_EFFORT", "high"),
                ("CLAUDE_CODE_X", "1"),
                ("CMUX_SURFACE", "1"),
                ("CLAUDE_CONFIG_DIR", "/keep/claude"),
                ("KEEP_ME", "yes"),
            ],
        );
        let out = t.run(home.join("printenv").to_str().unwrap(), &[], &home, b"", LIMIT).await.unwrap();
        let out = String::from_utf8(out).unwrap();
        for gone in ["CTHUX_SESSION_ID", "CLAUDECODE", "CLAUDE_PID", "CLAUDE_EFFORT", "CLAUDE_CODE_X", "CMUX_SURFACE"] {
            assert!(!out.contains(gone), "{gone} leaked:\n{out}");
        }
        assert!(out.contains("KEEP_ME=yes"));
        // It picks the user's sign-in.
        assert!(out.contains("CLAUDE_CONFIG_DIR=/keep/claude"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn failures_keep_stdout_and_stdin_is_passed() {
        let dir = tmp("f");
        script(&dir.join("bad"), "cat; echo oops >&2; exit 3");
        let t = Tools::with_path(&dir);
        let r = t.run("bad", &[], &dir, b"in", LIMIT).await;
        assert_eq!(r, Err(RunError::Failed { code: Some(3), stdout: b"in".to_vec(), stderr: "oops\n".into() }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
