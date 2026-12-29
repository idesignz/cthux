//! Holder processes: starting them, talking `Hello` to them, watching them
//! end, and removing what they leave in `run/`.

use crate::agent::{LaunchCtx, LaunchSpec};
use crate::scrollback::Scrollback;
use anyhow::Context;
use cthux_proto::*;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

/// How long a new holder has to answer `Hello`. It normally takes
/// milliseconds; under load (a build, many sessions starting) it can take
/// seconds, and waiting costs nothing when it is quick.
pub(crate) const READY_TIMEOUT: Duration = Duration::from_secs(10);
const READY_POLL: Duration = Duration::from_millis(10);
/// How long a holder has to answer before something is typed into it.
pub(crate) const TYPE_TIMEOUT: Duration = Duration::from_secs(2);
/// Between a text and its Return, as measured in docs/spike/briefs-facts.md.
const TYPE_PAUSE: Duration = Duration::from_millis(100);

/// `$CTHUX_HOLDER_BIN`, else `cthux-holder` next to this executable.
pub fn holder_bin() -> anyhow::Result<PathBuf> {
    if let Some(p) = std::env::var_os("CTHUX_HOLDER_BIN").filter(|p| !p.is_empty()) {
        return Ok(p.into());
    }
    Ok(std::env::current_exe()?.with_file_name("cthux-holder"))
}

/// Copies the holder binary `src` into `bin_dir` as
/// `cthux-holder-<build id>` (unless that copy is already there) and returns
/// the copy, which holders are then started from. Replacing the app bundle
/// thus never rewrites the binary of a running holder (in place, that can
/// get it killed by code-signing checks); copies of older builds stay for
/// the holders still running them.
pub fn install_holder(bin_dir: &Path, src: &Path) -> anyhow::Result<PathBuf> {
    let bytes = std::fs::read(src).with_context(|| format!("read {}", src.display()))?;
    let dst = bin_dir.join(format!("cthux-holder-{}", build_id(&bytes)));
    install_file(&dst, &bytes)?;
    Ok(dst)
}

/// Puts `content` at `dst` as an executable, unless it is there already.
pub fn install_file(dst: &Path, content: &[u8]) -> anyhow::Result<()> {
    let ok = std::fs::read(dst).is_ok_and(|c| c == content)
        && std::fs::metadata(dst).is_ok_and(|m| m.permissions().mode() & 0o111 == 0o111);
    if ok {
        return Ok(());
    }
    // Write beside it and rename: replacing a binary that sessions are
    // executing in place would fail (ETXTBSY) or corrupt it.
    let tmp = dst.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, content).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&tmp, dst).with_context(|| format!("install {}", dst.display()))
}

