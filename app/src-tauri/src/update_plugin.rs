//! Versions from GitHub's releases, through Tauri's updater plugin.

use crate::update::{Answer, Available, Source};
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Runtime, Url};
use tauri_plugin_updater::{extract_path_from_executable, Error, Update, Updater, UpdaterExt};

const CHECK_LIMIT: Duration = Duration::from_secs(30);
const NO_ANSWER: &str = "GitHub didn't answer.";
const BROKE_OFF: &str = "The download broke off.";
const FAILED: &str = "The update didn't work.";
const NOT_OFFERED: &str = "That version isn't offered any more.";
const NO_BUNDLE: &str = "This build doesn't update itself: it isn't a cthux.app.";

type Slot = Arc<Mutex<Option<Update>>>;

pub struct PluginSource<R: Runtime> {
    app: AppHandle<R>,
    endpoint: Option<Url>,
    exe: Option<PathBuf>,
    check_limit: Duration,
    /// What the last check that got an answer found.
    found: Slot,
    /// What is being loaded and installed: a check may replace `found` meanwhile.
    taken: Slot,
}

impl<R: Runtime> PluginSource<R> {
    /// `endpoint`, `exe`: None for the configured feed and the running program.
    pub fn new(app: AppHandle<R>, endpoint: Option<Url>, exe: Option<PathBuf>) -> Self {
        PluginSource { app, endpoint, exe, check_limit: CHECK_LIMIT, found: Slot::default(), taken: Slot::default() }
    }

    /// How long a check may take; a download may take any time.
    pub fn check_limit(mut self, limit: Duration) -> Self {
        self.check_limit = limit;
        self
    }

    fn updater(&self) -> Result<Updater, Error> {
        let mut builder = self.app.updater_builder();
        if let Some(endpoint) = &self.endpoint {
            builder = builder.endpoints(vec![endpoint.clone()])?;
        }
        if let Some(exe) = &self.exe {
            builder = builder.executable_path(exe);
        }
        builder.build()
    }

    /// The program whose bundle is replaced.
    fn executable(&self) -> Option<PathBuf> {
        self.exe.clone().or_else(|| std::env::current_exe().ok())
    }
}

impl<R: Runtime> Source for PluginSource<R> {
    fn check(&self) -> Answer<Option<Available>> {
        let (updater, limit, found) = (self.updater(), self.check_limit, self.found.clone());
        Box::pin(async move {
            let updater = updater.map_err(sentence)?;
            let answer = tokio::time::timeout(limit, updater.check()).await.map_err(|_| NO_ANSWER.to_string())?;
            let update = answer.map_err(sentence)?;
            let available = update.as_ref().map(|u| Available { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() });
            *found.lock().unwrap_or_else(|e| e.into_inner()) = update;
            Ok(available)
        })
    }

    fn load(&self, version: &str, progress: Box<dyn Fn(Option<u8>) + Send + Sync>) -> Answer<Vec<u8>> {
        let bundled = self.executable().is_some_and(|exe| bundle(&exe).is_some());
        let update = self.found.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|u| u.version == version);
        *self.taken.lock().unwrap_or_else(|e| e.into_inner()) = update.clone();
        Box::pin(async move {
            if !bundled {
                return Err(NO_BUNDLE.into());
            }
            let update = update.ok_or(NOT_OFFERED)?;
            let mut loaded = 0;
            let on_chunk = move |chunk: usize, size: Option<u64>| {
                loaded += chunk as u64;
                progress(size.filter(|s| *s > 0).map(|s| (loaded * 100 / s).min(100) as u8));
            };
            update.download(on_chunk, || {}).await.map_err(|e| match sentence(e) {
                s if s == NO_ANSWER => BROKE_OFF.into(),
                s => s,
            })
        })
    }

    fn install(&self, package: Vec<u8>) -> Answer<()> {
        let update = self.taken.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Box::pin(async move {
            let update = update.ok_or(NOT_OFFERED)?;
            // The plugin may ask for a password on the main thread, and waits for it.
            let installed = tauri::async_runtime::spawn_blocking(move || update.install(package)).await;
            installed.map_err(|e| {
                eprintln!("cthux: update: {e}");
                FAILED.to_string()
            })?
            .map_err(sentence)
        })
    }

    fn restart(&self) {
        let bundle = self.executable().and_then(|exe| bundle(&exe));
        let opens = bundle.is_some_and(|bundle| {
            open_after(std::process::id(), &bundle, Path::new("/usr/bin/open"), Path::new("/usr/bin/osascript")).is_ok()
        });
        if opens {
            self.app.exit(0);
        } else {
            // Tauri's own restart opens a bundle in the background.
            self.app.restart();
        }
    }
}

/// The app that an update of `exe` replaces. None: the plugin would take
/// another folder for it, and delete all that is in there.
pub fn bundle(exe: &Path) -> Option<PathBuf> {
    extract_path_from_executable(exe).ok().filter(|path| path.extension().is_some_and(|e| e == "app"))
}

/// $1: pid, $2: bundle, $3: open, $4: osascript, $5: what it says if nothing opens.
const OPEN_AFTER: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.1; done
for pause in 0 1 1 2; do
  sleep "$pause"
  "$3" "$2" && exit
