//! Restarting a session in place: its holder ends, and a new one starts for
//! the same session, as after a reboot. Only its launch tells a Claude who
//! decides for it, so a change of that needs this.
//!
//! The session stays in the registry all the while, marked in
//! `Registry::restarting`. The mark keeps its end from counting as the
//! session's end (`Service::remove`), keeps what its old agent still reports
//! away (`Registry::hold_report`), and is saved: if rlyehd stops in between,
//! the next start brings the session back.

use crate::agent::adapter_for;
use crate::api::bad_request;
use crate::asked::put_right;
use crate::authority::{self, Authority};
use crate::end::{self, end_session};
use crate::registry::{workspace_folder, Registry, Service, WORKSPACE_GONE};
use crate::restore::{self, RESTORE_DEADLINE};
use crate::spawn::{self, HolderConn};
use crate::store::{Removing, StoredSession};
use cthux_proto::*;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// How often a new holder is started before the session is given up for now.
const STARTS: usize = 2;

/// Why a session can't be started again, though its restart has begun.
const OLD_STAYS: &str = "its old holder doesn't end";

/// What a new agent reports before its session is live again: who sent it,
/// and the payload.
pub(crate) type Report = (Option<Agent>, serde_json::Value);

/// The answer to a restart that didn't happen.
type Refused = Box<Response>;

fn refused(why: String) -> Refused {
    Box::new(bad_request(why))
}

impl Registry {
    /// The session, if it may be restarted now; else the answer that says why
    /// not. Only its node's own agent: how one typed by hand was started
    /// isn't known.
    fn may_restart(&self, id: &str) -> Result<&SessionInfo, Refused> {
        let Some(s) = self.live(id) else { return Err(refused(format!("no session {id:?}"))) };
        let blocked = if s.running_agent() != s.agent {
            Some(Blocked::NoAgent)
        } else {
            // An issue may be typed into it any moment; or it was, and the
            // prompt that says so is still on its way.
            let has_issue_coming = self.is_starting(id) || self.pickups.contains_key(id) || self.launches.contains_key(id);
            self.cannot_prompt(id, false).or(has_issue_coming.then_some(Blocked::Working))
        };
        match blocked {
            Some(blocked) => Err(Box::new(Response::Blocked { blocked })),
            None => Ok(s),
        }
    }

    /// True: session `id` is being restarted, so it doesn't get this report
    /// now. What comes before the new agent says that it has started is the
    /// old one's and dropped; from then on it waits for `started`.
    pub(crate) fn hold_report(&mut self, id: &str, agent: Option<Agent>, payload: &serde_json::Value) -> bool {
        let Some(s) = self.live(id).filter(|_| self.restarting.contains_key(id)) else { return false };
        let adapter = adapter_for(agent.unwrap_or(s.running_agent()));
        if let Some(early) = self.early.get_mut(id) {
            // Not `told`: a late report of the old one has that, too.
            let begins = || adapter.on_hook(SessionState::Unknown, payload).begins;
            if !early.is_empty() || begins() {
                early.push((agent, payload.clone()));
            }
        }
        true
    }

    fn set_state(&mut self, id: &str, state: SessionState) {
        if let Some(s) = self.live_mut(id) {
            s.state = state;
            put_right(s);
        }
    }
}

impl Service {
    /// Restarts session `id`: `Ok` once it runs again, `Blocked`, or an error.
    /// Unless the error says that it couldn't be started again, it goes on
    /// as it was.
    pub async fn restart(self: &Arc<Self>, id: &str) -> Response {
        match self.try_restart(id).await {
            Ok(()) => Response::Ok,
            Err(answer) => *answer,
        }
    }

    /// Marks session `id` as being restarted, `old` running in it so far.
    pub(crate) fn mark_restarting(&self, reg: &mut Registry, id: &str, old: Removing) {
        reg.restarting.insert(id.to_string(), old);
        reg.watches.remove(id);
        self.end_all_dialogs(reg, id);
        reg.set_state(id, SessionState::Unknown);
        let _ = self.events.send(Event::StateChanged { id: id.to_string(), state: SessionState::Unknown });
    }

