//! Dialogs of agents that wait for the user's decision in the app. They are
//! only in memory: what they show may hold secrets, and with rlyehd the hook
//! that waits for the decision loses its connection. Of those that only the
//! terminal can answer, it is kept that they are open.

use crate::agent::{adapter_for, input_seen_outcome, Call, Dialog, Ends};
use crate::asked::note_waiting;
use crate::registry::{now_ms, Registry, Service};
use cthux_proto::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// How long dialogs wait on without an app (`$CTHUX_APP_GONE_MS`): it may
/// only connect again. Longer than that, and one of a background agent would
/// be nowhere, as the terminal doesn't show it while it waits here.
const APP_GONE: Duration = Duration::from_secs(5);
/// When the agent's words before a dialog are looked for: it writes them to
/// its file about when it opens the dialog.
const SAID_AFTER: [Duration; 3] = [Duration::ZERO, Duration::from_millis(150), Duration::from_millis(400)];
const OVER: &str = "Already answered in the terminal.";

struct Waiting {
    info: DialogInfo,
    dialog: Dialog,
    from: Agent,
    payload: Value,
    /// A key was pressed in the terminal that may have answered it.
    keyed: bool,
    /// Gets what the hook prints. Dropped: nothing was decided here.
    hook: oneshot::Sender<Option<String>>,
}

/// By session, oldest first.
#[derive(Default)]
pub(crate) struct Dialogs {
    waiting: HashMap<String, Vec<Waiting>>,
    /// Those that may be open in the terminal.
    in_terminal: HashMap<String, Vec<Call>>,
    last: u64,
}

/// The tool of a dialog from before rlyehd started again: which one isn't known.
const UNKNOWN: &str = "";

fn is_about(open: &Call, call: &Call) -> bool {
    open == call || (open.tool == UNKNOWN && open.agent.is_some() == call.agent.is_some())
}

impl Dialogs {
    /// The session is gone.
    pub(crate) fn forget(&mut self, id: &str) {
        self.waiting.remove(id);
        self.in_terminal.remove(id);
    }

    /// The dialogs a session had open when rlyehd stopped. One is of the main
    /// agent if that was asking.
    pub(crate) fn recall(&mut self, s: &SessionInfo) {
        let main = s.state == SessionState::NeedsYou;
        let call = |i| Call { agent: (!main || i > 0).then(|| UNKNOWN.into()), tool: UNKNOWN.into(), input: None };
        if s.dialogs_in_terminal > 0 {
            self.in_terminal.insert(s.id.clone(), (0..s.dialogs_in_terminal).map(call).collect());
        }
    }

    fn none_open(&self, id: &str) -> bool {
        !self.waiting.contains_key(id) && !self.in_terminal.contains_key(id)
    }
}

fn infos(list: &[Waiting]) -> Vec<DialogInfo> {
    list.iter().map(|w| w.info.clone()).collect()
}

impl Service {
    /// Applies the report of a dialog, and keeps the dialog for the app if
    /// that can answer it: its number, and what then comes for the hook.
    /// `Ok(None)`: it can't. Err: there is no such session.
    pub(crate) fn hold_dialog(self: &Arc<Self>, id: &str, agent: Option<Agent>, payload: Value) -> Result<Option<(u64, oneshot::Receiver<Option<String>>)>, String> {
        if !self.apply_report(id, agent, &payload) {
            return Err(format!("no session {id:?}"));
        }
        let here = self.app_is_there();
        let held = self.with(|reg| {
            if !here {
                return None;
            }
            let from = agent.unwrap_or(reg.live(id)?.running_agent());
            let dialog = adapter_for(from).dialog(&payload)?;
            if reg.restarting.contains_key(id) {
                return None;
            }
            // The app may still show one from before rlyehd started again.
            let number = now_ms().max(reg.dialogs.last + 1);
            reg.dialogs.last = number;
            let info = DialogInfo { id: number, at: now_ms(), background: dialog.call.agent.is_some(), said: None, cut: dialog.cut, ask: dialog.ask.clone() };
            let (hook, output) = oneshot::channel();
            let waiting = Waiting { info, dialog, from, payload: payload.clone(), keyed: false, hook };
            reg.dialogs.waiting.entry(id.into()).or_default().push(waiting);
            self.announce_dialogs(reg, id, true);
            Some((number, from, output))
        });
        let Some((number, from, output)) = held else {
            self.with(|reg| self.note_dialog(reg, id, agent, &payload));
            return Ok(None);
        };
        let (svc, id) = (self.clone(), id.to_string());
        tokio::spawn(async move { svc.look_for_words(id, number, from, payload).await });
        Ok(Some((number, output)))
    }

