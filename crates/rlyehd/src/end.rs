//! Ending a session from outside, for good. Every pid comes from a file and
//! may be another program's by now, so each signal is preceded by a check of
//! whose it is.

use crate::spawn::{read_meta, signal_pid, READY_TIMEOUT};
use crate::store::Removing;
use cthux_proto::Layout;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

/// How long a session has to end after the hang-up.
const HANGUP_GRACE: Duration = Duration::from_secs(3);
/// How long its holder may take to end after its child: it reads the last
/// output (0.5 s) and delivers `Exited` (2 s) first.
const HOLDER_GRACE: Duration = Duration::from_secs(4);
/// After its own SIGKILL.
const KILL_GRACE: Duration = Duration::from_secs(1);
/// The most `end_session` takes for a session that is up.
pub const LONGEST_END: Duration = HANGUP_GRACE.saturating_add(HOLDER_GRACE).saturating_add(KILL_GRACE);
/// How long a holder that was just started may take to show its meta.
const APPEAR_GRACE: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(20);

/// Notes what runs of session `id`, as it is now: enough to end
/// what is left of it even when its shell and its holder are gone by then.
pub fn note(layout: &Layout, id: &str) -> Removing {
    let mut target = Target::new(layout, Removing { id: id.into(), at: now_secs(), ..Removing::default() });
    target.child();
    target.note.holder_pid = target.holder_pid;
    target.note
}

/// Ends a noted session: hangs up on its child and on what runs in the
/// terminal's foreground, as closing a terminal does, and kills those two if
/// they are still there after `HANGUP_GRACE`. Other background jobs are left
/// alone: a `nohup` one can't be told from a leftover. A holder that stays
/// after that is killed. True once all of these are gone.
pub async fn end_session(layout: &Layout, note: Removing) -> bool {
    if note.starting {
        // rlyehd was restarted meanwhile: the holder may be up any moment.
        within(READY_TIMEOUT, || read_meta(layout, &note.id).is_some()).await;
    }
    let mut target = Target::new(layout, note);
    target.signal(libc::SIGHUP);
    if !within(HANGUP_GRACE, || target.ended()).await {
        target.signal(libc::SIGKILL);
    }
    if !within(HOLDER_GRACE, || target.holder().is_none()).await {
        if let Some(pid) = target.holder() {
            eprintln!("rlyehd: session {}: its holder doesn't end; killing it", target.note.id);
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
    within(KILL_GRACE, || target.holder().is_none() && target.ended()).await
}

/// Waits a moment for a holder that may be coming up, started right before
/// rlyehd was gone: it would run beside the next one.
pub async fn let_come_up(layout: &Layout, id: &str) {
    // An exit file: the last one has ended, and none was started since.
    within(APPEAR_GRACE, || read_meta(layout, id).is_some() || layout.holder_exit(id).exists()).await;
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

async fn within(time: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + time;
    while !done() {
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL).await;
    }
    true
}

struct Target {
    note: Removing,
    /// 0: it has no meta.
    holder_pid: u32,
}

impl Target {
    fn new(layout: &Layout, mut note: Removing) -> Target {
        let meta = read_meta(layout, &note.id);
        if let Some(m) = &meta {
            note.child_pid = m.child_pid;
        }
        Target { note, holder_pid: meta.map_or(0, |m| m.holder_pid) }
    }

    fn holder(&self) -> Option<i32> {
        signal_pid(self.holder_pid).filter(|_| is_holder_of(self.holder_pid, &self.note.id))
    }

    /// The session's own process, while it is the holder's child. Notes the
    /// foreground group: every one it sees, as a shell that is hung up on may
    /// take the terminal back before it exits.
    fn child(&mut self) -> Option<i32> {
        self.holder()?;
        let pid = signal_pid(self.note.child_pid)?;
        let info = bsd_info(pid).filter(|i| i.pbi_ppid == self.holder_pid)?;
        if let Some(group) = signal_pid(info.e_tpgid).filter(|g| !self.note.groups.contains(g)) {
            self.note.groups.push(group);
        }
        // The session id is surely ours up to now, also for what began since.
        self.note.at = now_secs();
        Some(pid)
    }

    /// The noted groups that still have a process of this terminal session
    /// that began while its shell was last seen: ids are used again, after a
    /// restart above all. The child leads that session, also once it has ended.
    fn groups(&self) -> Vec<i32> {
        let Some(session) = signal_pid(self.note.child_pid) else { return vec![] };
        let ours = |&pid: &i32| {
            pid > 1
                && bsd_info(pid).is_some_and(|i| i.pbi_start_tvsec <= self.note.at)
                && unsafe { libc::getsid(pid) } == session
        };
        let groups = self.note.groups.iter().copied().filter(|&g| g > 1);
        groups.filter(|&g| group_members(g).iter().any(ours)).collect()
    }

    fn ended(&mut self) -> bool {
        self.child().is_none() && self.groups().is_empty()
    }

    fn signal(&mut self, signal: libc::c_int) {
        // First: it notes the foreground group.
        let child = self.child();
        for group in self.groups() {
            unsafe { libc::killpg(group, signal) };
        }
        if let Some(pid) = child {
            unsafe { libc::kill(pid, signal) };
        }
    }
}

/// `None` for a process that is gone, or has ended and waits for its parent.
fn bsd_info(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let len = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), len) };
    (n == len).then_some(info)
}

