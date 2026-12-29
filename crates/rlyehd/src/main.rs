//! `rlyehd`: the cthux service. It creates sessions by spawning detached
//! `cthux-holder`s, finds them again after its own restart, keeps
//! `store.json`, and serves the JSON-lines control API.

use anyhow::Context;
use cthux_proto::{check_socket_path, file_build_id, Layout};
use rlyehd::{agent, api, registry, restore, spawn};
use std::fs::File;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::Path;

fn main() {
    if let Err(e) = run(Layout::from_env()) {
        eprintln!("rlyehd: {e:#}");
        std::process::exit(1);
    }
}

fn run(mut layout: Layout) -> anyhow::Result<()> {
    // Absolute before the chdir below: a relative CTHUX_HOME must keep
    // pointing at the same place.
    layout.home = std::path::absolute(&layout.home).context("make CTHUX_HOME absolute")?;
    for dir in [layout.home.clone(), layout.run_dir(), layout.home.join("sessions"), layout.bin_dir()] {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .with_context(|| format!("create {}", dir.display()))?;
    }
    let Some(_lock) = lock(&layout.home.join("rlyehd.lock"))? else {
        eprintln!("rlyehd: already running");
        return Ok(());
    };

    // Not fatal: shell sessions still work. Without the zsh integration they
    // run as plain zsh (no state, `claude` typed by hand is not followed);
    // without the Claude files, Claude sessions cannot start or report.
    if let Err(e) = agent::install_support_files(&layout.bin_dir()) {
        eprintln!("rlyehd: install helper files: {e:#}");
    }

    let sock = layout.control_socket();
    check_socket_path(&sock)?;
    // We hold the lock, so a socket file left here is a dead instance's.
    let _ = std::fs::remove_file(&sock);
    let listener =
        std::os::unix::net::UnixListener::bind(&sock).with_context(|| format!("bind {}", sock.display()))?;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;

    // Taken now: the file may be replaced by a newer build while we run.
    let build = std::env::current_exe()
        .and_then(|exe| file_build_id(&exe))
        .unwrap_or_else(|e| {
            eprintln!("rlyehd: hash own executable: {e}");
            "unknown".into()
        });
    let holder_src = std::path::absolute(spawn::holder_bin()?).context("make the holder path absolute")?;
    let holder_bin = spawn::install_holder(&layout.bin_dir(), &holder_src).unwrap_or_else(|e| {
        eprintln!("rlyehd: copy the holder into {}: {e:#}; using {}", layout.bin_dir().display(), holder_src.display());
        holder_src
    });
    let holder_env = spawn::HolderEnv::from_process();
    let shell = spawn::session_shell();
    // The default workspace's folder.
    let user_home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map_or_else(|| "/".into(), Into::into);
    // Saved sessions that ended before this come back.
    let boot = restore::boot_time();
    match std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        Some(h) => {
            if let Err(e) = std::env::set_current_dir(&h) {
                eprintln!("rlyehd: change to the home folder: {e}");
            }
        }
        None => eprintln!("rlyehd: no HOME; staying in the current folder"),
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let listener = tokio::net::UnixListener::from_std(listener)?;
        let svc_layout = layout.clone();
        let prune_current = holder_bin.clone();
        let svc = registry::Service::new(layout, holder_bin, holder_env, shell, build, user_home, boot);
        // Requests queue on the bound socket until discovery is done.
        svc.discover().await;
        svc.watch_pulls();
        svc.watch_clashes();
        let live: Vec<_> = svc
            .list()
            .iter()
            .filter_map(|s| spawn::read_meta(&svc_layout, &s.id))
            .filter_map(|m| spawn::holder_exe(m.holder_pid))
            .collect();
        let alive = |pid| spawn::pid_alive(pid).unwrap_or(true);
        for p in spawn::prune_bin(&svc_layout.bin_dir(), &prune_current, &live, alive) {
            eprintln!("rlyehd: removed old {}", p.display());
        }
        api::serve(listener, svc).await;
        Ok(())
    })
}

/// An exclusive `flock` on `path`, held while the file stays open; `None`
/// if another instance holds it. The fd is close-on-exec, so holders never
/// inherit the lock.
fn lock(path: &Path) -> anyhow::Result<Option<File>> {
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("open {}", path.display()))?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(f));
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
        return Ok(None);
    }
    Err(e).with_context(|| format!("lock {}", path.display()))
}
