//! Which sessions work on changes that would conflict, tried out over and
//! over while they work, and telling their orchestrators.

use crate::agent::adapter_for;
use crate::agent::text::clean_text;
use crate::api::bad_request;
use crate::authority;
use crate::registry::{Registry, Service};
use crate::store::ToldClash;
use crate::trial::{place, Bench, Found, Place};
use cthux_proto::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// How often all are looked at (`$CTHUX_CLASHES_MS`).
const EVERY: Duration = Duration::from_secs(30);
/// How long a conflict has to last before an orchestrator is told, and to be
/// gone before it is told again (`$CTHUX_CLASH_LASTS_MS`).
const LASTS: Duration = Duration::from_secs(5 * 60);
/// How many rounds a worktree is left out after git failed there and took
/// longer than `SLOW` for it.
const REST: u32 = 10;
const SLOW: Duration = Duration::from_secs(5);
/// How many files a session lists for each other one.
const MAX_FILES: usize = 50;
/// How many pairs an orchestrator is told of at once.
const MAX_TOLD: usize = 5;
/// The longest file name it is told, in characters.
const MAX_NAME: usize = 100;

const START: &str = "cthux: ";
const WOULD: &str = " would conflict in ";

/// Two sessions by id, the smaller one first.
type Pair = (String, String);

fn pair(a: &str, b: &str) -> Pair {
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    (a.into(), b.into())
}

fn ms(var: &str, default: Duration) -> Duration {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).map_or(default, Duration::from_millis)
}

/// The conflicts there are, and for how long.
#[derive(Default)]
pub(crate) struct Radar(Mutex<Now>);

#[derive(Default)]
struct Now {
    files: HashMap<Pair, Vec<String>>,
    since: HashMap<Pair, Instant>,
    /// Those an orchestrator was told of that are over.
    gone: HashMap<Pair, Instant>,
}

/// What one round found out about a pair.
enum Outcome {
    /// None: they don't conflict.
    Files(Vec<String>),
    /// It couldn't be tried: what was known stays.
    Unknown,
}

impl Now {
    /// Takes in a round. A pair that isn't in it has nothing to compare any more.
    fn take_in(&mut self, round: HashMap<Pair, Outcome>, told: &mut Vec<ToldClash>, at: Instant, lasts: Duration) {
        self.files.retain(|p, _| round.contains_key(p));
        for (p, outcome) in round {
            match outcome {
                Outcome::Files(files) if files.is_empty() => _ = self.files.remove(&p),
                Outcome::Files(files) => _ = self.files.insert(p, files),
                Outcome::Unknown => {}
            }
        }
        self.since.retain(|p, _| self.files.contains_key(p));
        for p in self.files.keys() {
            self.since.entry(p.clone()).or_insert(at);
        }
        let known: HashSet<Pair> = told.iter().map(|t| pair(&t.a, &t.b)).collect();
        self.gone.retain(|p, _| known.contains(p) && !self.files.contains_key(p));
        for p in known.into_iter().filter(|p| !self.files.contains_key(p)) {
            self.gone.entry(p).or_insert(at);
        }
        told.retain(|t| self.gone.get(&pair(&t.a, &t.b)).is_none_or(|since| at - *since < lasts));
    }

    /// The conflicts that orchestrator `lead` is to be told of now, the
    /// oldest first.
    fn due(&self, reg: &Registry, lead: &str, at: Instant, lasts: Duration) -> Vec<Pair> {
        let nodes = reg.nodes();
        let leads = |id: &str| authority::of(id, &nodes).above.is_some_and(|(above, _)| above == lead);
        let told = |p: &Pair| reg.told_clashes.iter().any(|t| t.lead == lead && pair(&t.a, &t.b) == *p);
        let mut due: Vec<_> = self.since.iter().filter(|(p, since)| at - **since >= lasts && !told(p) && (leads(&p.0) || leads(&p.1))).collect();
        due.sort_by_key(|(p, since)| (**since, (*p).clone()));
        due.into_iter().map(|(p, _)| p.clone()).collect()
    }

    /// What session `id` shows, in the order of `sessions`.
    fn of(&self, id: &str, sessions: &[SessionInfo]) -> Vec<Clash> {
        let others = sessions.iter().filter_map(|o| Some((o, self.files.get(&pair(id, &o.id))?)));
        others.map(|(o, files)| Clash { with: o.id.clone(), files: files.iter().take(MAX_FILES).cloned().collect(), count: files.len() as u32 }).collect()
    }
}