/// Unused places hold 0.
fn group_members(group: i32) -> Vec<i32> {
    let mut pids = vec![0i32; 1024];
    let len = std::mem::size_of_val(pids.as_slice()) as libc::c_int;
    unsafe { libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), len) };
    pids
}

/// Whether process `pid` is the holder of session `id`, by its command line:
/// other sessions' holders run from the same file, and that may be deleted by
/// now (then the path of the running program can't be read any more).
pub fn is_holder_of(pid: u32, id: &str) -> bool {
    signal_pid(pid).and_then(command_line).is_some_and(|args| holds(&args, id))
}

/// `args` are a holder's that say `--id <id>`, before the `--` that starts
/// the session's own command. Each option takes one value.
fn holds(args: &[Vec<u8>], id: &str) -> bool {
    let Some((program, options)) = args.split_first() else { return false };
    let name = program.rsplit(|&b| b == b'/').next().unwrap_or_default();
    let mut options = options.chunks(2).take_while(|o| o[0] != b"--");
    name.starts_with(b"cthux-holder") && options.any(|o| o[0] == b"--id" && o.get(1).is_some_and(|v| v == id.as_bytes()))
}

/// The arguments of process `pid`, its name first.
fn command_line(pid: i32) -> Option<Vec<Vec<u8>>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut len = 0;
    let mut sysctl = |buf: *mut libc::c_void, len: &mut usize| unsafe {
        libc::sysctl(mib.as_mut_ptr(), mib.len() as u32, buf, len, std::ptr::null_mut(), 0)
    };
    // The length it needs; the process may be gone in between.
    if sysctl(std::ptr::null_mut(), &mut len) != 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    if sysctl(buf.as_mut_ptr().cast(), &mut len) != 0 {
        return None;
    }
    buf.truncate(len);
    parse_procargs(&buf)
}

/// `KERN_PROCARGS2`: the number of arguments, the executable's path, padding
/// zeros, then the arguments, each with a zero after it.
fn parse_procargs(buf: &[u8]) -> Option<Vec<Vec<u8>>> {
    let (count, rest) = buf.split_first_chunk::<4>()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let rest = &rest[rest.iter().position(|&b| b != 0)?..];
    let args: Vec<Vec<u8>> = rest.split(|&b| b == 0).take(count).map(<[u8]>::to_vec).collect();
    (args.len() == count).then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<Vec<u8>> {
        a.iter().map(|s| s.as_bytes().to_vec()).collect()
    }

    #[test]
    fn procargs_id() {
        let line = ["cthux-holder", "--id", "ab", "--name", "--id", "--", "x"];
        let mut buf = (line.len() as i32).to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/bin/cthux-holder\0\0\0\0");
        for a in line {
            buf.extend_from_slice(a.as_bytes());
            buf.push(0);
        }
        buf.extend_from_slice(b"HOME=/x\0");
        let parsed = parse_procargs(&buf).unwrap();
        assert_eq!(parsed, args(&line));
        assert!(holds(&parsed, "ab"));
        assert!(!holds(&parsed, "--"), "the value of --name isn't an option");
        assert!(!holds(&parsed, "a") && !holds(&parsed, "abc"));
        assert!(!holds(&args(&["cthux-holder", "--name", "n", "--", "--id", "ab"]), "ab"), "the session's own command");
        assert!(!holds(&args(&["cthux-holder", "--id"]), "ab") && !holds(&[], "ab"));
        assert!(holds(&args(&["/h/bin/cthux-holder-0123", "--id", "ab"]), "ab") && !holds(&args(&["/bin/cat", "--id", "ab"]), "ab"));
        assert_eq!(parse_procargs(b"\x01\0"), None);
        assert_eq!(parse_procargs(&[]), None);
    }

    #[test]
    fn only_the_holder_itself() {
        let me = std::process::id();
        assert!(command_line(me as i32).is_some_and(|a| !a.is_empty()));
        for pid in [me, 0, 1, u32::MAX] {
            assert!(!is_holder_of(pid, "ab"), "{pid}");
        }
    }

    #[test]
    fn a_group_counts_only_while_it_is_the_noted_one() {
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new("/bin/sleep");
        cmd.arg("60");
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = cmd.spawn().unwrap();
        let pid = child.id();
        let groups = |child_pid: u32, at: u64| {
            let note = Removing { id: "ab".into(), child_pid, groups: vec![0, 1, -1, pid as i32], at, ..Removing::default() };
            Target { note, holder_pid: 0 }.groups()
        };
        let now = now_secs();
        let found = (groups(pid, now + 1), groups(pid, now - 60), groups(std::process::id(), now + 1), groups(0, now + 1));
        child.kill().unwrap();
        child.wait().unwrap();
        // Noted; begun after the note; of another terminal session; no session.
        assert_eq!(found, (vec![pid as i32], vec![], vec![], vec![]));
    }

    #[test]
    fn processes_and_groups() {
        let me = std::process::id() as i32;
        let info = bsd_info(me).unwrap();
        assert_eq!(info.pbi_ppid, std::os::unix::process::parent_id());
        assert!(group_members(info.pbi_pgid as i32).contains(&me));
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id() as i32;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while bsd_info(pid).is_some() {
            assert!(std::time::Instant::now() < deadline, "a zombie counts as gone");
            std::thread::sleep(POLL);
        }
        child.wait().unwrap();
    }
}
