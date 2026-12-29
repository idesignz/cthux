//! The questions that sessions register for the user.

use crate::agent::text::clean_text;
use crate::agent::AskedChange;
use crate::registry::{now_ms, Registry, Service};
use cthux_proto::*;

pub const MAX_CHARS: usize = 500;
pub const MAX_STEPS: usize = 20;

impl Registry {
    /// What session `s` asks the user itself, if anything.
    fn open_question_of<'a>(&self, s: &'a SessionInfo) -> Option<&'a str> {
        if let Some(q) = s.asked.first() {
            return Some(&q.text);
        }
        let plain = s.question.as_ref().map(|q| q.line.as_str());
        self.may_ask(s).then(|| plain.or(s.activity.as_deref()).unwrap_or("a dialog"))
    }
}

impl Service {
    /// Session `by` registers a question to the user, about the session
    /// called `about` if it leads that one, or, with `steps`, finished work
    /// for the user to try. The new number, and all that
    /// `by` has open. Err: why not.
    pub fn ask_user(&self, by: &str, text: &str, about: Option<&str>, anyway: bool, steps: &[String]) -> Result<(u64, Vec<AskedQuestion>), String> {
        self.with(|reg| {
            // Its context comes with the end of the turn it is in.
            let stage = match reg.caller(by)?.state {
                SessionState::Working | SessionState::NeedsYou => AskedStage::Writing,
                SessionState::Idle | SessionState::Unknown => AskedStage::Open,
            };
            let about = match about {
                Some(name) => {
                    let child = reg.child_of(by, name)?;
                    if let Some(open) = reg.open_question_of(child).filter(|_| !anyway) {
                        return Err(format!(
                            "{name} has an open question itself: \"{open}\". Leave it to that session, or use --anyway if yours is a different one."
                        ));
                    }
                    Some((child.id.clone(), child.name.clone()))
                }
                None => None,
            };
            let text = one_line(text)?;
            if steps.len() > MAX_STEPS {
                return Err(format!("There are {} steps; at most {MAX_STEPS} are possible.", steps.len()));
            }
            let steps = steps.iter().map(|s| one_line(s)).collect::<Result<_, _>>()?;
            reg.last_question += 1;
            let number = reg.last_question;
            let (about, about_name) = about.unzip();
            let question = AskedQuestion { number, text, steps, about, about_name, at: now_ms(), stage, context: None };
            let mut open = vec![];
            self.edit_in(reg, by, |s| {
                s.asked.push(question);
                open = s.asked.clone();
            });
            Ok((number, open))
        })
    }

    /// Session `by` closes questions it asked; those left open. Err: why
    /// none was closed.
    pub fn close_asked(&self, by: &str, numbers: &[u64]) -> Result<Vec<AskedQuestion>, String> {
        self.with(|reg| {
            let mine = &reg.caller(by)?.asked;
            let has = |s: &[AskedQuestion], n| s.iter().any(|q| q.number == n);
            for &n in numbers.iter().filter(|&&n| !has(mine, n)) {
                if reg.sessions.iter().any(|s| has(&s.asked, n)) {
                    return Err(format!("Question {n} isn't this session's."));
                }
                if n > reg.last_question {
                    return Err(format!("There is no question {n}."));
                }
            }
            if numbers.iter().any(|&n| has(mine, n)) {
                self.edit_in(reg, by, |s| s.asked.retain(|q| !numbers.contains(&q.number)));
            }
            Ok(reg.caller(by)?.asked.clone())
        })
    }

    pub fn list_asked(&self, by: &str) -> Result<Vec<AskedQuestion>, String> {
        self.with(|reg| Ok(reg.caller(by)?.asked.clone()))
    }

    /// The user ticks off question `number` of session `id`, or, without
    /// one, its plain-text question. False if there is no such session.
    pub fn dismiss_question(&self, id: &str, number: Option<u64>) -> bool {
        self.with(|reg| {
            self.edit_in(reg, id, |s| match number {
                Some(n) => s.asked.retain(|q| q.number != n),
                None => s.question = None,
            })
        })
    }
}

/// Questions whose turn is over count, whatever they were. `said`: the message
/// that ended it, if one did. True: that changed one.
pub(crate) fn settle(asked: &mut [AskedQuestion], said: Option<&str>) -> bool {
    // One from an earlier turn has its own: this one may be about something else.
    for q in asked.iter_mut().filter(|q| q.stage == AskedStage::Writing) {
        q.context = said.map(Into::into);
    }
    move_to(asked, AskedStage::Open, |_| true)
}

/// True: that changed something.
pub(crate) fn apply(asked: &mut Vec<AskedQuestion>, change: AskedChange) -> bool {
    match change {
        // One that is still being written isn't what the user replied to.
        AskedChange::Replied => move_to(asked, AskedStage::Replied, |s| s == AskedStage::Open),
        AskedChange::Forgotten => !std::mem::take(asked).is_empty(),
    }
}

fn move_to(asked: &mut [AskedQuestion], to: AskedStage, from: impl Fn(AskedStage) -> bool) -> bool {
    let mut changed = false;
    for q in asked.iter_mut().filter(|q| q.stage != to && from(q.stage)) {
        q.stage = to;
        changed = true;
    }
    changed
}

/// `s` as it was saved, or as its restart begins: no turn goes on unless its
/// state says so.
pub(crate) fn put_right(s: &mut SessionInfo) {
    if !matches!(s.state, SessionState::Working | SessionState::NeedsYou) {
        settle(&mut s.asked, None);
    }
    note_waiting(s);
}

/// Keeps `waiting_since` and `dialog` in step with the rest of `s`.
pub(crate) fn note_waiting(s: &mut SessionInfo) {
    // One of a background agent waits on when the session is idle.
    let in_dialog = s.state == SessionState::NeedsYou || s.dialogs + s.dialogs_in_terminal > 0;
    s.waiting_since = (in_dialog || s.question.is_some()).then(|| s.waiting_since.unwrap_or_else(now_ms));
    if !in_dialog {
        s.dialog = 0;
    }
}

/// `text` as the one line a question is. Err: why it can't be one.
fn one_line(text: &str) -> Result<String, String> {
    let line = clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() {
        0 => Err("The text is empty.".into()),
        n if n > MAX_CHARS => {
            Err(format!("The text has {n} characters; at most {MAX_CHARS} are possible. Put the context in your answer."))
        }
        _ => Ok(line),
    }
}