/// `file` on one line, without anything a terminal acts on.
fn shown(file: &str) -> String {
    let name = clean_text(file).split_whitespace().collect::<Vec<_>>().join(" ");
    let len = name.chars().count();
    if len <= MAX_NAME {
        return name;
    }
    format!("…{}", name.chars().skip(len + 1 - MAX_NAME).collect::<String>())
}

/// What an orchestrator is told: per pair the names, and the files.
fn text(pairs: &[(&str, &str, &[String])]) -> String {
    let said = pairs.iter().map(|(a, b, files)| {
        let more = match files.len() {
            0 | 1 => String::new(),
            2 => " and 1 more file".into(),
            n => format!(" and {} more files", n - 1),
        };
        format!("{a} and {b}{WOULD}{}{more}. ", files.first().map(|f| shown(f)).unwrap_or_default())
    });
    format!("{START}{}Decide who goes first, and tell them.", said.collect::<String>())
}

/// Whether a prompt is a `text`.
pub(crate) fn is_text(prompt: &str) -> bool {
    prompt.starts_with(START) && prompt.contains(WOULD)
}

/// What is kept from round to round.
#[derive(Default)]
struct Memory {
    /// By two worktrees: their snapshots, and what became of the merge.
    tried: HashMap<(PathBuf, PathBuf), (String, String, Vec<String>)>,
    /// How many more rounds a worktree is left out.
    resting: HashMap<PathBuf, u32>,
}

impl Service {
    /// Looks for conflicts between the sessions, over and over.
    pub fn watch_clashes(self: &Arc<Self>) {
        let svc = self.clone();
        // A rlyehd that was killed may have left something.
        let _ = std::fs::remove_dir_all(svc.trials());
        tokio::spawn(async move {
            let (every, lasts) = (ms("CTHUX_CLASHES_MS", EVERY), lasts());
            let mut memory = Memory::default();
            loop {
                let round = svc.try_all(&mut memory).await;
                svc.note_clashes(round, lasts);
                tokio::time::sleep(every).await;
            }
        });
    }

    fn trials(&self) -> PathBuf {
        self.layout.home.join("trials")
    }

