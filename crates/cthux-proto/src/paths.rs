use crate::ProtoError;
use std::path::{Path, PathBuf};

pub const MAX_SOCKET_PATH: usize = 103;

#[derive(Debug, Clone)]
pub struct Layout {
    pub home: PathBuf,
}

impl Layout {
    /// `$CTHUX_HOME` or `~/.local/state/cthux`.
    pub fn from_env() -> Layout {
        if let Some(h) = std::env::var_os("CTHUX_HOME").filter(|h| !h.is_empty()) {
            return Layout { home: h.into() };
        }
        let base = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
        Layout { home: base.join(".local/state/cthux") }
    }
    pub fn run_dir(&self) -> PathBuf {
        self.home.join("run")
    }
    pub fn holder_socket(&self, id: &str) -> PathBuf {
        self.run_dir().join(format!("{id}.sock"))
    }
    pub fn holder_meta(&self, id: &str) -> PathBuf {
        self.run_dir().join(format!("{id}.json"))
    }
    pub fn holder_exit(&self, id: &str) -> PathBuf {
        self.run_dir().join(format!("{id}.exit.json"))
    }
    pub fn control_socket(&self) -> PathBuf {
        self.home.join("rlyehd.sock")
    }
    pub fn store_file(&self) -> PathBuf {
        self.home.join("store.json")
    }
    pub fn messages_file(&self) -> PathBuf {
        self.home.join("messages.json")
    }
    pub fn briefs_file(&self) -> PathBuf {
        self.home.join("briefs.json")
    }
    pub fn bin_dir(&self) -> PathBuf {
        self.home.join("bin")
    }
    pub fn session_dir(&self, id: &str) -> PathBuf {
        self.home.join("sessions").join(id)
    }
    /// Who decides for the session, as its Claude is told at its next start:
    /// a line for cthux, then the text.
    pub fn authority_file(&self, id: &str) -> PathBuf {
        self.session_dir(id).join("authority.txt")
    }
    pub fn scrollback_file(&self, id: &str) -> PathBuf {
        self.session_dir(id).join("scrollback")
    }
    pub fn restore_dump(&self, id: &str) -> PathBuf {
        self.session_dir(id).join("restore.bin")
    }
}

pub fn check_socket_path(p: &Path) -> Result<(), ProtoError> {
    let n = p.as_os_str().len();
    if n > MAX_SOCKET_PATH {
        return Err(ProtoError::SocketPathTooLong(n, MAX_SOCKET_PATH, p.display().to_string()));
    }
    Ok(())
}
