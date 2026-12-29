//! Terminal bytes, straight between the webview and a session's holder
//! socket (no hop through rlyehd on the typing path).
//!
//! Each attachment is two holder connections:
//! - output: `Hello` + `Attach{cols,rows}`, then `Replay` and streamed
//!   `Output`, which go to the webview as raw byte messages. The replay's
//!   bytes always end a message, and a `Chunk::ReplayEnd` follows them, so
//!   the page knows which bytes are the replay (it must not answer the
//!   terminal queries in it again: the program asked them long ago);
//! - control: `Hello`, then Input and Resize, queued to one writer task so
//!   they reach the holder in the order they were sent. It never attaches,
//!   so the holder never sends it output and never drops it for lagging:
//!   typing and Ctrl-C keep working while the output stream is paused, or
//!   after the holder dropped it.
//!
//! Flow control: the webview acknowledges the bytes it has parsed
//! (`ack`). Above `high` unacknowledged bytes the reader stops reading the
//! holder socket until acks bring it down to `low`; the holder then holds the
//! backlog (and drops this client past its own budget, which ends the stream
//! as `Disconnected` and makes the page re-attach for a fresh replay).
//! When the stream ends, the receiver gets one `Chunk::End` saying why.
//!
//! Detach stops the output stream at once, but lets the control writer send
//! what is still queued (keys typed while a re-attach was in flight) before
//! it closes the connection, for at most `FLUSH_LIMIT`.

use cthux_proto::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::sync::{mpsc, Notify};
use tokio::task::AbortHandle;

/// Largest Input frame payload; longer input is split.
pub const MAX_INPUT_FRAME: usize = 64 * 1024;
const READ_CHUNK: usize = 64 * 1024;
/// Default watermarks on unacknowledged bytes per attachment.
pub const HIGH_WATER: usize = 1024 * 1024;
pub const LOW_WATER: usize = 256 * 1024;
/// How long a detached attachment's writer may take to send queued input
/// (a holder whose program doesn't read stdin can stall it).
pub const FLUSH_LIMIT: Duration = Duration::from_secs(5);

/// What an attachment delivers: terminal bytes (the replay, one
/// `ReplayEnd`, then live output), then one end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    Bytes(Vec<u8>),
    /// Every byte before this was the replay.
    ReplayEnd,
    End(StreamEnd),
}

/// `Chunk::ReplayEnd` as the page gets it.
pub const REPLAY_END_JSON: &str = r#"{"replay":"end"}"#;

/// Why a stream ended; sent to the page as JSON (`{"end":"exited","code":0}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum StreamEnd {
    /// The session's program exited: the session is over.
    Exited { code: i32 },
    /// The holder sent an Error frame and closed the connection.
    Error { message: String },
    /// EOF, a read error or a bad frame (e.g. the holder dropped this client
    /// for going over its budget): re-attach if the session still exists.
    Disconnected,
}

/// Unacknowledged bytes of one attachment.
#[derive(Default)]
struct Flow {
    unacked: AtomicUsize,
    acked: Notify,
}

struct Attachment {
    /// To the control connection's writer; dropping it lets the writer
    /// finish the queue and exit.
    tx: mpsc::UnboundedSender<Vec<u8>>,
    flow: Arc<Flow>,
    /// The control connection's writer.
    writer: AbortHandle,
    /// The output reader and the control connection's drain.
    streams: [AbortHandle; 2],
    rt: tokio::runtime::Handle,
}

impl Attachment {
    /// Stops the output at once; queued input still goes out (bounded by
    /// `FLUSH_LIMIT`), then the writer closes the control connection.
    fn close(self) {
        self.streams.iter().for_each(AbortHandle::abort);
        let writer = self.writer;
        drop(self.tx);
        self.rt.spawn(async move {
            tokio::time::sleep(FLUSH_LIMIT).await;
            writer.abort();
        });
    }
}

pub struct Bridge {
    next: AtomicU64,
    conns: Mutex<HashMap<u64, Attachment>>,
    high: usize,
    low: usize,
}

impl Default for Bridge {
    fn default() -> Self {
        Bridge::with_watermarks(HIGH_WATER, LOW_WATER)
    }
}

