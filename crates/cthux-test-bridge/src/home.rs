//! What the bridge may start with: a new folder below `/tmp`, and no variable
//! that could lead to the user's own cthux.

use cthux_proto::{file_build_id, Layout};
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};

const KNOWN: [&str; 14] = [
    "CTHUX_HOME",
    "CTHUX_BRIDGE_TOKEN",
    "CTHUX_RLYEHD_BIN",
    "CTHUX_HOLDER_BIN",
    "CTHUX_HOOK_BIN",
    "CTHUX_BRIEF_BIN",
    "CTHUX_LINEAR_BIN",
    "CTHUX_LINEAR_KEY_FILE",
    "CTHUX_SHELL",
    "CTHUX_END_GRACE_MS",
    "CTHUX_APP_GONE_MS",
    "CTHUX_CLASHES_MS",
    "CTHUX_CLASH_LASTS_MS",
    "CTHUX_VIEW",
];

pub fn check_variables(names: impl Iterator<Item = OsString>) -> Result<(), String> {
    for name in names {
        let name = name.to_string_lossy();
        if name.starts_with("CTHUX_") && !KNOWN.contains(&name.as_ref()) {
            return Err(format!("{name} is set: start it with an environment of its own"));
        }
    }
    Ok(())
}

/// The service runs copies of these programs in its own folder. A new
/// program file is scanned by antivirus software before it first runs, which
/// can take seconds. So each run gets links to the one file, where the service
/// finds its copies done.
pub fn link_programs(layout: &Layout, holder: Option<&OsStr>, hook: Option<&OsStr>) -> std::io::Result<()> {
    let bin = layout.bin_dir();
    std::fs::DirBuilder::new().mode(0o700).create(&bin)?;
    if let Some(holder) = holder {
        let copy = format!("cthux-holder-{}", file_build_id(Path::new(holder))?);
        std::fs::hard_link(Path::new(holder).canonicalize()?, bin.join(copy))?;
    }
    if let Some(hook) = hook {
        std::fs::hard_link(Path::new(hook).canonicalize()?, bin.join("cthux-hook"))?;
    }
    let shims = bin.join("shim");
    std::fs::DirBuilder::new().mode(0o700).create(&shims)?;
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rlyehd/assets");
    for (command, script) in [("claude", "claude-shim.zsh"), ("cthux", "cthux.zsh")] {
        std::fs::hard_link(assets.join(script), shims.join(command))?;
    }
    Ok(())
}

/// `home` as a folder that is new or empty, and directly below `/tmp`.
pub fn claim(home: Option<&OsStr>) -> Result<PathBuf, String> {
    let home = Path::new(home.unwrap_or_default());
    let no = |why: &str| format!("CTHUX_HOME must be a new folder directly below /tmp, not {home:?}: {why}");
    let parts: Vec<Component> = home.components().collect();
    let direct = match parts.as_slice() {
        [Component::RootDir, Component::Normal(a), Component::Normal(_)] => *a == "tmp",
        [Component::RootDir, Component::Normal(a), Component::Normal(b), Component::Normal(_)] => *a == "private" && *b == "tmp",
        _ => false,
    };
    if !direct {
        return Err(no("it is somewhere else"));
    }
    match std::fs::symlink_metadata(home) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::DirBuilder::new().mode(0o700).create(home).map_err(|e| no(&e.to_string()))?;
        }
        Err(e) => return Err(no(&e.to_string())),
        Ok(m) if !m.is_dir() => return Err(no("it is no folder")),
        Ok(_) => {
            let mut entries = std::fs::read_dir(home).map_err(|e| no(&e.to_string()))?;
            if entries.next().is_some() {
                return Err(no("it isn't empty"));
            }
        }
    }
    Ok(home.to_path_buf())
}
