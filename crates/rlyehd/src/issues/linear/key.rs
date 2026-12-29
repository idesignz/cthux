//! The user's Linear key, in the macOS Keychain.

use cthux_proto::Secret;
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::watch;

/// `scripts/signoff.sh` removes a build's entry by this name.
const SERVICE: &str = "org.idesignz.cthux.linear";
/// macOS may ask the user first, who may not be there.
const LIMIT: Duration = Duration::from_secs(20);
/// `errSecItemNotFound`
const NOT_FOUND: i32 = -25300;
const MAX_LEN: usize = 200;

/// `typed` as a key; None if it can't be one.
pub fn clean_key(typed: &str) -> Option<Secret> {
    let key = typed.trim();
    let ok = (1..=MAX_LEN).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
    ok.then(|| Secret::new(key))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyProblem {
    Missing,
    /// macOS doesn't give it out, or still asks the user.
    Denied,
}

/// Each call may take as long as the user does.
trait Store: Send + Sync {
    fn read(&self) -> Result<Option<Secret>, ()>;
    fn write(&self, key: &Secret) -> Result<(), String>;
    fn remove(&self) -> Result<(), String>;
}

/// Read by rlyehd itself, not by `/usr/bin/security`: macOS would then let
/// every program that calls that tool have the key.
struct Keychain {
    /// The state folder: another build beside this one has a key of its own.
    account: String,
}

impl Store for Keychain {
    fn read(&self) -> Result<Option<Secret>, ()> {
        match get_generic_password(SERVICE, &self.account) {
            Ok(key) => Ok(String::from_utf8(key).ok().map(Secret::new)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => {
                eprintln!("rlyehd: the Keychain gives no Linear key: {e}");
                Err(())
            }
        }
    }

    fn write(&self, key: &Secret) -> Result<(), String> {
        set_generic_password(SERVICE, &self.account, key.expose().as_bytes()).map_err(|e| e.to_string())
    }

    fn remove(&self) -> Result<(), String> {
        match delete_generic_password(SERVICE, &self.account) {
            Err(e) if e.code() != NOT_FOUND => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// For tests, which must not touch the user's Keychain.
struct KeyFile(PathBuf);

impl Store for KeyFile {
    fn read(&self) -> Result<Option<Secret>, ()> {
        match std::fs::read_to_string(&self.0) {
            Ok(key) => Ok(Some(Secret::new(key))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }

    fn write(&self, key: &Secret) -> Result<(), String> {
        std::fs::write(&self.0, key.expose()).map_err(|e| e.to_string())
    }

    fn remove(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

type Found = Result<Secret, KeyProblem>;

#[derive(Default)]
struct State {
    /// `Denied`, too: macOS would ask the user again for every list.
    known: Option<Found>,
    /// Counts the changes: a read that began before one is out of date.
    changes: u64,
    reading: Option<watch::Receiver<Option<Found>>>,
}

pub struct Keys {
    store: Arc<dyn Store>,
    limit: Duration,
    state: Arc<Mutex<State>>,
}

impl Keys {
    /// The key of the cthux in `home`; `$CTHUX_LINEAR_KEY_FILE` instead of the Keychain.
    pub fn new(home: &Path) -> Keys {
        let store: Arc<dyn Store> = match std::env::var_os("CTHUX_LINEAR_KEY_FILE").filter(|f| !f.is_empty()) {
            Some(file) => Arc::new(KeyFile(file.into())),
            None => Arc::new(Keychain { account: home.to_string_lossy().into_owned() }),
        };
        Keys::with(store, LIMIT)
    }

    fn with(store: Arc<dyn Store>, limit: Duration) -> Keys {
        Keys { store, limit, state: Arc::default() }
    }

    #[cfg(test)]
    pub fn in_file(file: PathBuf) -> Keys {
        Keys::with(Arc::new(KeyFile(file)), LIMIT)
    }

    pub async fn get(&self) -> Found {
        let mut reading = {
            let mut state = lock(&self.state);
            if let Some(known) = &state.known {
                return known.clone();
            }
            match &state.reading {
                Some(reading) => reading.clone(),
                None => {
                    let reading = self.read(state.changes);
                    state.reading = Some(reading.clone());
                    reading
                }
            }
        };
        let found = tokio::time::timeout(self.limit, reading.wait_for(Option::is_some)).await;
        found.ok().and_then(|f| f.ok()?.clone()).unwrap_or(Err(KeyProblem::Denied))
    }

    /// The user wants to try again, after a no.
    pub fn ask_again(&self) {
        lock(&self.state).known.take_if(|k| *k == Err(KeyProblem::Denied));
    }

    fn read(&self, changes: u64) -> watch::Receiver<Option<Found>> {
        let (tx, rx) = watch::channel(None);
        let (store, state) = (self.store.clone(), self.state.clone());
        tokio::task::spawn_blocking(move || {
            let found = match store.read() {
                Ok(key) => key.ok_or(KeyProblem::Missing),
                Err(()) => Err(KeyProblem::Denied),
            };
            let mut state = lock(&state);
            if state.changes == changes {
                state.reading = None;
                state.known = Some(found.clone());
            }
            drop(state);
            let _ = tx.send(Some(found));
        });
        rx
    }

    pub async fn put(&self, key: Secret) -> Result<(), String> {
        let new = key.clone();
        self.change(move |store| store.write(&new), Ok(key)).await
    }

    pub async fn remove(&self) -> Result<(), String> {
        self.change(|store| store.remove(), Err(KeyProblem::Missing)).await
    }

    async fn change(&self, make: impl FnOnce(&dyn Store) -> Result<(), String> + Send + 'static, then: Found) -> Result<(), String> {
        let (store, state) = (self.store.clone(), self.state.clone());
        let made = tokio::task::spawn_blocking(move || {
            make(&*store)?;
            let mut state = lock(&state);
            *state = State { known: Some(then), changes: state.changes + 1, reading: None };
            Ok(())
        });
        match tokio::time::timeout(self.limit, made).await {
            Ok(Ok(result)) => result,
            _ => Err("macOS didn't answer".into()),
        }
    }
}

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Mutex};

    #[test]
    fn a_key_is_trimmed_and_checked() {
        assert_eq!(clean_key(" lin_api_x-1\n"), Some(Secret::new("lin_api_x-1")));
        for bad in ["", "  ", "a\"b", "a\nb", "a b", "ä", &"x".repeat(201)] {
            assert_eq!(clean_key(bad), None, "{bad:?}");
        }
    }

    /// A Keychain whose question the user hasn't answered yet.
    struct Asking {
        reads: AtomicUsize,
        answer: Mutex<mpsc::Receiver<Result<Option<Secret>, ()>>>,
    }

    impl Store for Asking {
        fn read(&self) -> Result<Option<Secret>, ()> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            self.answer.lock().unwrap().recv().unwrap_or(Err(()))
        }
        fn write(&self, _: &Secret) -> Result<(), String> {
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            Ok(())
        }
    }

    fn asking() -> (Arc<Asking>, mpsc::Sender<Result<Option<Secret>, ()>>, Keys) {
        let (tx, rx) = mpsc::channel();
        let store = Arc::new(Asking { reads: AtomicUsize::new(0), answer: Mutex::new(rx) });
        let keys = Keys::with(store.clone(), Duration::from_millis(50));
        (store, tx, keys)
    }

    #[tokio::test]
    async fn a_question_left_open_is_asked_once() {
        let (store, tx, keys) = asking();
        assert_eq!(keys.get().await, Err(KeyProblem::Denied));
        assert_eq!(keys.get().await, Err(KeyProblem::Denied));
        assert_eq!(store.reads.load(Ordering::SeqCst), 1);
        tx.send(Ok(Some(Secret::new("k")))).unwrap();
        while keys.get().await.is_err() {}
        assert_eq!(keys.get().await, Ok(Secret::new("k")));
        assert_eq!(store.reads.load(Ordering::SeqCst), 1, "remembered");
    }

    #[tokio::test]
    async fn a_no_stands_until_the_user_asks_again() {
        let (store, tx, keys) = asking();
        tx.send(Err(())).unwrap();
        assert_eq!(keys.get().await, Err(KeyProblem::Denied));
        assert_eq!(keys.get().await, Err(KeyProblem::Denied));
        assert_eq!(store.reads.load(Ordering::SeqCst), 1, "macOS would ask each time");
        keys.ask_again();
        tx.send(Ok(None)).unwrap();
        assert_eq!(keys.get().await, Err(KeyProblem::Missing));
        keys.ask_again();
        assert_eq!(keys.get().await, Err(KeyProblem::Missing));
        assert_eq!(store.reads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn an_old_read_doesnt_undo_a_new_key() {
        let (_, tx, keys) = asking();
        assert_eq!(keys.get().await, Err(KeyProblem::Denied));
        keys.put(Secret::new("new")).await.unwrap();
        tx.send(Ok(None)).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(keys.get().await, Ok(Secret::new("new")));
        keys.remove().await.unwrap();
        assert_eq!(keys.get().await, Err(KeyProblem::Missing));
    }
}
