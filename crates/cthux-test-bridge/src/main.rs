//! `cthux-test-bridge`: the app's commands over a WebSocket, for the
//! handbook's tests. It runs what the app's window runs, on Tauri's mock
//! runtime, for one page at a time.
//!
//! - page → bridge: text `{"id":1,"cmd":"list_sessions","args":{}}`
//! - bridge → page: text `{"id":1,"ok":…}` or `{"id":1,"error":…}`
//! - a channel's message: text `{"channel":7,"index":0,"message":…}`; one of
//!   bytes: binary, channel and index as u32 LE, then the bytes
//!
//! It prints `{"port":N}` when it is ready, and ends everything it started
//! when its stdin closes, on SIGTERM, SIGINT and SIGHUP.

mod end;
mod home;
mod update;

use cthux_app_lib::rlyeh_client::RlyehClient;
use cthux_app_lib::update::Updates;
use cthux_app_lib::{page_gone, with_commands};
use cthux_proto::Layout;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeError, InvokeResponse, InvokeResponseBody};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{AppHandle, WebviewWindow, WebviewWindowBuilder};
use tokio::net::{TcpListener, TcpStream};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;

type Outbox = mpsc::UnboundedSender<Message>;
/// Where each page's channel messages go, by the label of its webview.
type Pages = Arc<Mutex<HashMap<String, Outbox>>>;

/// These reach outside the test. The page's stand-in for Tauri answers them.
const OUTSIDE: [&str; 3] = ["open_link", "open_apple_intelligence", "clipboard_write"];

#[derive(Deserialize)]
struct Call {
    id: u64,
    cmd: String,
    #[serde(default)]
    args: Value,
}

fn main() {
    let start = || {
        home::check_variables(std::env::vars_os().map(|(k, _)| k))?;
        let token = std::env::var("CTHUX_BRIDGE_TOKEN").unwrap_or_default();
        if token.is_empty() {
            return Err("CTHUX_BRIDGE_TOKEN is missing".to_string());
        }
        Ok((home::claim(std::env::var_os("CTHUX_HOME").as_deref())?, token))
    };
    let (home, token) = start().unwrap_or_else(|e| {
        eprintln!("cthux-test-bridge: {e}");
        std::process::exit(2);
    });
    let layout = Layout { home };
    let program = |name: &str| std::env::var_os(name);
    // Without them, the service makes its copies.
    if let Err(e) = home::link_programs(&layout, program("CTHUX_HOLDER_BIN").as_deref(), program("CTHUX_HOOK_BIN").as_deref()) {
        eprintln!("cthux-test-bridge: link the programs: {e}");
    }
    // Not the crate's version, so that pictures stay the same.
    let updates = Updates::new("0.1.0");
    updates.start(Arc::new(update::FileSource::new(layout.home.clone())));
    let client = Arc::new(RlyehClient::new(layout));
    let pages = Pages::default();
    let to = pages.clone();
    let app = with_commands(mock_builder(), client.clone(), updates)
        .channel_interceptor(move |webview, channel, index, body| {
            if let Some(page) = to.lock().unwrap().get(webview.label()) {
                let _ = page.send(channel_message(channel.0, index, body));
            }
            true
        })
        .build(mock_context(noop_assets()))
        .expect("build the app");
    let handle = app.handle().clone();
    tauri::async_runtime::block_on(async {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("listen");
        println!("{}", json!({"port": listener.local_addr().expect("address").port()}));
        tokio::select! {
            _ = serve(listener, &handle, &pages, token) => {}
            _ = stopped() => {}
        }
        page_gone(&handle);
        end::everything(&client).await;
    });
    // Without the app's own end: a command still under way would start the
    // service again.
    std::process::exit(0);
}