    /// Goes on in the background with the restart of a marked session that a
    /// stop of rlyehd cut short.
    pub(crate) fn finish_restart(self: &Arc<Self>, id: &str) {
        let (svc, id) = (self.clone(), id.to_string());
        tokio::spawn(async move {
            end::let_come_up(&svc.layout, &id).await;
            let Some(old) = svc.with(|reg| reg.restarting.get(&id).cloned()) else { return };
            let ended = svc.end_old(old).await;
            let Some(s) = svc.with(|reg| Some(reg.saved(reg.live(&id)?))) else {
                svc.removed_meanwhile(&id);
                return;
            };
            // The answer is nobody's: a warning says why it failed.
            let _ = if ended { svc.start_again(&s).await } else { Err(svc.not_started(&s, OLD_STAYS)) };
        });
    }

    /// Ends what ran in a session; false if its holder still does.
    async fn end_old(&self, old: Removing) -> bool {
        let id = old.id.clone();
        // The one there is now: maybe not the one that was noted.
        let holder = spawn::read_meta(&self.layout, &id).map_or(old.holder_pid, |m| m.holder_pid);
        end_session(&self.layout, old).await || !end::is_holder_of(holder, &id)
    }

    async fn try_restart(self: &Arc<Self>, id: &str) -> Result<(), Refused> {
        let s = self.with(|reg| reg.may_restart(id).map(|s| reg.saved(s)))?;
        self.check(&s).map_err(|why| refused(format!("Can't restart {}: {why}.", s.name)))?;
        let (watch, old) = self.mark(id)?;
        if !self.end_old(old).await {
            return Err(self.goes_on(&s, watch));
        }
        // It writes the saved output: over before that is read, and before
        // the next one writes it.
        let _ = watch.await;
        self.start_again(&s).await
    }

    /// What a restart needs, before anything is ended. Err: what is
    /// missing.
    fn check(&self, s: &StoredSession) -> Result<(), String> {
        let files = [restore::script(&self.layout.bin_dir()), self.holder_bin.clone()];
        if let Some(f) = files.iter().find(|f| !f.is_file()) {
            return Err(format!("{} is missing", f.display()));
        }
        let folder = restore::own_folder(s);
        if !folder.is_dir() {
            return Err(format!("{} is missing", folder.display()));
        }
        // Without it the session couldn't be ended.
        let holder = spawn::read_meta(&self.layout, &s.id).filter(|m| end::is_holder_of(m.holder_pid, &s.id));
        holder.map(|_| ()).ok_or_else(|| "its holder can't be found".into())
    }

    /// Marks the session, if it may still be restarted, and saves that; the
    /// task that watches its holder, and what is to be ended.
    fn mark(&self, id: &str) -> Result<(JoinHandle<()>, Removing), Refused> {
        self.with(|reg| {
            let before = reg.may_restart(id)?.state;
            let Some(watch) = reg.watches.remove(id) else { return Err(refused(format!("nobody watches session {id:?}"))) };
            let old = end::note(&self.layout, id);
            self.mark_restarting(reg, id, old.clone());
            if !self.persist(reg) {
                reg.restarting.remove(id);
                reg.set_state(id, before);
                reg.watches.insert(id.to_string(), watch);
                let _ = self.events.send(Event::StateChanged { id: id.to_string(), state: before });
                return Err(refused("the change can't be saved".into()));
            }
            reg.cut_short.remove(id);
            Ok((watch, old))
        })
    }

    /// Its holder can't be ended: the session stays as it was.
    fn goes_on(self: &Arc<Self>, s: &StoredSession, watch: JoinHandle<()>) -> Refused {
        // The holder said already that its child has exited, so there is
        // nothing to go on with.
        if watch.is_finished() {
            return self.not_started(s, OLD_STAYS);
        }
        let live = self.with(|reg| {
            reg.restarting.remove(&s.id);
            if reg.live(&s.id).is_none() {
                return false;
            }
            reg.watches.insert(s.id.clone(), watch);
            reg.set_state(&s.id, s.state);
            self.persist(reg);
            let _ = self.events.send(Event::StateChanged { id: s.id.clone(), state: s.state });
            true
        });
        if live { refused(format!("{} doesn't end", s.name)) } else { self.removed_meanwhile(&s.id) }
    }

