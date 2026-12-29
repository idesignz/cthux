//! Telling builds apart: rlyehd reports a hash of its executable, and the
//! app compares it with the rlyehd it would start; rlyehd names its copy of
//! the holder binary by its hash.

use sha2::{Digest, Sha256};

/// The first 16 hex digits of `bytes`' SHA-256.
pub fn build_id(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// `build_id` of the file at `path`.
pub fn file_build_id(path: &std::path::Path) -> std::io::Result<String> {
    std::fs::read(path).map(|b| build_id(&b))
}
