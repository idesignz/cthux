//! The pull requests of sessions: linked when the agent creates one, or found
//! by the branch it works on, and followed until they are merged.

use crate::agent::adapter_for;
use crate::issues::{tracker, IssueProblem, Project, PullId};
use crate::registry::Service;
use cthux_proto::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

/// How often all are looked at (`$CTHUX_PULLS_MS`).
const EVERY: Duration = Duration::from_secs(2 * 60);
/// More than a session creates; the newest stay.
const MAX: usize = 10;

/// Without the tool, how often to try again. Each try starts a login shell.
const WITHOUT_TOOL: u32 = 10;

/// How the last looks went.
#[derive(Default)]
pub(crate) struct Looks {
    /// The projects that couldn't be asked: said once in the log.
    failing: Mutex<HashSet<(String, String)>>,
    /// Not before then. Set since the tool was missed, until it answers.
    pause: Mutex<Option<Instant>>,
}

/// What to ask about in one project.
#[derive(Default)]
struct Ask {
    /// With the sessions that work on each.
    branches: Vec<(String, Vec<String>)>,
    numbers: HashSet<u64>,
}

pub(crate) fn every() -> Duration {
    std::env::var("CTHUX_PULLS_MS").ok().and_then(|v| v.parse().ok()).map_or(EVERY, Duration::from_millis)
}

fn is_open(p: &PullRequest) -> bool {
    matches!(p.state, PullState::Open | PullState::Draft)
}

/// By address: a repository that was renamed answers to both names.
fn same(a: &PullRequest, b: &PullRequest) -> bool {
    a.url.eq_ignore_ascii_case(&b.url)
}

/// Adds `new`, or brings the known one up to date. True: that changed something.
fn put(pulls: &mut Vec<PullRequest>, new: &PullRequest) -> bool {
    match pulls.iter_mut().find(|p| same(p, new)) {
        // A merge is final: an answer that says otherwise is an older one.
        Some(known) if *known == *new || known.state == PullState::Merged => return false,
        Some(known) => *known = new.clone(),
        None => {
            pulls.push(new.clone());
            pulls.sort_by_key(|p| p.number);
            if pulls.len() > MAX {
                let gone = pulls.remove(pulls.iter().position(|p| !is_open(p)).unwrap_or(0));
                return !same(&gone, new);
            }
        }
    }
    true
}

impl Service {
    /// Looks at the pull requests of all sessions, over and over.
    pub fn watch_pulls(self: &Arc<Self>) {
        let svc = self.clone();
        tokio::spawn(async move {
            loop {
                svc.look_at_pulls(None).await;
                tokio::time::sleep(every()).await;
            }
        });
    }

    /// The agent of session `id` has created one. What it is called comes
    /// with the first look at it.
    pub(crate) fn link_pull(self: &Arc<Self>, id: &str, pull: PullId) {
        let p = &pull.project;
        let new = PullRequest {
            repo: format!("{}/{}", p.owner, p.repo),
            number: pull.number,
            url: pull.url,
            title: String::new(),
            state: PullState::Open,
        };
        self.put_pulls(&[(id.to_string(), new)]);
        let (svc, id) = (self.clone(), id.to_string());
        tokio::spawn(async move { svc.look_at_pulls(Some(&id)).await });
    }

    /// The tool has answered: if it was missing, there is no need to wait.
    pub(crate) fn tool_answered(self: &Arc<Self>) {
        if self.work.looks.pause.lock().unwrap().take().is_some() {
            let svc = self.clone();
            tokio::spawn(async move { svc.look_at_pulls(None).await });
        }
    }