/// `$CTHUX_SHELL`, else `$SHELL`, else the login shell from the user
/// database (rlyehd started by launchd or Finder has no `$SHELL`), else
/// `/bin/zsh`. Empty values count as unset.
pub fn session_shell_from(
    var: impl Fn(&str) -> Option<OsString>,
    login_shell: impl FnOnce() -> Option<PathBuf>,
) -> PathBuf {
    ["CTHUX_SHELL", "SHELL"]
        .iter()
        .find_map(|k| var(k).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .or_else(|| login_shell().filter(|p| !p.as_os_str().is_empty()))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
}

pub fn session_shell() -> PathBuf {
    session_shell_from(|k| std::env::var_os(k), login_shell)
}

/// `pw_shell` of the current user.
fn login_shell() -> Option<PathBuf> {
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let rc = unsafe { libc::getpwuid_r(libc::getuid(), &mut pwd, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() || pwd.pw_shell.is_null() {
        return None;
    }
    let sh = unsafe { std::ffi::CStr::from_ptr(pwd.pw_shell) };
    Some(PathBuf::from(OsStr::from_bytes(sh.to_bytes()))).filter(|p| !p.as_os_str().is_empty())
}

/// The executable of process `pid`, if it can be found.
pub fn holder_exe(pid: u32) -> Option<PathBuf> {
    let pid = signal_pid(pid)?;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(PathBuf::from(OsStr::from_bytes(&buf)))
}

/// Process `pid` runs `cthux-holder` or a copy of it (by its file name): a
/// pid from a stale meta may since be another program's.
pub fn runs_holder(pid: u32) -> bool {
    let exe = holder_exe(pid);
    exe.as_deref().and_then(Path::file_name).is_some_and(|n| n.as_bytes().starts_with(b"cthux-holder"))
}

fn is_holder_copy(name: &str) -> bool {
    name.strip_prefix("cthux-holder-")
        .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// The pid in a `<name>.tmp<pid>` leftover of `install_file`.
fn tmp_pid(name: &str) -> Option<u32> {
    let digits = name.rsplit_once('.')?.1.strip_prefix("tmp")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Too long for a pid: nobody's, so a leftover.
    Some(digits.parse().unwrap_or(0))
}

/// Removes `cthux-holder-<16 hex>` copies that are neither `current` nor in
/// `live`, and `*.tmp<digits>` leftovers (in `bin_dir`, `shim/`, `zdotdir/`)
/// whose pid isn't `alive`. Returns what it removed. Nothing else is touched.
pub fn prune_bin(bin_dir: &Path, current: &Path, live: &[PathBuf], alive: impl Fn(u32) -> bool) -> Vec<PathBuf> {
    // proc_pidpath returns resolved paths; the bin dir may sit under a symlink.
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let current = canon(current);
    let live: Vec<PathBuf> = live.iter().map(|p| canon(p)).collect();
    let mut removed = Vec::new();
    for dir in [bin_dir.to_path_buf(), bin_dir.join("shim"), bin_dir.join("zdotdir")] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let stale = if is_holder_copy(&name) && dir == bin_dir {
                {
                    let c = canon(&path);
                    c != current && !live.contains(&c)
                }
            } else if let Some(pid) = tmp_pid(&name) {
                pid == 0 || !alive(pid)
            } else {
                false
            };
            if stale && std::fs::remove_file(&path).is_ok() {
                removed.push(path);
            }
        }
    }
    removed
}

/// What rlyehd changes in its own environment for every holder it starts
/// (the holder passes the rest through to the session): variables that tie
/// a session to whatever started rlyehd, and a UTF-8 `LANG` when there is no
/// locale at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HolderEnv {
    pub remove: Vec<OsString>,
    pub set: Vec<(OsString, OsString)>,
}

impl HolderEnv {
    /// For this process's environment; asks macOS for the locale only if
    /// none is set.
    pub fn from_process() -> HolderEnv {
        let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        HolderEnv::new(&vars, apple_locale, locale_exists)
    }

    pub fn new(
        vars: &[(OsString, OsString)],
        apple_locale: impl FnOnce() -> Option<String>,
        has_locale: impl Fn(&str) -> bool,
    ) -> HolderEnv {
        let set = session_lang(vars, apple_locale, has_locale).map(|l| (OsString::from("LANG"), OsString::from(l)));
        HolderEnv { remove: leaked_vars(vars), set: set.into_iter().collect() }
    }
}

/// `LANG` for sessions when `vars` name no locale at all (none of `LC_ALL`,
/// `LC_CTYPE`, `LANG`), as for an app opened from Finder: the macOS region
/// (`AppleLocale`, e.g. `de_DE`) as `<it>.UTF-8` if that locale exists, else
/// `en_US.UTF-8`. Without it, a login zsh falls back to `C.UTF-8` (macOS's
/// /etc/zprofile) and other shells and programs to the C locale, where
/// umlauts show as raw bytes. `None`: a locale is set; leave it.
pub fn session_lang(
    vars: &[(OsString, OsString)],
    apple_locale: impl FnOnce() -> Option<String>,
    has_locale: impl Fn(&str) -> bool,
) -> Option<String> {
    let is_set = |k: &str| vars.iter().any(|(n, v)| n == k && !v.is_empty());
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(is_set) {
        return None;
    }
    let region = apple_locale()
        .map(|l| l.split('@').next().unwrap_or_default().trim().to_string())
        .filter(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .map(|l| format!("{l}.UTF-8"))
        .filter(|l| has_locale(l));
    Some(region.unwrap_or_else(|| "en_US.UTF-8".to_string()))
}

/// Whether macOS has locale `name` (e.g. `de_DE.UTF-8`).
pub fn locale_exists(name: &str) -> bool {
    Path::new("/usr/share/locale").join(name).is_dir()
}

/// `defaults read -g AppleLocale`, e.g. `de_DE` or `en_US@rg=dezzzz`.
pub fn apple_locale() -> Option<String> {
    let out = Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Variables in `vars` that describe the terminal or tool rlyehd was
/// started from (a dev run from Ghostty, cmux, tmux, iTerm or a Claude Code
/// session), not the session's: they would mislead programs in it. The
/// holder already strips `CLAUDECODE`, `CLAUDE_PID`, `CLAUDE_CODE_*` and
/// `CMUX_*`, and sets `TERM`, `COLORTERM` and `TERM_PROGRAM` itself.
/// `CTHUX_TOLD` is what a Claude in another cthux session was told.
pub fn leaked_vars(vars: &[(OsString, OsString)]) -> Vec<OsString> {
    let claude_code = vars.iter().any(|(k, _)| k == "CLAUDECODE");
    vars.iter()
        .filter(|(k, v)| {
            let k = k.as_bytes();
            matches!(
                k,
                b"CLAUDE_EFFORT" | b"TMUX" | b"TMUX_PANE" | b"TERM_PROGRAM_VERSION" | b"LC_TERMINAL" | b"LC_TERMINAL_VERSION"
                    | b"CTHUX_TOLD"
            ) || k.starts_with(b"GHOSTTY_")
                || k.starts_with(b"ITERM_")
                || (k == b"GIT_EDITOR" && tool_editor(v, claude_code))
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// A `GIT_EDITOR` that a Claude or cmux tool set: one under their paths, or
/// Claude Code's `true` (no editor) in an environment it started.
fn tool_editor(v: &OsStr, claude_code: bool) -> bool {
    let v = v.to_string_lossy().to_ascii_lowercase();
    v.contains("cmux") || v.contains("claude") || (claude_code && v.trim() == "true")
}

/// `pid` as a target for `kill`: never 0 or 1, and never a value that turns
/// negative as an `i32` (a process group, or with -1 every process).
pub fn signal_pid(pid: u32) -> Option<i32> {
    i32::try_from(pid).ok().filter(|&p| p > 1)
}

/// The holder's own `--id` rule; also keeps ids from the store or from file
/// names from ever naming a path outside `run/` or `sessions/`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A connection to a holder that has been sent `Hello` and never `Attach`.
/// It receives `Hello` and `Exited`, and after a `Watch` also `Replay` and
/// `Output`.
pub struct HolderConn {
    stream: UnixStream,
    dec: FrameDecoder,
    /// From the holder's `Hello`; 0 until one is read (a `Slow` probe).
    pub proto: u16,
}

impl HolderConn {
    async fn input(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut frame = vec![];
        encode(&Frame { kind: FrameKind::Input, payload: bytes.to_vec() }, &mut frame);
        self.stream.write_all(&frame).await.map_err(|e| e.to_string())
    }

    /// The next frame; `None` on EOF or a broken stream. Cancel-safe.
    async fn next_frame(&mut self) -> Option<Frame> {
        let mut buf = [0u8; 4096];
        loop {
            match self.dec.next_frame() {
                Ok(Some(f)) => return Some(f),
                Ok(None) => {}
                Err(_) => return None,
            }
            match self.stream.read(&mut buf).await {
                Ok(0) | Err(_) => return None,
                Ok(n) => self.dec.push(&buf[..n]),
            }
        }
    }
}

/// A connection for `type_and_send` to the holder that serves `sock`. The
/// holder has answered on it, so what is typed arrives without a delay. Err:
/// why nothing can be typed.
pub async fn connect_to_type(sock: &Path) -> Result<HolderConn, String> {
    match probe(sock, TYPE_TIMEOUT).await {
        Probe::Alive(conn) => Ok(conn),
        Probe::Slow(_) => Err("it doesn't answer".into()),
        Probe::Exited | Probe::Gone => Err("it isn't running any more".into()),
    }
}

/// Types `text` into the session, and Return after it, within `TYPE_TIMEOUT`.
/// Err: why it failed.
pub async fn type_and_send(mut conn: HolderConn, text: &str) -> Result<(), String> {
    let typed = async {
        conn.input(text.as_bytes()).await?;
        tokio::time::sleep(TYPE_PAUSE).await;
        conn.input(b"\r").await
    };
    tokio::time::timeout(TYPE_TIMEOUT, typed).await.unwrap_or_else(|_| Err("it doesn't answer".into()))
}

pub enum Probe {
    /// Answered `Hello`.
    Alive(HolderConn),
    /// Accepted the connection (so a process serves the socket) but has not
    /// answered within the timeout.
    Slow(HolderConn),
    /// Answered `Exited`: its child has exited (its exit file is written),
    /// and the holder ends soon.
    Exited,
    /// Nothing listens, or it answered nothing it should.
    Gone,
}

/// Connects to a holder socket and says `Hello`.
pub async fn probe(sock: &Path, timeout: Duration) -> Probe {
    let Ok(mut stream) = UnixStream::connect(sock).await else {
        return Probe::Gone;
    };
    let mut hello = vec![];
    encode(&Frame { kind: FrameKind::Hello, payload: hello_payload() }, &mut hello);
    if stream.write_all(&hello).await.is_err() {
        return Probe::Gone;
    }
    let mut conn = HolderConn { stream, dec: FrameDecoder::new(), proto: 0 };
    // A holder whose child has exited sends `Exited` before anything else.
    match tokio::time::timeout(timeout, conn.next_frame()).await {
        Ok(Some(f)) if f.kind == FrameKind::Hello => {
            conn.proto = hello_proto(&f.payload);
            Probe::Alive(conn)
        }
        Ok(Some(f)) if f.kind == FrameKind::Exited => Probe::Exited,
        Ok(_) => Probe::Gone,
        Err(_) => Probe::Slow(conn),
    }
}

/// The version a holder's `Hello` names; one it can't parse counts as the
/// first, which knows no `Watch`.
fn hello_proto(payload: &[u8]) -> u16 {
    parse_hello(payload).unwrap_or(1)
}

/// Waits until the holder's child is gone, saving what the holder shows to
/// `out`: sends `Watch` when `proto >= 2` (reading a pending `Hello`
/// first); then a `Replay` resets `out` and `Output` appends to it.
/// `Some(code)` on `Exited` (with a code it can read), `None` on EOF. A
/// write error is logged once and never ends the watch.
pub async fn watch(mut conn: HolderConn, out: &mut Scrollback) -> Option<i32> {
    let mut watching = false;
    let mut logged = false;
    loop {
        if !watching && conn.proto >= 2 {
            let mut frame = vec![];
            encode(&Frame { kind: FrameKind::Watch, payload: vec![] }, &mut frame);
            // A holder gone already: EOF comes next.
            let _ = conn.stream.write_all(&frame).await;
            watching = true;
        }
        let f = conn.next_frame().await?;
        let saved = match f.kind {
            FrameKind::Exited => return parse_exited(&f.payload).ok(),
            FrameKind::Hello if conn.proto == 0 => {
                conn.proto = hello_proto(&f.payload);
                Ok(())
            }
            FrameKind::Replay => out.reset(&f.payload),
            FrameKind::Output => out.append(&f.payload),
            _ => Ok(()),
        };
        if let Err(e) = saved {
            if !std::mem::replace(&mut logged, true) {
                eprintln!("rlyehd: save output to {}: {e}", out.path().display());
            }
        }
    }
}

/// Whether a process `pid` exists (`kill(pid, 0)`); `None` for a pid that
/// can't be one.
pub fn pid_alive(pid: u32) -> Option<bool> {
    let pid = signal_pid(pid)?;
    Some(unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// Starts a detached holder for `ctx` running `spec` and waits until it
/// answers `Hello`. On failure the holder is killed; the caller removes its
/// files.
pub async fn start_holder(
    layout: &Layout,
    holder_bin: &Path,
    holder_env: &HolderEnv,
    agent: Agent,
    ctx: &LaunchCtx,
    spec: &LaunchSpec,
) -> Result<HolderConn, String> {
    let sock = layout.holder_socket(&ctx.id);
    check_socket_path(&sock).map_err(|e| e.to_string())?;
    let log_path = ctx.session_dir.join("holder.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("open {}: {e}", log_path.display()))?;
    let agent_arg = match agent {
        Agent::Claude => "claude",
        Agent::Shell => "shell",
    };
    let mut cmd = Command::new(holder_bin);
    for k in &holder_env.remove {
        cmd.env_remove(k);
    }
    cmd.envs(holder_env.set.iter().map(|(k, v)| (k, v)));
    cmd.arg("--id")
        .arg(&ctx.id)
        .arg("--name")
        .arg(&ctx.name)
        .arg("--agent")
        .arg(agent_arg)
        .arg("--cwd")
        .arg(&ctx.cwd)
        .arg("--")
        .arg(&spec.program)
        .args(&spec.args)
        .envs(spec.env.iter().map(|(k, v)| (k, v)))
        .env("CTHUX_HOME", &layout.home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    // Own session: signals to rlyehd's group never reach the holder.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn {}: {e}", holder_bin.display()))?;

    let deadline = Instant::now() + READY_TIMEOUT;
    let res = loop {
        if let Ok(Some(st)) = child.try_wait() {
            break Err(format!("holder exited ({st}) before answering"));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break Err(format!("holder did not answer within {READY_TIMEOUT:?}"));
        }
        if let Probe::Alive(conn) = probe(&sock, left).await {
            break Ok(conn);
        }
        tokio::time::sleep(READY_POLL.min(left)).await;
    };
    match res {
        Ok(conn) => {
            reap(child);
            Ok(conn)
        }
        Err(e) => {
            if let Some(pid) = read_meta(layout, &ctx.id).and_then(|m| signal_pid(m.child_pid)) {
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            let _ = child.kill();
            let _ = child.wait();
            Err(with_log_tail(e, &log_path))
        }
    }
}

/// The holder is our child until we exit; collect it when it ends.
fn reap(mut child: Child) {
    let _ = std::thread::Builder::new().name("reap-holder".into()).spawn(move || {
        let _ = child.wait();
    });
}

fn with_log_tail(msg: String, log: &Path) -> String {
    const TAIL: usize = 1000;
    let Ok(bytes) = std::fs::read(log) else { return msg };
    let tail = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(TAIL)..]);
    match tail.trim() {
        "" => msg,
        t => format!("{msg}: {t}"),
    }
}

pub fn read_meta(layout: &Layout, id: &str) -> Option<HolderMeta> {
    let bytes = std::fs::read(layout.holder_meta(id)).ok()?;
    serde_json::from_slice::<HolderMeta>(&bytes).ok().filter(|m| m.id == id)
}

pub fn read_exit_code(layout: &Layout, id: &str) -> Option<i32> {
    let bytes = std::fs::read(layout.holder_exit(id)).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    v.get("code")?.as_i64()?.try_into().ok()
}

/// Ids of every holder that left a file in `run/`.
pub fn run_ids(layout: &Layout) -> BTreeSet<String> {
    let Ok(rd) = std::fs::read_dir(layout.run_dir()) else {
        return BTreeSet::new();
    };
    rd.filter_map(|e| {
        let name = e.ok()?.file_name().into_string().ok()?;
        let name = name.strip_suffix(".tmp").unwrap_or(&name);
        let id = [".exit.json", ".json", ".sock"].iter().find_map(|s| name.strip_suffix(s))?;
        valid_id(id).then(|| id.to_string())
    })
    .collect()
}

/// A session's files in `run/`: its meta, socket and exit file, and the
/// `.tmp` each is written as (see `run_ids`).
pub fn run_files(layout: &Layout, id: &str) -> Vec<PathBuf> {
    let files = [layout.holder_meta(id), layout.holder_socket(id), layout.holder_exit(id)];
    let tmp = files.clone().map(|p| {
        let mut s = p.into_os_string();
        s.push(".tmp");
        PathBuf::from(s)
    });
    files.into_iter().chain(tmp).collect()
}

/// A session's `run/` files only: its saved output in `sessions/<id>` stays.
pub fn remove_run_files(layout: &Layout, id: &str) {
    if !valid_id(id) {
        return;
    }
    for p in run_files(layout, id) {
        let _ = std::fs::remove_file(p);
    }
}

/// Every file a session leaves behind: its `run/` files and `sessions/<id>`.
pub fn remove_files(layout: &Layout, id: &str) {
    if !valid_id(id) {
        return;
    }
    remove_run_files(layout, id);
    let _ = std::fs::remove_dir_all(layout.session_dir(id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_run_files() {
        let home = std::env::temp_dir().join(format!("rlyehd-run-{}", std::process::id()));
        let layout = Layout { home: home.clone() };
        std::fs::create_dir_all(layout.run_dir()).unwrap();
        for f in ["a1.json", "a1.sock", "b2.exit.json", "c3.sock", "d4.json.tmp", "e5.exit.json.tmp", "x.log", "..json"] {
            std::fs::write(layout.run_dir().join(f), b"").unwrap();
        }
        let ids: Vec<String> = run_ids(&layout).into_iter().collect();
        assert_eq!(ids, ["a1", "b2", "c3", "d4", "e5"]);
        remove_files(&layout, "a1");
        remove_files(&layout, "d4");
        remove_files(&layout, "e5");
        assert_eq!(run_ids(&layout).into_iter().collect::<Vec<_>>(), ["b2", "c3"]);
        // Only `run/`: the saved output stays.
        std::fs::create_dir_all(layout.session_dir("c3")).unwrap();
        std::fs::write(layout.scrollback_file("c3"), b"out").unwrap();
        remove_run_files(&layout, "c3");
        assert_eq!(run_ids(&layout).into_iter().collect::<Vec<_>>(), ["b2"]);
        assert!(layout.scrollback_file("c3").exists());
        remove_files(&layout, "c3");
        assert!(!layout.session_dir("c3").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    #[test]
    fn session_lang_only_without_any_locale() {
        let exists = |l: &str| ["de_DE.UTF-8", "en_US.UTF-8"].contains(&l);
        let de = || Some("de_DE".to_string());
        // Finder's environment: no locale at all.
        assert_eq!(session_lang(&vars(&[("HOME", "/h")]), de, exists).as_deref(), Some("de_DE.UTF-8"));
        // Region modifiers are not part of the locale name.
        let rg = || Some("de_DE@rg=chzzzz".to_string());
        assert_eq!(session_lang(&vars(&[]), rg, exists).as_deref(), Some("de_DE.UTF-8"));
        // A locale macOS has no UTF-8 variant of, or none read: en_US.UTF-8.
        for apple in [Some("en_DE".to_string()), Some("x/../y".to_string()), Some(String::new()), None] {
            assert_eq!(session_lang(&vars(&[]), || apple.clone(), exists).as_deref(), Some("en_US.UTF-8"), "{apple:?}");
        }
        // Empty counts as unset.
        assert_eq!(session_lang(&vars(&[("LANG", "")]), de, exists).as_deref(), Some("de_DE.UTF-8"));
        // Any of these set: the user chose; never asks macOS.
        for k in ["LC_ALL", "LC_CTYPE", "LANG"] {
            let asked = std::cell::Cell::new(false);
            let apple = || {
                asked.set(true);
                Some("de_DE".to_string())
            };
            assert_eq!(session_lang(&vars(&[(k, "C")]), apple, exists), None, "{k}");
            assert!(!asked.get(), "{k}");
        }
        // LC_TERMINAL is iTerm's, not a locale.
        assert!(session_lang(&vars(&[("LC_TERMINAL", "iTerm2")]), de, exists).is_some());
    }

    #[test]
    fn leaked_vars_are_removed_for_holders() {
        let env = vars(&[
            ("HOME", "/h"),
            ("PATH", "/usr/bin"),
            ("CLAUDE_EFFORT", "high"),
            ("CLAUDE_CONFIG_DIR", "/keep"),
            ("TMUX", "/tmp/tmux-501/default,1,0"),
            ("TMUX_PANE", "%1"),
            ("TERM_PROGRAM_VERSION", "1.2.3"),
            ("GHOSTTY_RESOURCES_DIR", "/Applications/Ghostty.app/Contents/Resources/ghostty"),
            ("GHOSTTY_SHELL_FEATURES", "cursor"),
            ("LC_TERMINAL", "iTerm2"),
            ("LC_TERMINAL_VERSION", "3.5"),
            ("CTHUX_TOLD", "0 - - -"),
            ("ITERM_SESSION_ID", "w0t0p0"),
            ("ITERM_PROFILE", "Default"),
            ("LC_ALL", "de_DE.UTF-8"),
            ("EDITOR", "vim"),
        ]);
        let removed: Vec<String> = leaked_vars(&env).iter().map(|k| k.to_string_lossy().into_owned()).collect();
        assert_eq!(
            removed,
            [
                "CLAUDE_EFFORT",
                "TMUX",
                "TMUX_PANE",
                "TERM_PROGRAM_VERSION",
                "GHOSTTY_RESOURCES_DIR",
                "GHOSTTY_SHELL_FEATURES",
                "LC_TERMINAL",
                "LC_TERMINAL_VERSION",
                "CTHUX_TOLD",
                "ITERM_SESSION_ID",
                "ITERM_PROFILE",
            ]
        );
    }

    #[test]
    fn git_editor_is_removed_only_when_a_tool_set_it() {
        let removed = |pairs: &[(&str, &str)]| !leaked_vars(&vars(pairs)).is_empty();
        assert!(removed(&[("GIT_EDITOR", "/Applications/cmux.app/Contents/Resources/bin/cmux-editor")]));
        assert!(removed(&[("GIT_EDITOR", "/Users/me/.cmuxterm/bin/edit --wait")]));
        assert!(removed(&[("GIT_EDITOR", "/Users/me/.claude/tools/editor")]));
        // Claude Code's Bash tool sets GIT_EDITOR=true (the holder strips CLAUDECODE).
        assert!(removed(&[("CLAUDECODE", "1"), ("GIT_EDITOR", "true")]));
        assert!(!removed(&[("GIT_EDITOR", "true")]));
        assert!(!removed(&[("GIT_EDITOR", "nvim")]));
        assert!(!removed(&[("GIT_EDITOR", "code --wait")]));
    }

    #[test]
    fn holder_env_combines_both() {
        let env = HolderEnv::new(&vars(&[("TMUX", "x")]), || Some("de_DE".into()), |_| true);
        assert_eq!(env.remove, [OsString::from("TMUX")]);
        assert_eq!(env.set, [(OsString::from("LANG"), OsString::from("de_DE.UTF-8"))]);
        let env = HolderEnv::new(&vars(&[("LANG", "en_GB.UTF-8")]), || None, |_| true);
        assert_eq!(env, HolderEnv::default());
    }

    #[test]
    fn only_real_pids_are_signalled() {
        assert_eq!(signal_pid(0), None);
        assert_eq!(signal_pid(1), None);
        assert_eq!(signal_pid(u32::MAX), None, "would be -1: every process");
        assert_eq!(signal_pid(1 << 31), None);
        assert_eq!(signal_pid(4242), Some(4242));
    }

    #[test]
    fn session_shell_order() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(*v))
        };
        let login = || Some(PathBuf::from("/bin/bash"));
        assert_eq!(session_shell_from(env(&[]), login), PathBuf::from("/bin/bash"));
        assert_eq!(session_shell_from(env(&[("SHELL", "")]), login), PathBuf::from("/bin/bash"));
        assert_eq!(session_shell_from(env(&[]), || None), PathBuf::from("/bin/zsh"));
        assert_eq!(session_shell_from(env(&[]), || Some(PathBuf::new())), PathBuf::from("/bin/zsh"));
        assert_eq!(session_shell_from(env(&[("SHELL", "/bin/sh")]), login), PathBuf::from("/bin/sh"));
        let both = env(&[("CTHUX_SHELL", "/opt/fish"), ("SHELL", "/bin/sh")]);
        assert_eq!(session_shell_from(both, login), PathBuf::from("/opt/fish"));
    }

    #[test]
    fn prune_keeps_live_and_current_copies() {
        let bin = std::env::temp_dir().join(format!("rlyehd-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(bin.join("shim")).unwrap();
        let hex = |c: char| c.to_string().repeat(16);
        let holder = |c: char| bin.join(format!("cthux-holder-{}", hex(c)));
        let own = std::process::id();
        let files = [
            holder('a'),
            holder('b'),
            holder('c'),
            bin.join(format!("cthux-holder-{}.tmp4000000", hex('c'))),
            bin.join(format!("shim/claude.tmp{own}")),
            bin.join("cthux-hook"),
        ];
        for f in &files {
            std::fs::write(f, b"x").unwrap();
        }
        let alive = |pid: u32| pid == own;
        let mut removed = prune_bin(&bin, &holder('a'), &[holder('b')], alive);
        removed.sort();
        let mut want = vec![holder('c'), files[3].clone()];
        want.sort();
        assert_eq!(removed, want);
        for (i, f) in files.iter().enumerate() {
            assert_eq!(f.exists(), !want.contains(&files[i]), "{}", f.display());
        }
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn prune_sees_live_copy_through_a_symlinked_bin_dir() {
        let root = std::env::temp_dir().join(format!("rlyehd-prune-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let name = |c: char| format!("cthux-holder-{}", c.to_string().repeat(16));
        for c in ['a', 'b', 'c'] {
            std::fs::write(root.join("real").join(name(c)), b"x").unwrap();
        }
        let bin = root.join("link");
        // As proc_pidpath reports them: resolved.
        let real = std::fs::canonicalize(&root).unwrap().join("real");
        let removed = prune_bin(&bin, &bin.join(name('a')), &[real.join(name('b'))], |_| false);
        assert_eq!(removed, vec![bin.join(name('c'))]);
        assert!(root.join("real").join(name('a')).exists() && root.join("real").join(name('b')).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pid_alive_by_kill_0() {
        assert_eq!(pid_alive(std::process::id()), Some(true));
        // Not ours to signal, but there.
        assert_eq!(pid_alive(std::os::unix::process::parent_id()), Some(true));
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert_eq!(pid_alive(pid), Some(false));
        assert_eq!(pid_alive(0), None);
        assert_eq!(pid_alive(1), None);
    }

    #[test]
    fn runs_holder_by_its_file_name() {
        assert!(!runs_holder(std::process::id()));
        let dir = std::env::temp_dir().join(format!("rlyehd-runs-holder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("cthux-holder-0123456789abcdef");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        let mut child = Command::new(&exe).arg("10").spawn().unwrap();
        let runs = runs_holder(child.id());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(runs);
        assert!(!runs_holder(0) && !runs_holder(1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_path_like_ids() {
        assert!(valid_id("ab12cd34") && valid_id("a-b_c"));
        for bad in ["", ".", "..", "../x", "a/b", "a b"] {
            assert!(!valid_id(bad), "{bad:?}");
        }
    }
}
