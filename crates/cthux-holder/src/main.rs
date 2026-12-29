//! `cthux-holder`: owns one session's PTY in its own small, detached process,
//! so the session outlives the app and the service. Keep it minimal: changing
//! it is the one upgrade that ends running sessions.

mod modes;
mod pty;
mod ring;
mod server;

use cthux_proto::{check_socket_path, Agent, HolderMeta, Layout, HOLDER_PROTO_VERSION};
use server::MAX_RING_BYTES;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage: cthux-holder --id <id> --name <name> --agent <claude|shell> --cwd <dir> \
                     [--ring-bytes <n>] -- <program> [args…]";
const DEFAULT_RING_BYTES: usize = 4 * 1024 * 1024;
/// How long to keep reading the PTY after the child exits (until EOF).
const DRAIN_GRACE: Duration = Duration::from_millis(500);
/// How long to try delivering `Exited` before exiting anyway.
const FLUSH_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq)]
struct Args {
    id: String,
    name: String,
    agent: Agent,
    cwd: PathBuf,
    ring_bytes: usize,
    program: OsString,
    args: Vec<OsString>,
}

fn parse_args(argv: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut it = argv.into_iter();
    let (mut id, mut name, mut agent, mut cwd) = (None, None, None, None);
    let mut ring_bytes = DEFAULT_RING_BYTES;
    loop {
        let flag = it.next().ok_or("missing `-- <program>`")?;
        if flag == "--" {
            break;
        }
        let flag = flag.to_string_lossy().into_owned();
        let val = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let text = || val.to_str().map(str::to_owned).ok_or_else(|| format!("{flag}: not UTF-8"));
        match flag.as_str() {
            "--id" => id = Some(text()?),
            "--name" => name = Some(text()?),
            "--agent" => {
                agent = Some(match text()?.as_str() {
                    "claude" => Agent::Claude,
                    "shell" => Agent::Shell,
                    a => return Err(format!("--agent: unknown agent {a:?}")),
                })
            }
            "--cwd" => cwd = Some(PathBuf::from(val)),
            "--ring-bytes" => {
                ring_bytes = text()?
                    .parse()
                    .ok()
                    .filter(|n| (1..=MAX_RING_BYTES).contains(n))
                    .ok_or_else(|| format!("--ring-bytes: need 1..={MAX_RING_BYTES}"))?
            }
            f => return Err(format!("unknown option {f}")),
        }
    }
    let id = id.ok_or("missing --id")?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(format!("--id: {id:?} must be [A-Za-z0-9_-]+"));
    }
    let program = it.next().ok_or("missing program after --")?;
    Ok(Args {
        id,
        name: name.ok_or("missing --name")?,
        agent: agent.ok_or("missing --agent")?,
        cwd: cwd.ok_or("missing --cwd")?,
        ring_bytes,
        program,
        args: it.collect(),
    })
}

/// Best-effort: the holder may outlive whoever reads its stderr.
fn log(msg: &str) {
    let _ = writeln!(std::io::stderr(), "cthux-holder: {msg}");
}

fn main() {
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        // Own session and process group, so the spawner's group signals
        // (Ctrl-C, launchd tearing down a job) do not reach us. Fails
        // harmlessly if we already lead a group.
        libc::setsid();
    }
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            log(&format!("{e}\n{USAGE}"));
            std::process::exit(2);
        }
    };
    if let Err(e) = run(args) {
        log(&e);
        std::process::exit(1);
    }
    std::process::exit(0);
}

