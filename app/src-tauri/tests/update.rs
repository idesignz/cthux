//! Updating with Tauri's updater plugin: a server on this Mac, a key made for
//! the test, and a bundle in a temporary folder.

use cthux_app_lib::update::{Available, Source};
use cthux_app_lib::update_plugin::PluginSource;
use minisign::KeyPair;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};

const NO_ANSWER: &str = "GitHub didn't answer.";
const NOT_OURS: &str = "The download isn't from cthux's makers, so it wasn't installed.";

/// Tauri writes the key and the signature files as base64.
fn base64(data: &str) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    data.as_bytes()
        .chunks(3)
        .flat_map(|c| {
            let n = (0..3).fold(0u32, |n, i| n << 8 | u32::from(*c.get(i).unwrap_or(&0)));
            (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

/// An archive as a release has it, with an app whose program says `new`.
fn archive() -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
    let mut header = tar::Header::new_gnu();
    header.set_size(3);
    header.set_mode(0o755);
    tar.append_data(&mut header, "cthux.app/Contents/MacOS/cthux-app", &b"new"[..]).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

fn sign(key: &KeyPair, data: &[u8], version: &str) -> String {
    let comment = format!("timestamp:1\tfile:cthux.app.tar.gz\tversion:{version}");
    base64(&minisign::sign(Some(&key.pk), &key.sk, data, Some(&comment), None).unwrap().into_string())
}

#[derive(Clone, Copy, PartialEq)]
enum Serves {
    All,
    /// The second half of the download comes 2 s after the first.
    Slowly,
    /// The connection closes halfway through the download.
    BreaksOff,
    Nothing404,
    /// Takes the request and never answers.
    Hangs,
}

struct Server {
    url: String,
    /// What `latest.json` says.
    feed: Arc<Mutex<String>>,
}

impl Server {
    fn start(serves: Serves, package: Vec<u8>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let feed = Arc::new(Mutex::new(String::new()));
        let theirs = feed.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (stream, package, feed) = (stream.unwrap(), package.clone(), theirs.clone());
                std::thread::spawn(move || answer(stream, serves, &package, &feed));
            }
        });
        Server { url, feed }
    }

    fn offer(&self, version: &str, signature: &str) {
        let platform = format!("darwin-{}", std::env::consts::ARCH);
        *self.feed.lock().unwrap() = serde_json::json!({
            "version": version,
            "notes": "- new",
            "platforms": { platform: { "signature": signature, "url": format!("{}/cthux.app.tar.gz", self.url) } },
        })
        .to_string();
    }
}

fn answer(mut stream: TcpStream, serves: Serves, package: &[u8], feed: &Mutex<String>) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let Some(Ok(request)) = lines.next() else { return };
    for line in lines {
        if line.map_or(true, |l| l.is_empty()) {
            break;
        }
    }
    if serves == Serves::Hangs {
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let download = request.contains("cthux.app.tar.gz");
    let body = if download { package.to_vec() } else { feed.lock().unwrap().clone().into_bytes() };
    let status = if serves == Serves::Nothing404 { "404 Not Found" } else { "200 OK" };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let (first, rest) = body.split_at(body.len() / 2);
    let _ = stream.write_all(first);
    if download && serves == Serves::BreaksOff {
        return;
    }
    if download && serves == Serves::Slowly {
        std::thread::sleep(Duration::from_secs(2));
    }
    let _ = stream.write_all(rest);
}

struct Mac {
    _app: tauri::App<MockRuntime>,
    folder: tempfile::TempDir,
    source: PluginSource<MockRuntime>,
}

impl Mac {
    /// cthux 0.1.0 in a temporary Applications folder, trusting `key` and
    /// asking the server at `url`.
    fn new(key: &KeyPair, url: &str) -> Mac {
        let folder = tempfile::tempdir().unwrap();
        let exe = program(&folder);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, "old").unwrap();

        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut updater = conf["plugins"]["updater"].clone();
        updater["pubkey"] = base64(&key.pk.to_box().unwrap().into_string()).into();
        let mut context = mock_context(noop_assets());
        context.config_mut().plugins.0.insert("updater".into(), updater);
        context.package_info_mut().version = "0.1.0".parse().unwrap();
        let app = mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap();

        let endpoint = format!("{url}/latest.json").parse().unwrap();
        let source = PluginSource::new(app.handle().clone(), Some(endpoint), Some(exe));
        Mac { _app: app, folder, source }
    }

    fn program(&self) -> String {
        std::fs::read_to_string(program(&self.folder)).unwrap()
    }

    async fn load(&self) -> Result<Vec<u8>, String> {
        self.source.load("0.2.0", Box::new(|_| {})).await
    }
}

fn program(folder: &tempfile::TempDir) -> PathBuf {
    folder.path().join("Applications/cthux.app/Contents/MacOS/cthux-app")
}

fn key() -> KeyPair {
    KeyPair::generate_unencrypted_keypair().unwrap()
}

fn new_version() -> Option<Available> {
    Some(Available { version: "0.2.0".into(), notes: "- new".into() })
}

/// A server offering 0.2.0, signed with `signer` as `signed_as`, to a Mac that
/// trusts `trusted`.
fn offered(serves: Serves, trusted: &KeyPair, signer: &KeyPair, signed_as: &str) -> (Server, Mac) {
    let package = archive();
    let signature = sign(signer, &package, signed_as);
    let server = Server::start(serves, package);
    server.offer("0.2.0", &signature);
    let mac = Mac::new(trusted, &server.url);
    (server, mac)
}

