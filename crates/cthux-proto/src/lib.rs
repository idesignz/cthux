pub mod build;
pub mod control;
pub mod frame;
mod dialogs;
mod issues;
pub mod names;
pub mod paths;

pub use build::*;
pub use control::*;
pub use dialogs::*;
pub use frame::*;
pub use issues::*;
pub use names::*;
pub use paths::*;

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("frame too large: {0} bytes")]
    FrameTooLarge(usize),
    #[error("unknown frame kind {0}")]
    UnknownKind(u8),
    #[error("bad payload: {0}")]
    BadPayload(&'static str),
    #[error("invalid name: {0}")]
    InvalidName(String),
    #[error("socket path too long ({0} > {1}): {2}")]
    SocketPathTooLong(usize, usize, String),
}