done
"$4" -e "$5"
"#;
const NOT_OPENED: &str = r#"display alert "cthux is updated, but it didn't open." message "Open it again from Applications.""#;

/// Opens `bundle` once the process `pid` has ended. While both run, the Dock
/// gives the new one an icon of its own, beside the one the user keeps there.
fn open_after(pid: u32, bundle: &Path, open: &Path, alert: &Path) -> std::io::Result<Child> {
    Command::new("/bin/sh")
        .args(["-c", OPEN_AFTER, "sh", &pid.to_string()])
        .args([bundle, open, alert])
        .arg(NOT_OPENED)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // launchd ends what is left in the app's process group.
        .process_group(0)
        .spawn()
}

fn sentence(error: Error) -> String {
    eprintln!("cthux: update: {error}");
    match error {
        Error::Reqwest(_) | Error::ReleaseNotFound | Error::Network(_) => NO_ANSWER.into(),
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) | Error::Serialization(_) | Error::Semver(_) => "The answer from GitHub can't be read.".into(),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) | Error::SignedVersionMismatch { .. } | Error::MissingSignedVersion => {
            "The download isn't from cthux's makers, so it wasn't installed.".into()
        }
        Error::Io(e) => match e.kind() {
            ErrorKind::PermissionDenied => "macOS didn't allow replacing cthux.",
            ErrorKind::StorageFull => "There isn't enough space on this Mac.",
            ErrorKind::NotFound => "cthux isn't where it was when it started. Open it again from Applications.",
            _ => FAILED,
        }
        .into(),
        Error::PreviousAppNotRestored(kept) => format!("cthux couldn't be replaced. The previous version is at {}.", kept.display()),
        _ => FAILED.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Error as IoError;
    use std::os::unix::fs::PermissionsExt;

    /// A program in `folder` that notes its arguments in `<name>.log`, then runs `then`.
    fn noting(folder: &Path, name: &str, then: &str) -> PathBuf {
        let program = folder.join(name);
        std::fs::write(&program, format!("#!/bin/sh\necho \"$@\" >>'{}.log'\n{then}\n", program.display())).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    fn noted(program: &Path) -> String {
        std::fs::read_to_string(format!("{}.log", program.display())).unwrap_or_default()
    }

    #[test]
    fn the_new_version_opens_once_the_old_one_has_ended() {
        let folder = tempfile::tempdir().unwrap();
        let (open, alert) = (noting(folder.path(), "open", ""), noting(folder.path(), "alert", ""));
        let mut old = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let mut helper = open_after(old.id(), Path::new("/A b/cthux.app"), &open, &alert).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        let early = noted(&open);
        old.kill().unwrap();
        old.wait().unwrap();
        helper.wait().unwrap();
        assert_eq!(early, "", "opened while the old one runs");
        assert_eq!(noted(&open), "/A b/cthux.app\n");
        assert_eq!(noted(&alert), "");
    }

    #[test]
    fn a_new_version_that_does_not_open_is_tried_again_and_then_said() {
        let folder = tempfile::tempdir().unwrap();
        let (open, alert) = (noting(folder.path(), "open", "exit 1"), noting(folder.path(), "alert", ""));
        let mut old = Command::new("/usr/bin/true").spawn().unwrap();
        old.wait().unwrap();
        open_after(old.id(), Path::new("/A b/cthux.app"), &open, &alert).unwrap().wait().unwrap();
        assert_eq!(noted(&open), "/A b/cthux.app\n".repeat(4));
        assert!(noted(&alert).contains("Open it again from Applications."), "{}", noted(&alert));
    }

    #[test]
    fn a_failed_install_says_what_happened() {
        let io = |kind| Error::Io(IoError::new(kind, "os error 17 at /private/var/x"));
        assert_eq!(sentence(io(ErrorKind::PermissionDenied)), "macOS didn't allow replacing cthux.");
        assert_eq!(sentence(io(ErrorKind::StorageFull)), "There isn't enough space on this Mac.");
        assert_eq!(sentence(io(ErrorKind::NotFound)), "cthux isn't where it was when it started. Open it again from Applications.");
        let kept = Error::PreviousAppNotRestored("/Applications/cthux (previous version).app".into());
        assert_eq!(sentence(kept), "cthux couldn't be replaced. The previous version is at /Applications/cthux (previous version).app.");
        assert_eq!(sentence(io(ErrorKind::Other)), "The update didn't work.");
        assert_eq!(sentence(Error::TempDirNotOnSameMountPoint), "The update didn't work.");
    }

    #[test]
    fn a_feed_that_cannot_be_used_says_so() {
        let json = serde_json::from_str::<u8>("x").unwrap_err();
        for error in [
            Error::TargetNotFound("darwin-aarch64".into()),
            Error::TargetsNotFound(vec!["darwin-aarch64".into()]),
            Error::Serialization(json),
            Error::Semver("x".parse::<semver::Version>().unwrap_err()),
        ] {
            assert_eq!(sentence(error), "The answer from GitHub can't be read.");
        }
    }
}