/// The holder's `--id` rule (alphanumeric, `-`, `_`): an id can never name a
/// path outside `run/`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn frame(kind: FrameKind, payload: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + payload.len());
    encode(&Frame { kind, payload }, &mut out);
    out
}

/// Input frames for `data`, at most `MAX_INPUT_FRAME` payload bytes each.
pub fn input_frames(data: &[u8]) -> Vec<Vec<u8>> {
    data.chunks(MAX_INPUT_FRAME).map(|c| frame(FrameKind::Input, c.to_vec())).collect()
}

impl Bridge {
    /// A bridge that pauses a stream above `high` unacknowledged bytes and
    /// resumes it at `low` or below.
    pub fn with_watermarks(high: usize, low: usize) -> Bridge {
        Bridge { next: AtomicU64::new(0), conns: Mutex::new(HashMap::new()), high, low: low.min(high) }
    }

    /// Connects to the holder at `sock` and starts streaming its terminal
    /// bytes to `on_chunk`, ending with one `Chunk::End` (false from
    /// `on_chunk` stops the stream silently). Returns the handle for
    /// `input`, `resize`, `ack` and `detach`. Must run inside a tokio runtime.
    pub async fn attach(
        &self,
        sock: &Path,
        size: Size,
        on_chunk: impl FnMut(Chunk) -> bool + Send + 'static,
    ) -> Result<u64, String> {
        let connect = || async {
            UnixStream::connect(sock).await.map_err(|e| format!("connect {}: {e}", sock.display()))
        };
        let (ctl_rd, ctl_wr) = connect().await?.into_split();
        let (out_rd, mut out_wr) = connect().await?.into_split();
        let mut hello = frame(FrameKind::Hello, hello_payload());
        hello.extend(frame(FrameKind::Attach, size_payload(size)));
        out_wr.write_all(&hello).await.map_err(|e| format!("attach: {e}"))?;

        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(frame(FrameKind::Hello, hello_payload()));
        let flow = Arc::new(Flow::default());
        let writer = tokio::spawn(write_loop(ctl_wr, rx)).abort_handle();
        let drain = tokio::spawn(drain(ctl_rd)).abort_handle();
        let reader =
            tokio::spawn(read_loop(out_rd, out_wr, flow.clone(), (self.high, self.low), on_chunk)).abort_handle();
        let handle = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let rt = tokio::runtime::Handle::current();
        self.conns().insert(handle, Attachment { tx, flow, writer, streams: [drain, reader], rt });
        Ok(handle)
    }

    /// The page has parsed `bytes` more of this attachment's output.
    pub fn ack(&self, handle: u64, bytes: usize) -> Result<(), String> {
        let conns = self.conns();
        let a = conns.get(&handle).ok_or_else(|| format!("no terminal {handle}"))?;
        let mut cur = a.flow.unacked.load(Ordering::Acquire);
        let now = loop {
            let next = cur.saturating_sub(bytes);
            match a.flow.unacked.compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break next,
                Err(actual) => cur = actual,
            }
        };
        if now <= self.low {
            // Stores a permit if the reader isn't waiting yet: no lost wakeup.
            a.flow.acked.notify_one();
        }
        Ok(())
    }

    /// Queues `data` as Input. Never blocks.
    pub fn input(&self, handle: u64, data: &[u8]) -> Result<(), String> {
        let conns = self.conns();
        let a = conns.get(&handle).ok_or_else(|| format!("no terminal {handle}"))?;
        for f in input_frames(data) {
            a.tx.send(f).map_err(|_| "terminal connection closed".to_string())?;
        }
        Ok(())
    }

    pub fn resize(&self, handle: u64, size: Size) -> Result<(), String> {
        let conns = self.conns();
        let a = conns.get(&handle).ok_or_else(|| format!("no terminal {handle}"))?;
        a.tx.send(frame(FrameKind::Resize, size_payload(size))).map_err(|_| "terminal connection closed".to_string())
    }

    /// Ends the attachment: no more output; input already queued is still
    /// sent. The handle is unknown from here on.
    pub fn detach(&self, handle: u64) {
        let a = self.conns().remove(&handle);
        if let Some(a) = a {
            a.close();
        }
    }

    /// Detaches every attachment (the page that owned them is gone).
    pub fn detach_all(&self) {
        let all: Vec<Attachment> = self.conns().drain().map(|(_, a)| a).collect();
        all.into_iter().for_each(Attachment::close);
    }

    fn conns(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Attachment>> {
        self.conns.lock().unwrap_or_else(|e| e.into_inner())
    }
}