    async fn look_for_words(self: Arc<Self>, id: String, number: u64, from: Agent, payload: Value) {
        let payload = Arc::new(payload);
        for after in SAID_AFTER {
            tokio::time::sleep(after).await;
            let p = payload.clone();
            let said = tokio::task::spawn_blocking(move || adapter_for(from).said_before(&p)).await.ok().flatten();
            let waits = self.with(|reg| {
                let Some(w) = reg.dialogs.waiting.get_mut(&id).and_then(|l| l.iter_mut().find(|w| w.info.id == number)) else { return false };
                if said.is_some() && w.info.said != said {
                    w.info.said = said;
                    self.announce_dialogs(reg, &id, true);
                }
                true
            });
            if !waits {
                return;
            }
        }
    }

    /// A report of an agent: a dialog that it opens is only in the terminal.
    pub(crate) fn note_dialog(&self, reg: &mut Registry, id: &str, agent: Option<Agent>, payload: &Value) {
        if reg.restarting.contains_key(id) {
            return;
        }
        let from = agent.or(reg.live(id).map(SessionInfo::running_agent));
        if let Some(call) = from.and_then(|f| adapter_for(f).opens_dialog(payload)) {
            reg.dialogs.in_terminal.entry(id.into()).or_default().push(call);
            self.announce_dialogs(reg, id, false);
        }
    }

    /// Tells the app how many dialogs of session `id` are open, and with
    /// `waiting`, as they have changed, those that wait here.
    fn announce_dialogs(&self, reg: &mut Registry, id: &str, waiting: bool) {
        reg.dialogs.waiting.retain(|_, l| !l.is_empty());
        reg.dialogs.in_terminal.retain(|_, l| !l.is_empty());
        let dialogs = reg.dialogs.waiting.get(id).map(|l| infos(l)).unwrap_or_default();
        let background = dialogs.iter().filter(|d| d.background).count() as u32;
        let counts = (dialogs.len() as u32, background, reg.dialogs.in_terminal.get(id).map_or(0, |l| l.len() as u32));
        if waiting {
            self.send(Event::Dialogs { session: id.into(), dialogs });
        }
        let Some(s) = reg.live_mut(id) else { return };
        if (s.dialogs, s.dialogs_background, s.dialogs_in_terminal) != counts {
            (s.dialogs, s.dialogs_background, s.dialogs_in_terminal) = counts;
            note_waiting(s);
            let session = s.clone();
            // How many are open outlives rlyehd.
            self.persist(reg);
            self.send(Event::SessionUpdated { session });
        }
    }

    pub(crate) fn dialogs(&self) -> Vec<SessionDialogs> {
        self.with(|reg| reg.dialogs.waiting.iter().map(|(id, l)| SessionDialogs { session: id.clone(), dialogs: infos(l) }).collect())
    }

    /// The user's decision. Err: why it doesn't count.
    pub(crate) fn answer_dialog(self: &Arc<Self>, id: &str, number: u64, decision: &DialogDecision) -> Result<(), String> {
        let none_open = self.with(|reg| {
            let list = reg.dialogs.waiting.get_mut(id).ok_or(OVER)?;
            let at = list.iter().position(|w| w.info.id == number).ok_or(OVER)?;
            let w = &list[at];
            let output = adapter_for(w.from).dialog_output(&w.payload, &w.dialog, decision)?;
            let w = list.remove(at);
            let sent = w.hook.send(output).is_ok();
            if *decision == DialogDecision::Terminal {
                reg.dialogs.in_terminal.entry(id.into()).or_default().push(w.dialog.call);
            }
            self.announce_dialogs(reg, id, true);
            let none_open = reg.dialogs.none_open(id);
            if none_open {
                reg.asking.remove(id);
            }
            if sent { Ok(none_open) } else { Err(OVER.to_string()) }
        })?;
        // The agent goes on, as after a key in the terminal.
        if none_open {
            self.update(id, |s| input_seen_outcome(s.state));
        }
        Ok(())
    }

