//! Versions from GitHub's releases, through Tauri's updater plugin.

use crate::update::{Answer, Available, Source};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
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
        // Tauri's own restart opens a bundle in the background.
        if self.executable().is_some_and(|exe| open_anew(&exe)) {
            self.app.exit(0);
        } else {
            self.app.restart();
        }
    }
}

/// The app that an update of `exe` replaces. None: the plugin would take
/// another folder for it, and delete all that is in there.
pub fn bundle(exe: &Path) -> Option<PathBuf> {
    extract_path_from_executable(exe).ok().filter(|path| path.extension().is_some_and(|e| e == "app"))
}

/// Starts the bundle of `exe` once more, in front.
fn open_anew(exe: &Path) -> bool {
    let Some(bundle) = bundle(exe) else { return false };
    Command::new("/usr/bin/open").arg("-n").arg(bundle).status().is_ok_and(|s| s.success())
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