    /// Starts a new holder for the session, whose old one is gone.
    async fn start_again(self: &Arc<Self>, s: &StoredSession) -> Result<(), Refused> {
        let mut why = String::new();
        for _ in 0..STARTS {
            let Some((now, folder, told)) = self.next_start(&s.id) else { return Err(self.removed_meanwhile(&s.id)) };
            spawn::remove_run_files(&self.layout, &s.id);
            match self.restore(&now, &folder, &told).await {
                Ok((session, conn)) => return self.started(session, conn),
                Err(e) => {
                    eprintln!("rlyehd: restart session {} ({}): {e}", s.id, s.name);
                    why = e;
                }
            }
        }
        Err(self.not_started(s, &why))
    }

    /// What the next holder is started with: the session as it is now (the
    /// user may have changed it since), its workspace's folder, and who
    /// decides for it. None: it has been removed.
    fn next_start(&self, id: &str) -> Option<(StoredSession, PathBuf, Authority)> {
        self.with(|reg| {
            reg.live(id)?;
            // The agent before is gone, and what it had read with it. What
            // the new one is about to read is noted with the save.
            reg.named.remove(id);
            reg.early.insert(id.to_string(), vec![]);
            self.persist(reg);
            let s = reg.saved(reg.live(id)?);
            let folder = workspace_folder(&reg.workspaces, s.workspace.as_deref(), &self.user_home);
            let told = authority::of(id, &reg.nodes());
            Some((s, folder, told))
        })
    }

    /// The new holder runs. `new` was made from the session as it was when
    /// that started: only what the start itself decides is taken from it.
    fn started(self: &Arc<Self>, new: SessionInfo, conn: HolderConn) -> Result<(), Refused> {
        let id = new.id.clone();
        let deadline = adapter_for(new.running_agent()).startup_deadline();
        let early = self.with(|reg| {
            let s = reg.live_mut(&id)?;
            let state = new.state;
            let state_changed = s.state != state;
            (s.socket, s.state, s.agent_cwd, s.running, s.activity) = (new.socket, state, new.agent_cwd, new.running, new.activity);
            s.run += 1;
            let session = s.clone();
            reg.restarting.remove(&id);
            reg.unsent.remove(&id);
            // Not saved: the next start finds the holder, and drops the mark.
            self.persist(reg);
            if state_changed {
                let _ = self.events.send(Event::StateChanged { id: id.clone(), state });
            }
            let _ = self.events.send(Event::SessionUpdated { session });
            Some((reg.early.remove(&id).unwrap_or_default(), reg.restored_lately(&id)))
        });
        let Some((early, restored_lately)) = early else { return Err(self.removed_meanwhile(&id)) };
        self.start_watch(id.clone(), conn);
        if let Some((after, state)) = deadline {
            let after = if restored_lately { after.max(RESTORE_DEADLINE) } else { after };
            self.startup_deadline(id.clone(), after, state);
        }
        for (agent, payload) in early {
            self.apply_hook(&id, agent, &payload);
        }
        Ok(())
    }

    /// The session can't come back now. It is kept, still marked, for the
    /// next start of rlyehd, as one that couldn't be restored; its children
    /// stay below it.
    fn not_started(self: &Arc<Self>, s: &StoredSession, why: &str) -> Refused {
        let kept = self.with(|reg| {
            let entry = reg.saved(reg.live(&s.id)?);
            reg.sessions.retain(|l| l.id != s.id);
            reg.unrestored.push(entry);
            reg.forget_run(&s.id);
            self.persist(reg);
            let _ = self.events.send(Event::SessionRemoved { id: s.id.clone() });
            Some(())
        });
        if kept.is_none() {
            return self.removed_meanwhile(&s.id);
        }
        let text = format!("Couldn't restart {}: {why}. cthux tries again when it next starts.", s.name);
        eprintln!("rlyehd: session {}: {text}", s.id);
        self.set_warning(&format!("restore:{}", s.id), Some(text.clone()));
        refused(text)
    }

    /// Its workspace was removed during the restart, which left ending it to
    /// us.
    fn removed_meanwhile(self: &Arc<Self>, id: &str) -> Refused {
        self.with(|reg| reg.forget_run(id));
        self.end_removed(id);
        refused(WORKSPACE_GONE.into())
    }
}