    /// Tries the merge of every two sessions in different worktrees of one
    /// repository. Orchestrators only visit those of their sessions.
    async fn try_all(&self, memory: &mut Memory) -> HashMap<Pair, Outcome> {
        let mut folders: HashMap<PathBuf, Found> = HashMap::new();
        let mut at: Vec<(String, PathBuf)> = vec![];
        for s in self.list() {
            if s.orchestrator || !adapter_for(s.running_agent()).takes_prompts() {
                continue;
            }
            let folder = s.agent_cwd.unwrap_or(s.cwd);
            if !folders.contains_key(&folder) {
                let found = place(&self.work.tools, &folder).await;
                folders.insert(folder.clone(), found);
            }
            at.push((s.id, folder));
        }
        let mut worktrees: HashMap<&PathBuf, HashMap<&PathBuf, &Place>> = HashMap::new();
        for found in folders.values() {
            if let Found::Place(p) = found {
                worktrees.entry(&p.common).or_default().insert(&p.top, p);
            }
        }
        memory.resting.retain(|_, rounds| {
            *rounds -= 1;
            *rounds > 0
        });
        let mut merges: HashMap<(PathBuf, PathBuf), Vec<String>> = HashMap::new();
        for (common, tops) in worktrees.into_iter().filter(|(_, tops)| tops.len() > 1) {
            let bench = match Bench::new(self.trials(), common) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("rlyehd: can't look for conflicts in {}: {e}", common.display());
                    continue;
                }
            };
            let mut snapshots: Vec<(&Place, String)> = vec![];
            for p in tops.into_values() {
                if memory.resting.contains_key(&p.top) {
                    continue;
                }
                let began = Instant::now();
                match bench.snapshot(&self.work.tools, p).await {
                    Some(id) => snapshots.push((p, id)),
                    None if began.elapsed() > SLOW => _ = memory.resting.insert(p.top.clone(), REST),
                    None => {}
                }
            }
            snapshots.sort_by(|(a, _), (b, _)| a.top.cmp(&b.top));
            for (i, (p, a)) in snapshots.iter().enumerate() {
                for (q, b) in &snapshots[i + 1..] {
                    let key = (p.top.clone(), q.top.clone());
                    let known = memory.tried.get(&key).filter(|(x, y, _)| (x, y) == (a, b)).map(|(.., files)| files.clone());
                    let files = match known {
                        Some(files) => Some(files),
                        None => bench.conflicts(&self.work.tools, p, a, b).await,
                    };
                    if let Some(files) = files {
                        memory.tried.insert(key.clone(), (a.clone(), b.clone(), files.clone()));
                        merges.insert(key, files);
                    }
                }
            }
        }
        memory.tried.retain(|(a, b), _| a.exists() && b.exists());

        let mut round = HashMap::new();
        for (i, (a, x)) in at.iter().enumerate() {
            for (b, y) in &at[i + 1..] {
                let outcome = match (&folders[x], &folders[y]) {
                    (Found::NoRepo, _) | (_, Found::NoRepo) => continue,
                    (Found::Place(p), Found::Place(q)) if p.common != q.common || p.top == q.top => continue,
                    (Found::Place(p), Found::Place(q)) => {
                        let key = if p.top < q.top { (p.top.clone(), q.top.clone()) } else { (q.top.clone(), p.top.clone()) };
                        merges.get(&key).cloned().map_or(Outcome::Unknown, Outcome::Files)
                    }
                    _ => Outcome::Unknown,
                };
                round.insert(pair(a, b), outcome);
            }
        }
        round
    }

    /// Puts what a round found on the sessions it is about.
    fn note_clashes(&self, round: HashMap<Pair, Outcome>, lasts: Duration) {
        self.with(|reg| {
            let mut now = self.radar.0.lock().unwrap();
            let told = reg.told_clashes.len();
            now.take_in(round, &mut reg.told_clashes, Instant::now(), lasts);
            if reg.told_clashes.len() != told {
                self.persist(reg);
            }
            self.show_clashes(reg, &now, lasts);
        });
    }

    fn show_clashes(&self, reg: &mut Registry, now: &Now, lasts: Duration) {
        let at = Instant::now();
        let changed: Vec<_> = reg
            .sessions
            .iter()
            .filter_map(|s| {
                let clashes = now.of(&s.id, &reg.sessions);
                let notice = s.orchestrator && !now.due(reg, &s.id, at, lasts).is_empty();
                (s.clashes != clashes || s.notice != notice).then(|| (s.id.clone(), clashes, notice))
            })
            .collect();
        for (id, clashes, notice) in changed {
            self.edit_in(reg, &id, |s| (s.clashes, s.notice) = (clashes, notice));
        }
    }

    /// See `Request::SendNotice`.
    pub async fn send_notice(self: &Arc<Self>, id: &str, unsent: bool) -> Response {
        let lasts = lasts();
        let start = self.with(|reg| reg.mark_start(id));
        let found = self.with(|reg| {
            let now = self.radar.0.lock().unwrap();
            let mut due = now.due(reg, id, Instant::now(), lasts);
            due.truncate(MAX_TOLD);
            // The older session first.
            let names = |p: &Pair| {
                let mut both = reg.sessions.iter().filter(|s| s.id == p.0 || s.id == p.1).map(|s| s.name.as_str());
                Some((both.next()?, both.next()?))
            };
            let said: Vec<_> = due.iter().filter_map(|p| names(p).and_then(|(a, b)| Some((a, b, now.files.get(p)?.as_slice())))).collect();
            (!said.is_empty()).then(|| (text(&said), due))
        });
        let Some((line, due)) = found else { return Response::Ok };
        let may_type = |reg: &Registry| {
            let Some(s) = reg.live(id).filter(|s| s.orchestrator) else {
                return Err(Box::new(bad_request(format!("no orchestrator {id:?}"))));
            };
            // The answer to it would take the place of the user's question.
            let asks = s.question.is_some().then_some(Blocked::NeedsYou);
            match asks.or_else(|| reg.cannot_prompt(id, unsent || start.typed.load(Ordering::Relaxed))) {
                Some(blocked) => Err(Box::new(Response::Blocked { blocked })),
                None => Ok((s.name.clone(), s.socket.clone())),
            }
        };
        if let Err(answer) = self.type_line(&start, line, may_type).await {
            return *answer;
        }
        self.with(|reg| {
            reg.told_clashes.extend(due.into_iter().map(|(a, b)| ToldClash { a, b, lead: id.into() }));
            self.persist(reg);
            self.show_clashes(reg, &self.radar.0.lock().unwrap(), lasts);
        });
        Response::Ok
    }
}

