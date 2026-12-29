//! Socket side: clients, fan-out of PTY output, and the exit broadcast.
//!
//! Locking: `State` sits behind a std `Mutex` shared by the PTY reader thread
//! and the async tasks. It is only ever held briefly and never across an
//! `.await`. Queues are unbounded channels with a byte budget (`QUEUE_CAP`)
//! that every queued frame counts against, so the PTY reader never blocks on
//! a client and a client that never reads costs at most the budget.

use crate::pty;
use crate::ring::Ring;
use cthux_proto::*;
use portable_pty::{MasterPty, PtySize};
use std::collections::HashMap;
use std::os::unix::io::RawFd;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

/// Most bytes a client may have queued, every frame counted (Replay too);
/// over it, the client is disconnected.
pub const QUEUE_CAP: usize = 8 * 1024 * 1024;
/// Largest ring: a full replay must leave room for live output in the queue.
pub const MAX_RING_BYTES: usize = QUEUE_CAP / 2;

struct Client {
    /// Receives Output (set by `Attach` or `Watch`). Others only get Hello
    /// and Exited.
    attached: bool,
    tx: mpsc::UnboundedSender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
    tasks: Vec<AbortHandle>,
    writer: Option<JoinHandle<()>>,
}

impl Client {
    fn send(&self, kind: FrameKind, payload: Vec<u8>) -> bool {
        let mut bytes = Vec::with_capacity(5 + payload.len());
        encode(&Frame { kind, payload }, &mut bytes);
        self.send_encoded(bytes)
    }

    /// Queues an encoded frame; false if that would put the client over
    /// `QUEUE_CAP` (the caller then disconnects it) or the client is gone.
    fn send_encoded(&self, bytes: Vec<u8>) -> bool {
        let n = bytes.len();
        if self.queued.fetch_add(n, Ordering::Relaxed) + n > QUEUE_CAP {
            return false;
        }
        self.tx.send(bytes).is_ok()
    }

