//! What an orchestrator may do to the sessions it leads: mark one as
//! done, and close it once it is.

use crate::authority;
use crate::end;
use crate::registry::{Registry, Service};
use cthux_proto::*;
use std::sync::Arc;

impl Registry {
    /// The session `by`, which sent a command; else why not.
    pub(crate) fn caller(&self, by: &str) -> Result<&SessionInfo, String> {
        self.live(by).ok_or_else(|| "This session isn't one of cthux's.".into())
    }

    /// The session called `name`, if session `by` is its orchestrator; else why not.
    pub(crate) fn child_of(&self, by: &str, name: &str) -> Result<&SessionInfo, String> {
        let me = self.caller(by)?;
        if !me.orchestrator {
            return Err("This session isn't an orchestrator.".into());
        }
        let child = self.sessions.iter().find(|s| s.name == name).ok_or_else(|| format!("There is no session \"{name}\"."))?;
        match authority::of(&child.id, &self.nodes()).above {
            Some((id, _)) if id == by => Ok(child),
            _ => Err(format!("This session isn't the orchestrator of \"{name}\".")),
        }
    }

    pub(crate) fn may_ask(&self, s: &SessionInfo) -> bool {
        s.question.is_some() || s.state == SessionState::NeedsYou || self.asking.contains(&s.id)
    }

    /// The user still owes an answer to session `s`, or to another one about
    /// it: what to tell session `by`.
    fn owed_answer(&self, by: &str, s: &SessionInfo) -> Option<String> {
        let name = &s.name;
        if self.may_ask(s) || !s.asked.is_empty() {
            return Some(format!("{name} has an open question."));
        }
        let mut all = self.sessions.iter().flat_map(|asker| asker.asked.iter().map(move |q| (asker, q)));
        let (asker, q) = all.find(|(_, q)| q.about.as_deref() == Some(&s.id))?;
        let (n, text) = (q.number, &q.text);
        Some(if asker.id == by {
            format!("You asked the user about {name}: \"{text}\" ({n}). Run cthux answered {n} once that is settled.")
        } else {
            format!("{} asked the user about {name}: \"{text}\" ({n}).", asker.name)
        })
    }

    /// Why session `by` can't close session `s` now, if so. Unlike for a
    /// prompt, its agent may have quit to the shell.
    fn cannot_close(&self, by: &str, s: &SessionInfo) -> Option<String> {
        let (id, name) = (s.id.as_str(), &s.name);
        if !s.done {
            return Some(format!("{name} isn't marked as done."));
        }
        let live = self.sessions.iter().map(|c| (&c.parent, &c.name));
        let below = live.chain(self.unrestored.iter().map(|c| (&c.parent, &c.name)));
        let below: Vec<&str> = below.filter(|(p, _)| p.as_deref() == Some(id)).map(|(_, n)| n.as_str()).collect();
        if !below.is_empty() {
            return Some(format!("{name} has sessions below it: {}.", below.join(", ")));
        }
        let has_issue_coming = self.is_starting(id) || self.pickups.contains_key(id) || self.launches.contains_key(id);
        match s.state {
            st if st == SessionState::Unknown || has_issue_coming || self.restarting.contains_key(id) => Some(format!("{name} is still starting.")),
            SessionState::Working => Some(format!("{name} is working.")),
            _ => self.owed_answer(by, s).or_else(|| {
                self.unsent.contains(id).then(|| format!("{name} has text in its prompt that isn't sent."))
            }),
        }
    }
}

impl Service {
    /// Orchestrator `by` marks its child `name` as done, or not. Err: why
    /// nothing changed.
    pub fn mark_child(&self, by: &str, name: &str, done: bool) -> Result<(), String> {
        self.with(|reg| {
            let child = reg.child_of(by, name)?;
            // The mark would hide it.
            if let Some(why) = reg.owed_answer(by, child).filter(|_| done) {
                return Err(why);
            }
            let id = child.id.clone();
            self.edit_in(reg, &id, |s| s.done = done);
            Ok(())
        })
    }

    /// Orchestrator `by` ends its child `name` for good, as removing a
    /// workspace does. `Ok` once its processes are gone. Err: why it goes on,
    /// or that they don't end.
    pub async fn close_child(self: &Arc<Self>, by: &str, name: &str) -> Result<(), String> {
        let note = self.with(|reg| {
            let child = reg.child_of(by, name)?;
            if let Some(why) = reg.cannot_close(by, child) {
                return Err(why);
            }
            let note = end::note(&self.layout, &child.id);
            let mut store = reg.to_store();
            store.sessions.retain(|s| s.id != note.id);
            store.removing.push(note.clone());
            if !self.write_store(&store) {
                return Err("The change can't be saved.".into());
            }
            reg.removing = store.removing;
            reg.sessions.retain(|s| s.id != note.id);
            reg.forget_removed(&note.id);
            let _ = self.events.send(Event::SessionRemoved { id: note.id.clone() });
            Ok(note)
        })?;
        self.remove_brief(&note.id);
        self.set_warning(&format!("restore:{}", note.id), None);
        let svc = self.clone();
        // A task of its own: it goes on when whoever asked is gone.
        match tokio::spawn(async move { svc.end_noted(note).await }).await {
            Ok(true) => Ok(()),
            _ => Err(format!("{name}'s processes don't end. cthux tries again when its service next starts.")),
        }
    }

    /// Whether the prompt of session `id` holds text that isn't sent. False
    /// if there is no such session.
    pub fn set_unsent(&self, id: &str, unsent: bool) -> bool {
        self.with(|reg| {
            let live = reg.live(id).is_some();
            if live && unsent {
                reg.unsent.insert(id.into());
            } else {
                reg.unsent.remove(id);
            }
            live
        })
    }

    /// A session that works on a new issue isn't done any more.
    pub(crate) fn unmark_linked(&self) {
        self.with(|reg| {
            for id in reg.briefs.take_linked() {
                if reg.live(&id).is_some_and(|s| s.done) {
                    self.edit_in(reg, &id, |s| s.done = false);
                }
            }
        });
    }
}