fn lasts() -> Duration {
    ms("CTHUX_CLASH_LASTS_MS", LASTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn what_an_orchestrator_is_told() {
        let one = files(&["src/control.rs"]);
        let two = files(&["a.rs", "b.rs"]);
        let seven = files(&["src/control.rs", "b", "c", "d", "e", "f", "g"]);
        assert_eq!(text(&[("gh-1", "gh-2", &one)]), "cthux: gh-1 and gh-2 would conflict in src/control.rs. Decide who goes first, and tell them.");
        assert_eq!(
            text(&[("gh-114", "gh-83", &seven)]),
            "cthux: gh-114 and gh-83 would conflict in src/control.rs and 6 more files. Decide who goes first, and tell them."
        );
        let said = text(&[("gh-1", "gh-2", &one), ("gh-2", "gh-3", &two)]);
        assert_eq!(said, "cthux: gh-1 and gh-2 would conflict in src/control.rs. gh-2 and gh-3 would conflict in a.rs and 1 more file. Decide who goes first, and tell them.");
        assert!(is_text(&said) && !is_text("cthux: fix the list") && !is_text("a and b would conflict in c"));
        let odd = files(&["a\r\nb\x1b[31m\x07 ü"]);
        let said = text(&[("x", "y", &odd)]);
        assert!(said.contains("in a b") && said.contains('ü') && !said.chars().any(char::is_control), "{said:?}");
        let long = files(&[&format!("{}/end.rs", "d".repeat(300))]);
        let name = shown(&long[0]);
        assert!(name.chars().count() == MAX_NAME && name.starts_with('…') && name.ends_with("/end.rs"));
    }

    #[test]
    fn a_conflict_is_told_once_it_lasts_and_again_only_after_it_was_gone_as_long() {
        let lasts = Duration::from_secs(300);
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let ab = pair("b", "a");
        let session = |id: &str, parent: Option<&str>, orchestrator| {
            serde_json::from_value::<SessionInfo>(serde_json::json!({
                "id": id, "name": id, "agent": "claude", "cwd": "/", "state": "idle", "socket": "/s", "agent_session_id": null,
                "parent": parent, "orchestrator": orchestrator,
            }))
            .unwrap()
        };
        let mut reg = Registry::default();
        reg.sessions = vec![session("lead", None, true), session("a", Some("lead"), false), session("b", Some("lead"), false), session("other", None, true)];
        let mut now = Now::default();
        let conflict = || HashMap::from([(ab.clone(), Outcome::Files(files(&["f"])))]);
        let none = || HashMap::from([(ab.clone(), Outcome::Files(vec![]))]);
        let mut round = |reg: &mut Registry, r, s| {
            now.take_in(r, &mut reg.told_clashes, at(s), lasts);
            assert_eq!(now.due(reg, "other", at(s), lasts), []);
            now.due(reg, "lead", at(s), lasts).len()
        };
        assert_eq!(round(&mut reg, conflict(), 0), 0);
        assert_eq!(round(&mut reg, conflict(), 299), 0);
        assert_eq!(round(&mut reg, none(), 300), 0);
        assert_eq!(round(&mut reg, conflict(), 310), 0, "it starts anew");
        assert_eq!(round(&mut reg, HashMap::from([(ab.clone(), Outcome::Unknown)]), 610), 1, "not knowing changes nothing");
        reg.told_clashes.push(ToldClash { a: "a".into(), b: "b".into(), lead: "lead".into() });
        assert_eq!(round(&mut reg, conflict(), 1000), 0);
        assert_eq!(round(&mut reg, none(), 1010), 0);
        assert_eq!(round(&mut reg, conflict(), 1020), 0);
        assert_eq!(round(&mut reg, conflict(), 2000), 0, "it was gone too shortly");
        assert_eq!(round(&mut reg, HashMap::new(), 2010), 0);
        assert_eq!(round(&mut reg, HashMap::new(), 2310), 0);
        assert!(reg.told_clashes.is_empty());
        assert_eq!(round(&mut reg, conflict(), 2320), 0);
        assert_eq!(round(&mut reg, conflict(), 2620), 1);
    }
}
