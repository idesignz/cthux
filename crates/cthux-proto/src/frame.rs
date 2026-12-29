use crate::ProtoError;

pub const HOLDER_PROTO_VERSION: u16 = 2;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Hello = 1,
    Attach = 2,
    Input = 3,
    Resize = 4,
    Replay = 5,
    Output = 6,
    Exited = 7,
    Error = 8,
    /// Client to holder, empty payload: stream like `Attach`, without a
    /// resize or a redraw signal.
    Watch = 9,
}

impl FrameKind {
    pub fn from_u8(b: u8) -> Result<Self, ProtoError> {
        Ok(match b {
            1 => Self::Hello,
            2 => Self::Attach,
            3 => Self::Input,
            4 => Self::Resize,
            5 => Self::Replay,
            6 => Self::Output,
            7 => Self::Exited,
            8 => Self::Error,
            9 => Self::Watch,
            n => return Err(ProtoError::UnknownKind(n)),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: FrameKind,
    pub payload: Vec<u8>,
}

pub fn encode(frame: &Frame, out: &mut Vec<u8>) {
    out.push(frame.kind as u8);
    out.extend_from_slice(&(frame.payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&frame.payload);
}

#[derive(Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    /// Start of the unread bytes; the buffer is compacted lazily.
    off: usize,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// The next complete frame, if any. Frames of unknown kind are consumed
    /// and skipped: the protocol is additive-only, so peers ignore kinds they
    /// do not know.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, ProtoError> {
        loop {
            let rest = &self.buf[self.off..];
            if rest.len() < 5 {
                self.compact();
                return Ok(None);
            }
            let len = u32::from_be_bytes([rest[1], rest[2], rest[3], rest[4]]) as usize;
            if len > MAX_FRAME {
                return Err(ProtoError::FrameTooLarge(len));
            }
            if rest.len() < 5 + len {
                self.compact();
                return Ok(None);
            }
            let kind = FrameKind::from_u8(rest[0]);
            let payload = rest[5..5 + len].to_vec();
            self.off += 5 + len;
            if self.off * 2 > self.buf.len() {
                self.compact();
            }
            if let Ok(kind) = kind {
                return Ok(Some(Frame { kind, payload }));
            }
        }
    }

    fn compact(&mut self) {
        if self.off > 0 {
            self.buf.drain(..self.off);
            self.off = 0;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

pub fn size_payload(s: Size) -> Vec<u8> {
    let mut v = s.cols.to_be_bytes().to_vec();
    v.extend_from_slice(&s.rows.to_be_bytes());
    v
}

pub fn parse_size(p: &[u8]) -> Result<Size, ProtoError> {
    if p.len() != 4 {
        return Err(ProtoError::BadPayload("size"));
    }
    Ok(Size {
        cols: u16::from_be_bytes([p[0], p[1]]),
        rows: u16::from_be_bytes([p[2], p[3]]),
    })
}

pub fn hello_payload() -> Vec<u8> {
    HOLDER_PROTO_VERSION.to_be_bytes().to_vec()
}

pub fn parse_hello(p: &[u8]) -> Result<u16, ProtoError> {
    if p.len() != 2 {
        return Err(ProtoError::BadPayload("hello"));
    }
    Ok(u16::from_be_bytes([p[0], p[1]]))
}

pub fn exited_payload(code: i32) -> Vec<u8> {
    code.to_be_bytes().to_vec()
}

pub fn parse_exited(p: &[u8]) -> Result<i32, ProtoError> {
    let a: [u8; 4] = p.try_into().map_err(|_| ProtoError::BadPayload("exited"))?;
    Ok(i32::from_be_bytes(a))
}
