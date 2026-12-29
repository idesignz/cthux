//! zsh integration for every session, whatever runs in it. rlyehd points a
//! zsh session's `ZDOTDIR` at `bin/zdotdir`, whose `.zshenv` hands it back
//! to the user at once and then hooks the shell: each command and the
//! folder go to rlyehd (`cthux-hook event shell …`), and `bin/shim` stays
//! first on `PATH`. `bin/shim` holds the command `cthux` and those that
//! adapters wrap (`AgentAdapter::shims`).

use crate::spawn::install_file;
use anyhow::Context;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const ZSHENV: &str = include_str!("../assets/zshenv.zsh");
const CTHUX: &str = include_str!("../assets/cthux.zsh");

fn zdotdir(bin_dir: &Path) -> PathBuf {
    bin_dir.join("zdotdir")
}

/// Installs `bin/zdotdir/.zshenv`, `bin/shim/cthux`, and `bin/shim/<command>` for each
/// `(command, script)` in `shims`, each only when its content differs.
pub fn install(bin_dir: &Path, shims: &[(&str, &str)]) -> anyhow::Result<()> {
    let zdotdir = zdotdir(bin_dir);
    let shim_dir = bin_dir.join("shim");
    for dir in [&zdotdir, &shim_dir] {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    install_file(&zdotdir.join(".zshenv"), ZSHENV.as_bytes())?;
    for (command, script) in [("cthux", CTHUX)].iter().chain(shims) {
        install_file(&shim_dir.join(command), script.as_bytes())?;
    }
    Ok(())
}

/// What a session's env gets on top of its adapter's when its shell is zsh
/// (its file name is `zsh`; other shells get nothing) and cthux's `.zshenv`
/// is installed: `ZDOTDIR` pointing at it, and `CTHUX_USER_ZDOTDIR`, the
/// `ZDOTDIR` that file hands back, when rlyehd has a non-empty one. Without
/// the file (its install failed) zsh would read none of the user's
/// dotfiles, so the session gets nothing and runs as it would outside cthux.
pub fn session_env(shell: &Path, user_zdotdir: Option<&OsStr>, bin_dir: &Path) -> Vec<(String, String)> {
    let zdotdir = zdotdir(bin_dir);
    if !is_zsh(shell) || !zdotdir.join(".zshenv").is_file() {
        return vec![];
    }
    let mut env = vec![("ZDOTDIR".to_string(), zdotdir.display().to_string())];
    if let Some(user) = user_zdotdir.filter(|u| !u.is_empty()) {
        env.push(("CTHUX_USER_ZDOTDIR".to_string(), user.to_string_lossy().into_owned()));
    }
    env
}

/// A zsh, by its file name: the shells this integration hooks.
pub fn is_zsh(shell: &Path) -> bool {
    shell.file_name() == Some(OsStr::new("zsh"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn session_env_only_for_zsh() {
        let root = std::env::temp_dir().join(format!("rlyehd-shell-env-{}", std::process::id()));
        let bin = root.join("bin");
        install(&bin, &[]).unwrap();
        let ours = ("ZDOTDIR".to_string(), bin.join("zdotdir").display().to_string());
        let user = ("CTHUX_USER_ZDOTDIR".to_string(), "/u/zdot".to_string());
        for zsh in ["/bin/zsh", "/opt/homebrew/bin/zsh"] {
            let zsh = Path::new(zsh);
            assert_eq!(session_env(zsh, Some(OsStr::new("/u/zdot")), &bin), [ours.clone(), user.clone()]);
            assert_eq!(session_env(zsh, None, &bin), [ours.clone()]);
            assert_eq!(session_env(zsh, Some(OsStr::new("")), &bin), [ours.clone()], "empty counts as unset");
        }
        for other in ["/bin/bash", "/opt/homebrew/bin/fish", "/bin/zsh5", "zsh-wrapper"] {
            assert_eq!(session_env(Path::new(other), Some(OsStr::new("/u/zdot")), &bin), [], "{other}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_session_env_without_an_installed_zshenv() {
        let root = std::env::temp_dir().join(format!("rlyehd-shell-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let zsh = Path::new("/bin/zsh");
        // Nothing installed: zsh keeps the user's own ZDOTDIR and dotfiles.
        assert_eq!(session_env(zsh, Some(OsStr::new("/u/zdot")), &bin), []);
        // A folder where the file should be is no file either.
        std::fs::create_dir_all(bin.join("zdotdir/.zshenv")).unwrap();
        assert_eq!(session_env(zsh, None, &bin), []);
        std::fs::remove_dir_all(&root).unwrap();
        install(&bin, &[]).unwrap();
        assert_eq!(session_env(zsh, None, &bin), [("ZDOTDIR".to_string(), bin.join("zdotdir").display().to_string())]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn installs_zshenv_and_shims() {
        let bin = std::env::temp_dir().join(format!("rlyehd-shell-{}", std::process::id())).join("bin");
        install(&bin, &[("tool", "#!/bin/sh\n"), ("other", "#!/bin/zsh\n")]).unwrap();
        // Again: nothing changes, nothing fails.
        install(&bin, &[("tool", "#!/bin/sh\n"), ("other", "#!/bin/zsh\n")]).unwrap();
        assert_eq!(std::fs::read_to_string(bin.join("zdotdir/.zshenv")).unwrap(), ZSHENV);
        for (f, body) in [("shim/tool", "#!/bin/sh\n"), ("shim/other", "#!/bin/zsh\n")] {
            assert_eq!(std::fs::read_to_string(bin.join(f)).unwrap(), body);
            assert_eq!(std::fs::metadata(bin.join(f)).unwrap().permissions().mode() & 0o111, 0o111, "{f}");
        }
        assert_eq!(std::fs::metadata(bin.join("shim/cthux")).unwrap().permissions().mode() & 0o111, 0o111);
        std::fs::remove_dir_all(bin.parent().unwrap()).unwrap();
    }
}