async fn stopped() {
    let (tx, closed) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut vec![]);
        let _ = tx.send(());
    });
    let on = |kind| signal(kind).expect("a signal handler");
    let mut term = on(SignalKind::terminate());
    // Ctrl-C in the terminal of the tests, and closing it, come here directly.
    let mut int = on(SignalKind::interrupt());
    let mut hup = on(SignalKind::hangup());
    tokio::select! {
        _ = closed => {}
        _ = term.recv() => {}
        _ = int.recv() => {}
        _ = hup.recv() => {}
    }
}

fn channel_message(channel: u32, index: usize, body: &InvokeResponseBody) -> Message {
    match body {
        InvokeResponseBody::Json(j) => Message::text(format!(r#"{{"channel":{channel},"index":{index},"message":{j}}}"#)),
        InvokeResponseBody::Raw(bytes) => {
            let index = u32::try_from(index).expect("fewer messages");
            Message::binary([&channel.to_le_bytes()[..], &index.to_le_bytes(), bytes].concat())
        }
    }
}

async fn serve(listener: TcpListener, app: &AppHandle<MockRuntime>, pages: &Pages, token: String) {
    let query = format!("token={token}");
    let mut current: Option<tauri::async_runtime::JoinHandle<()>> = None;
    for n in 0u64.. {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let check = |req: &Request, res: Response| match req.uri().query() {
            Some(q) if q == query => Ok(res),
            _ => {
                let mut no = ErrorResponse::new(None);
                *no.status_mut() = StatusCode::UNAUTHORIZED;
                Err(no)
            }
        };
        let Ok(Ok(ws)) = tokio::time::timeout(std::time::Duration::from_secs(5), accept_hdr_async(stream, check)).await else {
            continue;
        };
        if let Some(old) = current.take() {
            old.abort();
        }
        pages.lock().unwrap().clear();
        page_gone(app);
        let label = format!("page-{n}");
        let webview = WebviewWindowBuilder::new(app, &label, Default::default()).build().expect("a webview");
        let (tx, rx) = mpsc::unbounded_channel();
        pages.lock().unwrap().insert(label, tx.clone());
        let app = app.clone();
        current = Some(tauri::async_runtime::spawn(async move {
            page(ws, webview, tx, rx).await;
            page_gone(&app);
        }));
    }
}

async fn page(
    ws: tokio_tungstenite::WebSocketStream<TcpStream>,
    webview: WebviewWindow<MockRuntime>,
    tx: Outbox,
    mut rx: mpsc::UnboundedReceiver<Message>,
) {
    let (mut write, mut read) = ws.split();
    loop {
        tokio::select! {
            Some(m) = rx.recv() => {
                if write.send(m).await.is_err() {
                    return;
                }
            }
            m = read.next() => match m {
                Some(Ok(Message::Text(t))) => match serde_json::from_str::<Call>(&t) {
                    Ok(call) => run(&webview, call, tx.clone()),
                    Err(e) => eprintln!("cthux-test-bridge: {e}: {t}"),
                },
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

/// Starts the command. Called in the order the page sent them, as in the
/// app: the terminal commands run right here, so keys never reorder.
fn run(webview: &WebviewWindow<MockRuntime>, call: Call, tx: Outbox) {
    let id = call.id;
    if OUTSIDE.contains(&call.cmd.as_str()) || call.cmd.starts_with("plugin:") {
        let _ = tx.send(Message::text(json!({"id": id, "error": format!("{}: not in a test", call.cmd)}).to_string()));
        return;
    }
    let request = InvokeRequest {
        cmd: call.cmd,
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().expect("a URL"),
        body: InvokeBody::Json(call.args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    let respond = move |_, _, response, _, _| {
        let answer = match response {
            InvokeResponse::Ok(InvokeResponseBody::Json(j)) => format!(r#"{{"id":{id},"ok":{j}}}"#),
            InvokeResponse::Ok(InvokeResponseBody::Raw(_)) => json!({"id": id, "error": "bytes outside a channel"}).to_string(),
            InvokeResponse::Err(InvokeError(e)) => json!({"id": id, "error": e}).to_string(),
        };
        let _ = tx.send(Message::text(answer));
    };
    webview.as_ref().clone().on_message(request, Box::new(respond));
}