#[tokio::test]
async fn a_good_update_replaces_the_app() {
    let key = key();
    let (_server, mac) = offered(Serves::All, &key, &key, "0.2.0");
    assert_eq!(mac.source.check().await, Ok(new_version()));
    let percents = Arc::new(Mutex::new(Vec::new()));
    let seen = percents.clone();
    let package = mac.source.load("0.2.0", Box::new(move |p| seen.lock().unwrap().push(p))).await.unwrap();
    assert_eq!(percents.lock().unwrap().last(), Some(&Some(100)));
    assert_eq!(mac.program(), "old");
    mac.source.install(package).await.unwrap();
    assert_eq!(mac.program(), "new");
}

#[tokio::test]
async fn another_key_is_refused() {
    let (_server, mac) = offered(Serves::All, &key(), &key(), "0.2.0");
    assert_eq!(mac.source.check().await, Ok(new_version()));
    assert_eq!(mac.load().await, Err(NOT_OURS.to_string()));
    assert_eq!(mac.program(), "old");
}

#[tokio::test]
async fn an_old_package_under_a_new_number_is_refused() {
    let key = key();
    let (_server, mac) = offered(Serves::All, &key, &key, "0.0.9");
    assert_eq!(mac.source.check().await, Ok(new_version()));
    assert_eq!(mac.load().await, Err(NOT_OURS.to_string()));
    assert_eq!(mac.program(), "old");
}

#[tokio::test]
async fn nothing_newer() {
    let key = key();
    let (server, mac) = offered(Serves::All, &key, &key, "0.2.0");
    server.offer("0.1.0", &sign(&key, &archive(), "0.1.0"));
    assert_eq!(mac.source.check().await, Ok(None));
}

#[tokio::test]
async fn no_answer() {
    // Bound and dropped, so that nothing listens there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let mac = Mac::new(&key(), &format!("http://{closed}"));
    assert_eq!(mac.source.check().await, Err(NO_ANSWER.to_string()));

    let server = Server::start(Serves::Nothing404, vec![]);
    let mac = Mac::new(&key(), &server.url);
    assert_eq!(mac.source.check().await, Err(NO_ANSWER.to_string()));
}

#[tokio::test]
async fn a_check_that_hangs_is_given_up() {
    let server = Server::start(Serves::Hangs, vec![]);
    let mut mac = Mac::new(&key(), &server.url);
    mac.source = mac.source.check_limit(Duration::from_secs(1));
    let answer = tokio::time::timeout(Duration::from_secs(10), mac.source.check()).await.expect("given up");
    assert_eq!(answer, Err(NO_ANSWER.to_string()));
}

#[tokio::test]
async fn a_slow_download_has_no_time_limit() {
    let key = key();
    let (_server, mut mac) = offered(Serves::Slowly, &key, &key, "0.2.0");
    mac.source = mac.source.check_limit(Duration::from_secs(1));
    assert_eq!(mac.source.check().await, Ok(new_version()));
    let package = mac.load().await.unwrap();
    assert_eq!(package, archive());
}

#[tokio::test]
async fn a_download_that_breaks_off_says_so() {
    let key = key();
    let (_server, mac) = offered(Serves::BreaksOff, &key, &key, "0.2.0");
    assert_eq!(mac.source.check().await, Ok(new_version()));
    assert_eq!(mac.load().await, Err("The download broke off.".to_string()));
    assert_eq!(mac.program(), "old");
}

#[tokio::test]
async fn a_check_during_a_load_changes_nothing_about_it() {
    let key = key();
    let (server, mac) = offered(Serves::All, &key, &key, "0.2.0");
    mac.source.check().await.unwrap();
    let loading = mac.source.load("0.2.0", Box::new(|_| {}));
    server.offer("0.1.0", &sign(&key, &archive(), "0.1.0"));
    assert_eq!(mac.source.check().await, Ok(None));
    let package = loading.await.unwrap();
    mac.source.install(package).await.unwrap();
    assert_eq!(mac.program(), "new");
}

#[tokio::test]
async fn only_the_version_asked_for_is_loaded() {
    let key = key();
    let (server, mac) = offered(Serves::All, &key, &key, "0.2.0");
    assert_eq!(mac.source.check().await, Ok(new_version()));
    server.offer("0.3.0", &sign(&key, &archive(), "0.3.0"));
    mac.source.check().await.unwrap();
    assert_eq!(mac.load().await, Err("That version isn't offered any more.".to_string()));
    assert_eq!(mac.program(), "old");
}

#[tokio::test]
async fn a_program_outside_a_bundle_replaces_nothing() {
    let key = key();
    let (server, mac) = offered(Serves::All, &key, &key, "0.2.0");
    // The plugin would take the folder of such a program for the app.
    let folder = tempfile::tempdir().unwrap();
    let exe = folder.path().join("cthux-app");
    let other = folder.path().join("notes.txt");
    std::fs::write(&exe, "old").unwrap();
    std::fs::write(&other, "mine").unwrap();
    let endpoint = format!("{}/latest.json", server.url).parse().unwrap();
    let source = PluginSource::new(mac._app.handle().clone(), Some(endpoint), Some(exe.clone()));
    assert_eq!(source.check().await, Ok(new_version()));
    let loaded = source.load("0.2.0", Box::new(|_| {})).await;
    if let Ok(package) = loaded.clone() {
        let _ = source.install(package).await;
    }
    assert_eq!(std::fs::read_to_string(&other).unwrap_or_default(), "mine");
    assert_eq!(std::fs::read_to_string(&exe).unwrap_or_default(), "old");
    assert_eq!(loaded, Err("This build doesn't update itself: it isn't a cthux.app.".to_string()));
}
