//! Stands in for the updater: a test writes into the state folder what there
//! is to find and how the download ends.

use cthux_app_lib::update::{Answer, Available, Source};
use serde::Deserialize;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct FileSource {
    home: PathBuf,
    /// The version the last check found.
    found: Arc<Mutex<Option<String>>>,
}

impl FileSource {
    pub fn new(home: PathBuf) -> FileSource {
        FileSource { home, found: Default::default() }
    }
}

/// `update.json`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Said {
    Error { error: String },
    Found { version: String, notes: String },
}

impl Source for FileSource {
    fn check(&self) -> Answer<Option<Available>> {
        let (file, found) = (self.home.join("update.json"), self.found.clone());
        let keep = move |available: Option<Available>| {
            *found.lock().unwrap_or_else(|e| e.into_inner()) = available.as_ref().map(|a| a.version.clone());
            available
        };
        Box::pin(async move {
            let text = match std::fs::read_to_string(file) {
                Ok(text) => text,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(keep(None)),
                Err(e) => return Err(format!("update.json: {e}")),
            };
            match serde_json::from_str(&text).map_err(|e| format!("update.json: {e}"))? {
                Said::Error { error } => Err(error),
                Said::Found { version, notes } => Ok(keep(Some(Available { version, notes }))),
            }
        })
    }

    fn load(&self, version: &str, progress: Box<dyn Fn(Option<u8>) + Send + Sync>) -> Answer<Vec<u8>> {
        let go = self.home.join("update-go");
        let offered = self.found.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(version);
        Box::pin(async move {
            if !offered {
                return Err("That version isn't offered any more.".to_string());
            }
            progress(Some(40));
            loop {
                match std::fs::read_to_string(&go) {
                    Ok(how) if how.trim() == "fail" => return Err("The download broke off.".to_string()),
                    Ok(_) => return Ok(vec![]),
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                }
            }
        })
    }

    fn install(&self, _: Vec<u8>) -> Answer<()> {
        Box::pin(async { Ok(()) })
    }

    fn restart(&self) {
        if let Err(e) = std::fs::write(self.home.join("update-restarted"), "") {
            eprintln!("cthux-test-bridge: update-restarted: {e}");
        }
    }
}