    fn kill(self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

struct State {
    ring: Ring,
    clients: HashMap<u64, Client>,
    next_id: u64,
    exited: Option<i32>,
}

pub struct Shared {
    state: Mutex<State>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    master_fd: RawFd,
    child_pid: i32,
    input: mpsc::Sender<Vec<u8>>,
}

impl Shared {
    pub fn new(
        ring_bytes: usize,
        master: Box<dyn MasterPty + Send>,
        master_fd: RawFd,
        child_pid: i32,
        input: mpsc::Sender<Vec<u8>>,
    ) -> Shared {
        Shared {
            state: Mutex::new(State {
                ring: Ring::new(ring_bytes),
                clients: HashMap::new(),
                next_id: 0,
                exited: None,
            }),
            master: Mutex::new(master),
            master_fd,
            child_pid,
            input,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Called by the PTY reader thread for every chunk the child writes.
    pub fn on_output(&self, data: &[u8]) {
        let mut bytes = Vec::with_capacity(5 + data.len());
        encode(&Frame { kind: FrameKind::Output, payload: data.to_vec() }, &mut bytes);
        let dropped = {
            let mut st = self.state();
            st.ring.push(data);
            let over: Vec<u64> = st
                .clients
                .iter()
                .filter(|(_, c)| c.attached && !c.send_encoded(bytes.clone()))
                .map(|(id, _)| *id)
                .collect();
            over.into_iter().filter_map(|id| st.clients.remove(&id)).collect::<Vec<_>>()
        };
        dropped.into_iter().for_each(Client::kill);
    }

    /// Marks the child gone and queues `Exited` for every client. Returns
    /// their writers, which finish once their queues are flushed.
    pub fn finish(&self, code: i32) -> Vec<JoinHandle<()>> {
        let mut st = self.state();
        st.exited = Some(code);
        let mut writers = vec![];
        for (_, mut c) in st.clients.drain() {
            if c.send(FrameKind::Exited, exited_payload(code)) {
                writers.extend(c.writer.take());
            } else {
                c.kill();
            }
        }
        writers
    }

    fn register(&self, tx: mpsc::UnboundedSender<Vec<u8>>, queued: Arc<AtomicUsize>) -> u64 {
        let mut st = self.state();
        let id = st.next_id;
        st.next_id += 1;
        let c = Client { attached: false, tx, queued, tasks: vec![], writer: None };
        if let Some(code) = st.exited {
            c.send(FrameKind::Exited, exited_payload(code));
        }
        st.clients.insert(id, c);
        id
    }

    fn set_tasks(&self, id: u64, writer: JoinHandle<()>, reader: AbortHandle) {
        let mut st = self.state();
        match st.clients.get_mut(&id) {
            Some(c) => {
                c.tasks = vec![writer.abort_handle(), reader];
                c.writer = Some(writer);
            }
            None => {
                writer.abort();
                reader.abort();
            }
        }
    }

    fn remove(&self, id: u64) {
        let c = self.state().clients.remove(&id);
        if let Some(c) = c {
            c.kill();
        }
    }

    /// Sends `Error(msg)` and disconnects once it is flushed.
    fn close_with_error(&self, id: u64, msg: String) {
        // Dropping the client drops its sender: the writer flushes, then ends.
        if let Some(c) = self.state().clients.remove(&id) {
            c.send(FrameKind::Error, msg.into_bytes());
        }
    }

    fn reply(&self, id: u64, kind: FrameKind, payload: Vec<u8>) {
        let mut st = self.state();
        let over = st.clients.get(&id).is_some_and(|c| !c.send(kind, payload));
        let c = if over { st.clients.remove(&id) } else { None };
        drop(st);
        if let Some(c) = c {
            c.kill();
        }
    }

    fn resize(&self, s: Size) {
        let master = self.master.lock().unwrap_or_else(|e| e.into_inner());
        let _ = master.resize(PtySize { rows: s.rows, cols: s.cols, pixel_width: 0, pixel_height: 0 });
    }

    /// Starts streaming to `id`: Replay, then every Output. A client that is
    /// already streaming is left alone. False if the client was dropped for
    /// overflowing its queue.
    fn subscribe(&self, id: u64) -> bool {
        let dropped = {
            let mut guard = self.state();
            let st = &mut *guard;
            let ok = match st.clients.get_mut(&id) {
                Some(c) if c.attached => true,
                Some(c) => {
                    // Snapshot and subscribe under one lock: no byte is lost
                    // or doubled.
                    c.attached = c.send(FrameKind::Replay, st.ring.snapshot());
                    c.attached
                }
                None => true,
            };
            if ok {
                None
            } else {
                st.clients.remove(&id)
            }
        };
        match dropped {
            Some(c) => {
                c.kill();
                false
            }
            None => true,
        }
    }

    fn attach(&self, id: u64, size: Size) {
        self.resize(size);
        if !self.subscribe(id) {
            return;
        }
        // Always, even if the size did not change, so TUIs redraw.
        pty::sigwinch(self.master_fd, self.child_pid);
    }

    async fn handle(&self, id: u64, f: Frame) -> Result<(), ProtoError> {
        match f.kind {
            // Always the holder's own version, whatever the client speaks;
            // the client adapts.
            FrameKind::Hello => self.reply(id, FrameKind::Hello, hello_payload()),
            FrameKind::Attach => self.attach(id, parse_size(&f.payload)?),
            FrameKind::Watch => {
                self.subscribe(id);
            }
            FrameKind::Resize => self.resize(parse_size(&f.payload)?),
            FrameKind::Input => {
                // Waits while the child is not reading: backpressure on this
                // client only. Fails only once the writer thread is gone.
                let _ = self.input.send(f.payload).await;
            }
            // Holder-to-client kinds: nothing to do.
            FrameKind::Replay | FrameKind::Output | FrameKind::Exited | FrameKind::Error => {}
        }
        Ok(())
    }

    fn spawn_client(self: &Arc<Self>, stream: UnixStream) {
        let (rd, wr) = stream.into_split();
        let (tx, rx) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let id = self.register(tx, queued.clone());
        let writer = tokio::spawn(write_loop(wr, rx, queued));
        let reader = tokio::spawn(read_loop(id, rd, self.clone())).abort_handle();
        self.set_tasks(id, writer, reader);
    }
}

pub async fn serve(listener: UnixListener, shared: Arc<Shared>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => shared.spawn_client(stream),
            // E.g. out of fds: back off instead of spinning.
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn write_loop(mut wr: OwnedWriteHalf, mut rx: mpsc::UnboundedReceiver<Vec<u8>>, queued: Arc<AtomicUsize>) {
    while let Some(bytes) = rx.recv().await {
        if wr.write_all(&bytes).await.is_err() {
            return;
        }
        queued.fetch_sub(bytes.len(), Ordering::Relaxed);
    }
}

async fn read_loop(id: u64, mut rd: OwnedReadHalf, shared: Arc<Shared>) {
    let mut dec = FrameDecoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match rd.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        dec.push(&buf[..n]);
        loop {
            let res = match dec.next_frame() {
                Ok(Some(f)) => shared.handle(id, f).await,
                Ok(None) => break,
                Err(e) => Err(e),
            };
            if let Err(e) = res {
                return shared.close_with_error(id, e.to_string());
            }
        }
    }
    shared.remove(id);
}
