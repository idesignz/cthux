//! The open sub-issues of an issue, for the user to choose from, with briefs
//! that belong to no session.

use crate::api::bad_request;
use crate::brief_work::{lock, IssueId, Job, Place};
use crate::briefs::{tidy, Part};
use crate::headline::headline;
use crate::registry::Service;
use crate::writer::{self, WriteError};
use cthux_proto::*;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// A brief, and what it was written from.
struct Known {
    material: u64,
    by: BriefWriter,
    about: String,
}

/// Kept in memory only.
#[derive(Default)]
pub(crate) struct SubBriefs {
    /// The title and the text of those still to be written. A job in the
    /// queue without one here has been dropped.
    wanted: HashMap<IssueId, String>,
    known: HashMap<IssueId, Known>,
}

fn hash(material: &str) -> u64 {
    let mut h = DefaultHasher::new();
    material.hash(&mut h);
    h.finish()
}

impl SubBriefs {
    fn known(&self, issue: &IssueId, material: &str, by: BriefWriter) -> Option<String> {
        self.known.get(issue).filter(|k| k.by == by && k.material == hash(material)).map(|k| k.about.clone())
    }
}

impl Service {
    /// The open sub-issues of issue `key`. The missing briefs are written
    /// from now on, instead of those of the last call.
    pub(crate) async fn list_sub_issues(self: &Arc<Self>, workspace: &str, key: &str) -> Response {
        let place = self.with(|reg| reg.workspaces.iter().find(|w| w.id == workspace).map(Place::of));
        let Some(place) = place else { return bad_request(format!("no workspace {workspace:?}")) };
        let tracker = place.tracker();
        let access = &self.work.access;
        let read = async { tracker.open_subs(access, &tracker.detect(access, &place.folder).await?, key).await };
        let found = match read.await {
            Ok(Some(subs)) => subs,
            Ok(None) => return bad_request(format!("Couldn't read {key}.")),
            Err(why) => return bad_request(format!("Couldn't read {key}. {}", tracker.advice(why))),
        };
        let by = self.with(|reg| reg.briefs.writer());
        let out = self.writer_is_out();
        let mut jobs = vec![];
        let issues = {
            let mut subs = lock(&self.work.subs);
            subs.wanted.clear();
            let info = |s: crate::issues::SubIssue| {
                let id = (workspace.to_string(), s.info.key.clone());
                let material = format!("{}\n\n{}", s.info.title, s.body);
                let about = subs.known(&id, &material, by);
                let writing = about.is_none() && !out;
                if writing {
                    subs.wanted.insert(id.clone(), material);
                    jobs.push(id);
                }
                SubIssueInfo { issue: s.info, start: headline(&s.body), about, writing }
            };
            found.open.into_iter().map(info).collect()
        };
        for id in jobs {
            self.queue_job(Job::Sub(id));
        }
        if out {
            // For the next time: the user may have turned it on.
            self.check_apple_later();
        }
        Response::SubIssues { list: SubIssueList { issues, elsewhere: found.elsewhere } }
    }

    /// The briefs that nobody has begun aren't written.
    pub(crate) fn drop_sub_briefs(&self, workspace: &str) {
        lock(&self.work.subs).wanted.retain(|(w, _), _| w != workspace);
    }

    pub(crate) async fn write_sub(self: &Arc<Self>, issue: IssueId) {
        if !lock(&self.work.subs).wanted.contains_key(&issue) {
            return;
        }
        if self.writer_stays_out().await {
            return self.give_up_subs();
        }
        let by = self.with(|reg| reg.briefs.writer());
        let (material, known) = {
            let mut subs = lock(&self.work.subs);
            let Some(material) = subs.wanted.remove(&issue) else { return };
            // Asked for again while it was being written.
            let known = subs.known(&issue, &material, by);
            (material, known)
        };
        if known.is_some() {
            return self.announce_sub(issue, known);
        }
        let result = self.write_with(by, Part::About, true, writer::cut(material.trim(), writer::max_chars(by))).await;
        let about = match result {
            Ok(w) => w.about.as_deref().and_then(tidy),
            Err(WriteError::Unavailable(why)) if by == BriefWriter::Apple => {
                self.set_apple_problem(Some(why));
                self.announce_sub(issue, None);
                return self.give_up_subs();
            }
            Err(e) => {
                eprintln!("rlyehd: write the brief of {}: {e:?}", issue.1);
                None
            }
        };
        if let Some(about) = &about {
            let known = Known { material: hash(&material), by, about: about.clone() };
            lock(&self.work.subs).known.insert(issue.clone(), known);
        }
        self.announce_sub(issue, about);
    }

    /// None of them can be written now.
    fn give_up_subs(&self) {
        let wanted = std::mem::take(&mut lock(&self.work.subs).wanted);
        for issue in wanted.into_keys() {
            self.announce_sub(issue, None);
        }
    }

    fn announce_sub(&self, (workspace, key): IssueId, about: Option<String>) {
        let _ = self.events.send(Event::SubBrief { workspace, key, about });
    }
}