async fn write_loop(mut wr: OwnedWriteHalf, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    let mut buf = Vec::new();
    while let Some(first) = rx.recv().await {
        // Everything already queued goes out in one write.
        buf.clear();
        buf.extend_from_slice(&first);
        while let Ok(more) = rx.try_recv() {
            buf.extend_from_slice(&more);
        }
        if wr.write_all(&buf).await.is_err() {
            return;
        }
    }
}

/// The control connection only ever gets `Hello` and `Exited`: read and
/// drop them.
async fn drain(mut rd: OwnedReadHalf) {
    let mut buf = [0u8; 1024];
    while matches!(rd.read(&mut buf).await, Ok(n) if n > 0) {}
}

/// Holder → webview. All terminal bytes decoded from one socket read go out
/// as one message, except that the replay ends one (and `ReplayEnd`
/// follows it); above the high watermark the socket isn't read until acks
/// bring the backlog down to the low one.
/// `_wr` keeps the output connection's write side open: closing it would end
/// the holder's side of this client.
async fn read_loop(
    mut rd: OwnedReadHalf,
    _wr: OwnedWriteHalf,
    flow: Arc<Flow>,
    (high, low): (usize, usize),
    mut on_chunk: impl FnMut(Chunk) -> bool,
) {
    let mut dec = FrameDecoder::new();
    let mut chunk = vec![0u8; READ_CHUNK];
    let end = loop {
        if flow.unacked.load(Ordering::Acquire) > high {
            while flow.unacked.load(Ordering::Acquire) > low {
                flow.acked.notified().await;
            }
        }
        let n = match rd.read(&mut chunk).await {
            Ok(0) | Err(_) => break StreamEnd::Disconnected,
            Ok(n) => n,
        };
        dec.push(&chunk[..n]);
        let mut chunks = Vec::new();
        let mut out = Vec::new();
        let mut end = None;
        while end.is_none() {
            match dec.next_frame() {
                Ok(Some(f)) => match f.kind {
                    FrameKind::Output => out.extend_from_slice(&f.payload),
                    FrameKind::Replay => {
                        out.extend_from_slice(&f.payload);
                        if !out.is_empty() {
                            chunks.push(Chunk::Bytes(std::mem::take(&mut out)));
                        }
                        chunks.push(Chunk::ReplayEnd);
                    }
                    FrameKind::Exited => {
                        end = Some(match parse_exited(&f.payload) {
                            Ok(code) => StreamEnd::Exited { code },
                            Err(_) => StreamEnd::Disconnected,
                        })
                    }
                    FrameKind::Error => {
                        end = Some(StreamEnd::Error { message: String::from_utf8_lossy(&f.payload).into_owned() })
                    }
                    _ => {}
                },
                Ok(None) => break,
                Err(_) => end = Some(StreamEnd::Disconnected),
            }
        }
        if !out.is_empty() {
            chunks.push(Chunk::Bytes(out));
        }
        for c in chunks {
            if let Chunk::Bytes(b) = &c {
                flow.unacked.fetch_add(b.len(), Ordering::AcqRel);
            }
            if !on_chunk(c) {
                return;
            }
        }
        if let Some(e) = end {
            break e;
        }
    };
    on_chunk(Chunk::End(end));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_input_is_split_into_64k_frames() {
        let data = vec![b'x'; MAX_INPUT_FRAME * 2 + 10];
        let frames = input_frames(&data);
        let mut dec = FrameDecoder::new();
        frames.iter().for_each(|f| dec.push(f));
        let mut sizes = vec![];
        while let Some(f) = dec.next_frame().unwrap() {
            assert_eq!(f.kind, FrameKind::Input);
            sizes.push(f.payload.len());
        }
        assert_eq!(sizes, vec![MAX_INPUT_FRAME, MAX_INPUT_FRAME, 10]);
    }

    #[test]
    fn ids_cannot_leave_the_run_dir() {
        assert!(valid_id("ab12cd34"));
        assert!(!valid_id(""));
        assert!(!valid_id("../x"));
        assert!(!valid_id("a/b"));
    }
}