    /// The dialogs of session `id` that `which` picks wait here no longer.
    /// Nothing was decided here; `open`: so they are in the terminal now.
    fn stop_waiting(&self, reg: &mut Registry, id: &str, which: impl Fn(&Waiting) -> bool, open: impl Fn(&Waiting) -> bool) {
        let Some(list) = reg.dialogs.waiting.get_mut(id) else { return };
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(list).into_iter().partition(|w| which(w));
        *list = stay;
        if gone.is_empty() {
            return;
        }
        let moved = gone.into_iter().filter(|w| open(w)).map(|w| w.dialog.call);
        reg.dialogs.in_terminal.entry(id.into()).or_default().extend(moved);
        self.announce_dialogs(reg, id, true);
    }

    /// The hook of dialog `number` is gone. Claude ends it after a No or an
    /// Esc in the terminal, which are keys; else its time was up.
    pub(crate) fn drop_dialog(&self, id: &str, number: u64) {
        self.with(|reg| self.stop_waiting(reg, id, |w| w.info.id == number, |w| !w.keyed));
    }

    /// Dialogs that `is_over` picks are over, wherever they are.
    fn end_dialogs(&self, reg: &mut Registry, id: &str, is_over: impl Fn(&Call) -> bool) {
        self.stop_waiting(reg, id, |w| is_over(&w.dialog.call), |_| false);
        let Some(list) = reg.dialogs.in_terminal.get_mut(id) else { return };
        let before = list.len();
        list.retain(|c| !is_over(c));
        if list.len() != before {
            self.announce_dialogs(reg, id, false);
        }
    }

    /// The agent of session `id` has ended.
    pub(crate) fn end_all_dialogs(&self, reg: &mut Registry, id: &str) {
        self.end_dialogs(reg, id, |_| true);
    }

    /// A report of the agent `from` may say that dialogs are over.
    pub(crate) fn end_dialogs_after(&self, reg: &mut Registry, id: &str, from: Agent, payload: &Value) {
        match adapter_for(from).ends_dialog(payload) {
            Some(Ends::All) => self.end_all_dialogs(reg, id),
            Some(Ends::Main) => self.end_dialogs(reg, id, |c| c.agent.is_none()),
            Some(Ends::One(call)) => {
                // One of two equal ones: the other still waits.
                let number = reg.dialogs.waiting.get(id).and_then(|l| l.iter().find(|w| is_about(&w.dialog.call, &call))).map(|w| w.info.id);
                if number.is_some() {
                    return self.stop_waiting(reg, id, |w| Some(w.info.id) == number, |_| false);
                }
                self.leave_terminal(reg, id, |c| is_about(c, &call));
            }
            None => {}
        }
    }

    /// The first dialog in the terminal that `which` picks is over. True:
    /// there was one.
    fn leave_terminal(&self, reg: &mut Registry, id: &str, which: impl Fn(&Call) -> bool) -> bool {
        let Some(list) = reg.dialogs.in_terminal.get_mut(id) else { return false };
        let Some(at) = list.iter().position(which) else { return false };
        list.remove(at);
        self.announce_dialogs(reg, id, false);
        true
    }

    /// A key that may answer the dialog in the terminal. For one that waits
    /// here, too, it tells that it is over only if there is no other, and one
    /// key is all it takes: a command that was allowed there may run for long
    /// before the agent reports it.
    pub(crate) fn end_dialog_by_key(&self, reg: &mut Registry, id: &str) {
        let list = reg.dialogs.waiting.entry(id.into()).or_default();
        let single = list.len() == 1;
        let mut main = false;
        for w in list.iter_mut().filter(|w| w.dialog.call.agent.is_none()) {
            (w.keyed, main) = (true, true);
        }
        if single && main && matches!(list[0].info.ask, DialogAsk::Permission { .. }) {
            return self.end_dialogs(reg, id, |c| c.agent.is_none());
        }
        if list.is_empty() {
            reg.dialogs.waiting.remove(id);
        }
        // The main agent's stands before those of the others.
        if !main && !self.leave_terminal(reg, id, |c| c.agent.is_none()) {
            self.leave_terminal(reg, id, |_| true);
        }
    }

    /// A subscriber is gone. If no other comes in time, no dialog waits on.
    pub(crate) fn app_left(self: &Arc<Self>) {
        let grace = std::env::var("CTHUX_APP_GONE_MS").ok().and_then(|v| v.parse().ok()).map_or(APP_GONE, Duration::from_millis);
        let svc = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            svc.with(|reg| {
                if svc.app_is_there() {
                    return;
                }
                for id in reg.dialogs.waiting.keys().cloned().collect::<Vec<_>>() {
                    svc.stop_waiting(reg, &id, |_| true, |_| true);
                }
            });
        });
    }
}