fn run(a: Args) -> Result<(), String> {
    let layout = Layout::from_env();
    let sock = layout.holder_socket(&a.id);
    let meta_path = layout.holder_meta(&a.id);
    check_socket_path(&sock).map_err(|e| e.to_string())?;
    if !a.cwd.is_dir() {
        return Err(format!("cwd {} is not a directory", a.cwd.display()));
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(layout.run_dir())
        .map_err(|e| format!("create {}: {e}", layout.run_dir().display()))?;

    let listener = bind(&sock)?;
    let started = (|| {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("tokio runtime: {e}"))?;
        let listener = {
            let _ctx = rt.enter();
            tokio::net::UnixListener::from_std(listener).map_err(|e| format!("listener: {e}"))?
        };
        let env = pty::child_env(std::env::vars_os(), &a.id, &a.name, &layout.home);
        let p = pty::spawn(&a.program, &a.args, &a.cwd, env)?;
        let meta = HolderMeta {
            id: a.id.clone(),
            name: a.name.clone(),
            agent: a.agent,
            cwd: a.cwd.clone(),
            holder_pid: std::process::id(),
            child_pid: p.pid as u32,
            created_at: rfc3339_utc(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()),
            proto: HOLDER_PROTO_VERSION,
        };
        // Without its meta nobody can find the session: end it right away.
        if let Err(e) = write_atomic(&meta_path, &serde_json::to_vec(&meta).expect("meta serializes")) {
            unsafe { libc::kill(p.pid, libc::SIGKILL) };
            return Err(format!("write {}: {e}", meta_path.display()));
        }
        Ok((rt, listener, p))
    })();
    let (rt, listener, p) = match started {
        Ok(x) => x,
        Err(e) => {
            let _ = std::fs::remove_file(&sock);
            return Err(e);
        }
    };

    let (input_tx, mut input_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    let (exit_tx, exit_rx) = tokio::sync::oneshot::channel::<i32>();
    let (eof_tx, eof_rx) = tokio::sync::oneshot::channel::<()>();
    let pty::Pty { master, master_fd, mut reader, mut writer, child, pid } = p;
    let shared = Arc::new(server::Shared::new(a.ring_bytes, master, master_fd, pid, input_tx));

    {
        let shared = shared.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => shared.on_output(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = eof_tx.send(());
        });
    }
    std::thread::spawn(move || {
        while let Some(bytes) = input_rx.blocking_recv() {
            let _ = writer.write_all(&bytes);
        }
        // Dropping the writer would type EOF into the child.
        std::mem::forget(writer);
    });
    std::thread::spawn(move || {
        let code = pty::wait_child(pid);
        drop(child);
        let _ = exit_tx.send(code);
    });

    rt.block_on(async {
        tokio::spawn(server::serve(listener, shared.clone()));
        let code = exit_rx.await.unwrap_or(255);
        // Output the child wrote right before exiting is still in the PTY.
        let _ = tokio::time::timeout(DRAIN_GRACE, eof_rx).await;
        let exit_path = layout.holder_exit(&a.id);
        if let Err(e) = write_atomic(&exit_path, &serde_json::to_vec(&serde_json::json!({ "code": code })).unwrap()) {
            log(&format!("write {}: {e}", exit_path.display()));
        }
        let writers = shared.finish(code);
        let _ = tokio::time::timeout(FLUSH_GRACE, async {
            for w in writers {
                let _ = w.await;
            }
        })
        .await;
    });
    let _ = std::fs::remove_file(&sock);
    let _ = std::fs::remove_file(&meta_path);
    Ok(())
}

/// Binds `path`, replacing a stale socket file but never a live holder's.
fn bind(path: &Path) -> Result<UnixListener, String> {
    let l = match UnixListener::bind(path) {
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if UnixStream::connect(path).is_ok() {
                return Err(format!("{} is already served by a live holder", path.display()));
            }
            let _ = std::fs::remove_file(path);
            UnixListener::bind(path)
        }
        r => r,
    }
    .map_err(|e| format!("bind {}: {e}", path.display()))?;
    l.set_nonblocking(true).map_err(|e| format!("bind {}: {e}", path.display()))?;
    Ok(l)
}

/// Write to a temp file, then rename: readers see the old file or the new one.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since the Unix epoch.
fn rfc3339_utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> Vec<OsString> {
        s.iter().map(OsString::from).collect()
    }

    #[test]
    fn rfc3339_known_instants() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(rfc3339_utc(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn parses_cli() {
        let a = parse_args(argv(&[
            "--id", "ab12cd34", "--name", "issue-1", "--agent", "claude", "--cwd", "/tmp", "--", "claude", "--resume", "x",
        ]))
        .unwrap();
        assert_eq!(
            a,
            Args {
                id: "ab12cd34".into(),
                name: "issue-1".into(),
                agent: Agent::Claude,
                cwd: "/tmp".into(),
                ring_bytes: 4_194_304,
                program: "claude".into(),
                args: argv(&["--resume", "x"]),
            }
        );
        let a = parse_args(argv(&[
            "--ring-bytes", "1024", "--agent", "shell", "--cwd", "/", "--name", "n", "--id", "i", "--", "sh",
        ]))
        .unwrap();
        assert_eq!((a.ring_bytes, a.agent), (1024, Agent::Shell));
    }

    #[test]
    fn rejects_bad_cli() {
        let base = ["--id", "i", "--name", "n", "--agent", "shell", "--cwd", "/"];
        let with = |extra: &[&str]| {
            let mut v: Vec<&str> = base.to_vec();
            v.extend_from_slice(extra);
            parse_args(argv(&v))
        };
        assert!(with(&["--"]).is_err(), "no program");
        assert!(with(&[]).is_err(), "no --");
        assert!(with(&["--bogus", "1", "--", "sh"]).is_err());
        assert!(with(&["--ring-bytes", "0", "--", "sh"]).is_err());
        assert!(with(&["--ring-bytes", "4194305", "--", "sh"]).is_err(), "over QUEUE_CAP / 2");
        assert_eq!(with(&["--ring-bytes", "4194304", "--", "sh"]).unwrap().ring_bytes, MAX_RING_BYTES);
        assert!(with(&["--agent", "vim", "--", "sh"]).is_err());
        assert!(parse_args(argv(&["--id", "../x", "--name", "n", "--agent", "shell", "--cwd", "/", "--", "sh"])).is_err());
        assert!(parse_args(argv(&["--name", "n", "--agent", "shell", "--cwd", "/", "--", "sh"])).is_err());
    }
}
