//! Apple's on-device model, through the `cthux-brief` helper (Swift,
//! `helpers/cthux-brief`): `check`, and `about <instructions>` with the
//! material on stdin. The helper prints one JSON line and exits 0.

use super::{cut, written, WriteError, Writers, APPLE_CHARS, APPLE_LIMIT, CHECK_LIMIT, NOT_SUPPORTED};
use crate::agent::text::clean_text;
use crate::briefs::{Part, Written};
use crate::tools::RunError;
use serde_json::Value;

/// As the helper says it.
const NOT_READY: &str = "Apple Intelligence is still getting ready.";

/// Without the helper there is nothing to start, not even the login shell
/// that `Tools` asks for its `PATH`.
pub(super) fn missing(w: &Writers) -> Option<String> {
    (!w.helper.is_file()).then(|| NOT_SUPPORTED.into())
}

/// Why the model can't be used; `None` when it can.
pub(super) async fn problem(w: &Writers) -> Option<String> {
    if let Some(why) = missing(w) {
        return Some(why);
    }
    let helper = w.helper.to_string_lossy();
    problem_in(w.tools.run(&helper, &["check"], &w.empty_dir_or_root(), b"", CHECK_LIMIT).await)
}

/// What the helper's `check` came to, as `problem` gives it.
pub(super) fn problem_in(out: Result<Vec<u8>, RunError>) -> Option<String> {
    let out = match out {
        Ok(out) => out,
        Err(RunError::TimedOut) => return Some(NOT_READY.into()),
        // An older macOS can't load the framework: the helper doesn't start.
        Err(_) => return Some(NOT_SUPPORTED.into()),
    };
    let Ok(v) = serde_json::from_slice::<Value>(&out) else { return Some(NOT_SUPPORTED.into()) };
    if v.get("available").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    Some(v.get("problem").and_then(Value::as_str).map(clean_text).unwrap_or_else(|| NOT_SUPPORTED.into()))
}

impl Writers {
    /// The helper doesn't need a folder of its own; any existing one will do.
    fn empty_dir_or_root(&self) -> std::path::PathBuf {
        if self.empty_dir.is_dir() { self.empty_dir.clone() } else { "/".into() }
    }

    pub(super) async fn apple(&self, part: Part, instructions: &str, material: &str) -> Result<Written, WriteError> {
        if part == Part::Done {
            return Err(WriteError::Failed("Apple's model doesn't write the progress".into()));
        }
        // Too long for the model: once more with half.
        let first = cut(material, APPLE_CHARS);
        match self.ask(instructions, &first).await {
            Err(WriteError::TooLong) => {
                let half = cut(material, APPLE_CHARS / 2);
                // The same input again would only fail the same way.
                if half == first { Err(WriteError::TooLong) } else { self.ask(instructions, &half).await }
            }
            r => r,
        }
    }

    async fn ask(&self, instructions: &str, input: &str) -> Result<Written, WriteError> {
        if let Some(why) = missing(self) {
            return Err(WriteError::Unavailable(why));
        }
        let helper = self.helper.to_string_lossy();
        let out = self.tools.run(&helper, &["about", instructions], &self.empty_dir_or_root(), input.as_bytes(), APPLE_LIMIT).await;
        let stdout = match out {
            Ok(o) => o,
            Err(RunError::NotFound | RunError::Io(_)) => return Err(WriteError::Unavailable(NOT_SUPPORTED.into())),
            Err(RunError::TimedOut) => return Err(WriteError::Failed("Apple's model took too long".into())),
            Err(RunError::Failed { code, .. }) => {
                return Err(WriteError::Failed(match code {
                    Some(c) => format!("the Apple helper stopped with exit code {c}"),
                    None => "the Apple helper was stopped".into(),
                }))
            }
        };
        let unreadable = || WriteError::Failed("the Apple helper's answer was unreadable".into());
        let v: Value = serde_json::from_slice(&stdout).map_err(|_| unreadable())?;
        match v.get("error").and_then(Value::as_str) {
            Some("too_long") => return Err(WriteError::TooLong),
            // Its message may quote the material: not passed on. The helper
            // also says this when the model can't be used (any more).
            Some(_) => {
                return Err(match problem(self).await {
                    Some(why) => WriteError::Unavailable(why),
                    None => WriteError::Failed("Apple's model couldn't write it".into()),
                })
            }
            None => {}
        }
        written(Part::About, &v).ok_or_else(unreadable)
    }
}
