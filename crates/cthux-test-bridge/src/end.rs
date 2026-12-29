//! Ends what a run started: the service, its holders, their shells, and what
//! is only starting. A pid is only signalled while its parent or its program
//! shows that it is ours.

use cthux_app_lib::rlyeh_client::RlyehClient;
use std::process::Command;
use std::time::{Duration, Instant};

struct Process {
    pid: u32,
    parent: u32,
    program: String,
}

fn processes() -> Vec<Process> {
    let Ok(out) = Command::new("/bin/ps").args(["-axww", "-o", "pid=,ppid=,comm="]).output() else { return vec![] };
    let line = |l: &str| {
        let (pid, rest) = l.trim().split_once(' ')?;
        let (parent, program) = rest.trim().split_once(' ')?;
        Some(Process { pid: pid.parse().ok()?, parent: parent.parse().ok()?, program: program.trim().into() })
    };
    String::from_utf8_lossy(&out.stdout).lines().filter_map(line).collect()
}

fn signal(pid: u32, signal: i32) {
    if let Ok(pid @ 2..) = i32::try_from(pid) {
        unsafe { libc::kill(pid, signal) };
    }
}

/// Until `ours` finds nothing any more, ends what it finds.
async fn end_all(ours: impl Fn(&[Process]) -> Vec<u32>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let pids = ours(&processes());
        if pids.is_empty() {
            return;
        }
        if Instant::now() > deadline {
            eprintln!("cthux-test-bridge: these don't end: {pids:?}");
            return;
        }
        pids.into_iter().for_each(|pid| signal(pid, libc::SIGKILL));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn everything(client: &RlyehClient) {
    // A command still under way would start the service again. A start that
    // has begun holds the lock that `started_pid` waits for.
    std::env::set_var("CTHUX_RLYEHD_BIN", "/nonexistent");
    let me = std::process::id();
    let service = client.started_pid().await;
    let mut starting = vec![];
    if let Some(pid) = service.filter(|&s| processes().iter().any(|p| p.pid == s && p.parent == me)) {
        // Stopped, it starts nothing more. A holder that hasn't got as far as
        // its own program is only known as its child.
        signal(pid, libc::SIGSTOP);
        starting = processes().into_iter().filter(|p| p.parent == pid).map(|p| p.pid).collect();
        end_all(|all| all.iter().filter(|p| p.pid == pid && p.parent == me).map(|p| p.pid).collect()).await;
    }
    let bin = format!("{}/", client.layout.bin_dir().display());
    end_all(|all| {
        // Without its service, a holder belongs to launchd.
        let holders: Vec<u32> =
            all.iter().filter(|p| p.program.starts_with(&bin) || (p.parent == 1 && starting.contains(&p.pid))).map(|p| p.pid).collect();
        let shells = all.iter().filter(|p| holders.contains(&p.parent)).map(|p| p.pid);
        shells.chain(holders.iter().copied()).collect()
    })
    .await;
}
