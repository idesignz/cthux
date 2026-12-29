//! The session's child process and its PTY.

use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::io::RawFd;
use std::path::{Path, PathBuf};

pub struct Pty {
    pub master: Box<dyn MasterPty + Send>,
    pub master_fd: RawFd,
    pub reader: Box<dyn Read + Send>,
    /// Never drop this while the child runs: portable-pty's writer types
    /// `\n` + VEOF into the terminal on drop.
    pub writer: Box<dyn Write + Send>,
    pub child: Box<dyn portable_pty::Child + Send + Sync>,
    pub pid: i32,
}

/// Starts `program args…` on a new 80x24 PTY in `cwd`, with exactly `env`.
pub fn spawn(program: &OsStr, args: &[OsString], cwd: &Path, env: Vec<(OsString, OsString)>) -> Result<Pty, String> {
    let pair = native_pty_system()
        .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .map_err(|e| format!("openpty: {e:#}"))?;
    let master = pair.master;
    let reader = master.try_clone_reader().map_err(|e| format!("pty reader: {e:#}"))?;
    let writer = master.take_writer().map_err(|e| format!("pty writer: {e:#}"))?;
    let master_fd = master.as_raw_fd().ok_or("pty master has no fd")?;

    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    cmd.cwd(cwd);
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    let child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("spawn {}: {e:#}", program.to_string_lossy()))?;
    // Only the child keeps the slave open, so the reader sees EOF when it is gone.
    drop(pair.slave);
    let pid = child.process_id().ok_or("child has no pid")? as i32;
    Ok(Pty { master, master_fd, reader, writer, child, pid })
}

/// The child's environment: `inherited`, minus what would tie the session to
/// whatever launched cthux (a Claude Code session, cmux), plus cthux's own.
pub fn child_env(
    inherited: impl IntoIterator<Item = (OsString, OsString)>,
    id: &str,
    name: &str,
    cthux_home: &Path,
) -> Vec<(OsString, OsString)> {
    let ours: [(&str, OsString); 6] = [
        ("CTHUX_SESSION_ID", id.into()),
        ("CTHUX_NAME", name.into()),
        ("CTHUX_HOME", cthux_home.as_os_str().to_owned()),
        ("TERM", "xterm-256color".into()),
        ("COLORTERM", "truecolor".into()),
        ("TERM_PROGRAM", "cthux".into()),
    ];
    let mut env: Vec<(OsString, OsString)> = inherited
        .into_iter()
        .filter(|(k, _)| !is_stripped(k) && !ours.iter().any(|(o, _)| k == o))
        .collect();
    let user_home = env
        .iter()
        .find(|(k, v)| k == "HOME" && !v.is_empty())
        .map(|(_, v)| PathBuf::from(v));
    if let Some((_, path)) = env.iter_mut().find(|(k, _)| k == "PATH") {
        *path = clean_path(path, user_home.as_deref());
    }
    env.extend(ours.into_iter().map(|(k, v)| (OsString::from(k), v)));
    env
}

fn is_stripped(key: &OsStr) -> bool {
    let k = key.as_bytes();
    k == b"CLAUDECODE" || k == b"CLAUDE_PID" || k.starts_with(b"CLAUDE_CODE_") || k.starts_with(b"CMUX_")
}

/// Drops `PATH` entries under `$HOME/.cmuxterm/` or `/Applications/cmux.app/`.
fn clean_path(path: &OsStr, user_home: Option<&Path>) -> OsString {
    let mut banned = vec![PathBuf::from("/Applications/cmux.app")];
    banned.extend(user_home.map(|h| h.join(".cmuxterm")));
    let kept: Vec<&[u8]> = path
        .as_bytes()
        .split(|&b| b == b':')
        .filter(|e| {
            let p = Path::new(OsStr::from_bytes(e));
            !banned.iter().any(|b| p.starts_with(b))
        })
        .collect();
    OsString::from_vec(kept.join(&b':'))
}

/// Blocks until the child exits: its exit code, or `-signal` if killed.
pub fn wait_child(pid: i32) -> i32 {
    let mut status = 0;
    loop {
        let r = unsafe { libc::waitpid(pid, &mut status, 0) };
        if r == pid {
            break;
        }
        if r == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        // ECHILD: nothing else reaps our child, so this should not happen.
        return 255;
    }
    if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSIGNALED(status) {
        -libc::WTERMSIG(status)
    } else {
        255
    }
}

/// SIGWINCH to the terminal's foreground process group (so a TUI started
/// from a shell redraws too), else to the child itself.
pub fn sigwinch(master_fd: RawFd, child_pid: i32) {
    unsafe {
        let pgrp = libc::tcgetpgrp(master_fd);
        if pgrp > 0 && libc::killpg(pgrp, libc::SIGWINCH) == 0 {
            return;
        }
        libc::kill(child_pid, libc::SIGWINCH);
    }
}

#[cfg(test)]
mod tests {
    use super::child_env;
    use std::ffi::OsString;
    use std::path::Path;

    fn env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    fn get<'a>(env: &'a [(OsString, OsString)], key: &str) -> Option<&'a str> {
        let mut hits = env.iter().filter(|(k, _)| k == key);
        let hit = hits.next().map(|(_, v)| v.to_str().unwrap());
        assert!(hits.next().is_none(), "{key} set twice");
        hit
    }

    #[test]
    fn child_env_strips_launcher_vars_and_sets_ours() {
        let inherited = env(&[
            ("HOME", "/Users/me"),
            ("LANG", "de_DE.UTF-8"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_PID", "42"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
            ("CLAUDE_CONFIG_DIR", "/keep"),
            ("CMUX_SOCKET_PATH", "/tmp/cmux.sock"),
            ("TERM", "xterm-ghostty"),
            ("TERM_PROGRAM", "cmux"),
            (
                "PATH",
                "/Users/me/.cmuxterm/bin:/usr/bin::/Applications/cmux.app/Contents/Resources/bin:/Users/me/.cmuxterm:/Users/me/.cmuxterminal/bin:/bin",
            ),
        ]);
        let out = child_env(inherited, "ab12cd34", "issue-1", Path::new("/tmp/cxt-1"));
        for gone in ["CLAUDECODE", "CLAUDE_PID", "CLAUDE_CODE_ENTRYPOINT", "CMUX_SOCKET_PATH"] {
            assert_eq!(get(&out, gone), None, "{gone}");
        }
        assert_eq!(get(&out, "HOME"), Some("/Users/me"));
        assert_eq!(get(&out, "LANG"), Some("de_DE.UTF-8"));
        assert_eq!(get(&out, "CLAUDE_CONFIG_DIR"), Some("/keep"));
        assert_eq!(get(&out, "PATH"), Some("/usr/bin::/Users/me/.cmuxterminal/bin:/bin"));
        assert_eq!(get(&out, "CTHUX_SESSION_ID"), Some("ab12cd34"));
        assert_eq!(get(&out, "CTHUX_NAME"), Some("issue-1"));
        assert_eq!(get(&out, "CTHUX_HOME"), Some("/tmp/cxt-1"));
        assert_eq!(get(&out, "TERM"), Some("xterm-256color"));
        assert_eq!(get(&out, "COLORTERM"), Some("truecolor"));
        assert_eq!(get(&out, "TERM_PROGRAM"), Some("cthux"));
    }

    #[test]
    fn child_env_without_home_still_cleans_cmux_app() {
        let out = child_env(
            env(&[("PATH", "/Applications/cmux.app/bin:/usr/bin")]),
            "x",
            "y",
            Path::new("/h"),
        );
        assert_eq!(get(&out, "PATH"), Some("/usr/bin"));
    }
}