    /// Asks about the open pull requests of all sessions, or of session
    /// `only`, and about those of the branches they work on.
    pub(crate) async fn look_at_pulls(self: &Arc<Self>, only: Option<&str>) {
        let looks = &self.work.looks;
        if looks.pause.lock().unwrap().is_some_and(|until| Instant::now() < until) {
            return;
        }
        let sessions: Vec<SessionInfo> = self.list().into_iter().filter(|s| only.is_none_or(|id| s.id == id)).collect();
        let mut asks: HashMap<(String, String), Ask> = HashMap::new();
        for p in sessions.iter().flat_map(|s| &s.pulls).filter(|p| is_open(p)) {
            if let Some((owner, repo)) = p.repo.split_once('/') {
                asks.entry((owner.into(), repo.into())).or_default().numbers.insert(p.number);
            }
        }
        let mut folders: HashMap<PathBuf, Vec<String>> = HashMap::new();
        // In the middle of a turn it may only visit a folder, as an
        // orchestrator visits the worktrees of its sessions.
        let at_home = |s: &&SessionInfo| s.state == SessionState::Idle && !s.orchestrator;
        for s in sessions.iter().filter(at_home).filter(|s| adapter_for(s.running_agent()).takes_prompts()) {
            folders.entry(s.agent_cwd.clone().unwrap_or_else(|| s.cwd.clone())).or_default().push(s.id.clone());
        }
        for (folder, ids) in folders {
            if let Some((p, branch)) = tracker().branch(&self.work.tools, &folder).await {
                asks.entry((p.owner, p.repo)).or_default().branches.push((branch, ids));
            }
        }
        for ((owner, repo), ask) in asks {
            let project = Project { owner, repo };
            let branches: Vec<String> = ask.branches.iter().map(|(b, _)| b.clone()).collect();
            let numbers: Vec<u64> = ask.numbers.into_iter().collect();
            let answer = tracker().pulls(&self.work.tools, &project, &branches, &numbers).await;
            let key = (project.owner, project.repo);
            let (of_branches, known) = match answer {
                Ok(answer) => {
                    looks.failing.lock().unwrap().remove(&key);
                    *looks.pause.lock().unwrap() = None;
                    answer
                }
                Err(IssueProblem::NoTool) => {
                    let until = Instant::now() + every() * WITHOUT_TOOL;
                    if looks.pause.lock().unwrap().replace(until).is_none() {
                        eprintln!("rlyehd: can't read pull requests without gh");
                    }
                    return;
                }
                Err(why) => {
                    let name = format!("{}/{}", key.0, key.1);
                    if looks.failing.lock().unwrap().insert(key) {
                        eprintln!("rlyehd: can't read the pull requests of {name}: {why:?}");
                    }
                    continue;
                }
            };
            let mut found = vec![];
            for ((_, ids), pull) in ask.branches.iter().zip(of_branches) {
                // An older one may be of other work on a branch of that name.
                if let Some(pull) = pull.filter(is_open) {
                    found.extend(ids.iter().map(|id| (id.clone(), pull.clone())));
                }
            }
            for pull in known {
                let theirs = sessions.iter().filter(|s| s.pulls.iter().any(|p| same(p, &pull)));
                found.extend(theirs.map(|s| (s.id.clone(), pull.clone())));
            }
            self.put_pulls(&found);
        }
    }

    /// Per session, each as `put`.
    fn put_pulls(&self, found: &[(String, PullRequest)]) {
        self.with(|reg| {
            for (id, pull) in found {
                let Some(s) = reg.live(id) else { continue };
                let mut pulls = s.pulls.clone();
                if put(&mut pulls, pull) {
                    self.edit_in(reg, id, |s| s.pulls = pulls);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(number: u64, state: PullState) -> PullRequest {
        PullRequest { repo: "o/r".into(), number, url: format!("u{number}"), title: "T".into(), state }
    }

    #[test]
    fn the_newest_is_last_and_a_merge_is_final() {
        let mut pulls = vec![];
        assert!(put(&mut pulls, &pull(9, PullState::Open)));
        assert!(put(&mut pulls, &pull(7, PullState::Closed)));
        assert_eq!(pulls.iter().map(|p| p.number).collect::<Vec<_>>(), [7, 9]);
        assert!(!put(&mut pulls, &pull(9, PullState::Open)));
        assert!(put(&mut pulls, &PullRequest { repo: "O/R".into(), ..pull(9, PullState::Merged) }));
        assert!(!put(&mut pulls, &pull(9, PullState::Open)));
        assert_eq!((pulls.len(), pulls[1].state), (2, PullState::Merged));
        assert!(put(&mut pulls, &pull(7, PullState::Open)), "a closed one can be opened again");
        for n in 10..20 {
            put(&mut pulls, &pull(n, PullState::Open));
        }
        assert_eq!((pulls.len(), pulls[0].number), (MAX, 10));
        assert!(!put(&mut pulls, &pull(3, PullState::Open)), "older than all, and no room");
        put(&mut pulls, &pull(15, PullState::Merged));
        assert!(put(&mut pulls, &pull(4, PullState::Open)));
        assert_eq!((pulls[0].number, pulls.iter().any(|p| p.number == 15)), (4, false), "one that is over goes first");
    }
}
