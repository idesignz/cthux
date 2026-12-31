//! The brief book: which issue each session works on, and what its brief
//! shows. Pure logic: it reads no issue and starts no writer, but returns
//! what is to be done as `Action`s. The registry owns the book, carries the
//! actions out and decides when to save it.
//!
//! Texts arrive cleaned (`agent::text::clean_text`) from the agent adapter
//! and the tracker; `cthux-hook` limits a prompt, message or report to 16 KiB.

use crate::agent::text::{clean_text, cut};
pub use crate::headline::headline;
use crate::issues::{IssueDetails, Mention};
use crate::messages::MAX_MESSAGES;
use cthux_proto::{BriefInfo, BriefWriter, IssueInfo, IssueRef, MessageInfo, Question, Report, SessionInfo, Suggestion};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;

/// Reports kept per session, messages and ends of turns together.
const MAX_REPORTS: usize = 20;
const MAX_INPUTS: usize = 6;
/// Up to this many characters a task or prompt is an answer ("yes, go on").
const SHORT_INPUT_CHARS: usize = 20;
const MAX_SO_FAR: usize = 6;
const MAX_NAME_CHARS: usize = 40;
const MAX_DONE: usize = 6;
const MAX_NEXT: usize = 2;
/// How much of the issue stands in for an `about` that couldn't be written.
const STAND_IN_CHARS: usize = 200;
const BETWEEN_REPORTS: &str = "\n\n---\n\n";

/// What says that a session works on an issue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The user dropped the issue on the session.
    Drop,
    /// A message from another session.
    Task,
    /// A prompt with words like "work on #803".
    Phrase,
    /// The session's folder is named for the issue.
    Folder,
    /// A prompt that names it in another way, or a message that names only
    /// the sender's own issue or one that another session has.
    #[default]
    Mention,
}

/// What a writer writes in one go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// The short name and what it's about.
    About,
    /// What's done and what's next.
    Done,
}

/// What the book wants done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Read these keys in order; `begin` and `answered` go around it.
    /// `under`: prefer an open sub-issue of this one, the sender's own, which
    /// is never what the session is to work on.
    LookUp { session: String, keys: Vec<String>, source: Source, under: Option<String> },
    Write { session: String, part: Part },
    /// Its `info` changed.
    Announce { session: String },
    /// Its agent is ready since `ready`, and was launched with issue `key`:
    /// see that it starts. (From the registry, not the book.)
    ExpectPickup { session: String, key: String, ready: tokio::time::Instant },
}

/// What a `LookUp` came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// This is what the session works on, under its short key.
    Issue(IssueDetails),
    /// The keys name the linked issue, which is still open.
    Stays,
    /// There is no such issue, or it's closed.
    Nothing,
    /// The tracker didn't answer. A task is then tried again (`retry`).
    Failed,
}

/// Who is above whom.
#[derive(Debug, Clone, Copy)]
pub struct Tree<'a> {
    pub sessions: &'a [SessionInfo],
}

impl Tree<'_> {
    /// `upper` is the parent of `id`, or that one's parent, and so on.
    fn is_above(&self, upper: &str, id: &str) -> bool {
        let parent = |id: &str| self.sessions.iter().find(|s| s.id == id).and_then(|s| s.parent.as_deref());
        // As many steps as there are sessions: a loop ends too.
        std::iter::successors(parent(id), |p| parent(p)).take(self.sessions.len()).any(|p| p == upper)
    }
}

/// A writer's answer; `name` and `about`, or `done` and `next`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    pub name: Option<String>,
    pub about: Option<String>,
    pub done: Vec<String>,
    pub next: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BriefBook {
    writer: BriefWriter,
    /// By session id.
    entries: BTreeMap<String, Entry>,
    /// `(id, at)` of the messages that counted already, as many as the log
    /// holds. Not only the last id: a log that was set aside counts from 0 again.
    counted: VecDeque<(u64, u64)>,
    /// Numbers the lookups, tasks and the user's decisions as they come.
    count: u64,
    /// See `take_linked`.
    #[serde(skip)]
    linked: Vec<String>,
}

/// What the book knows about one session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    issue: Option<Known>,
    suggestion: Option<Suggested>,
    /// Goes up with every link, switch and unlink. A writer's answer to an
    /// older one is about something else.
    generation: u64,
    /// Issues the user unlinked: its folder and mere mentions don't bring them back.
    unlinked: Vec<String>,
    /// Suggested issues the user dismissed. They can still be linked.
    dismissed: Vec<String>,
    /// The number (`BriefBook::count`) of the lookup or of the user's decision
    /// that last changed the link or the suggestion.
    decided: u64,
    /// The latest task that names an issue, until its lookup has an answer.
    task: Option<Asked>,
    /// The session that gave it its latest task.
    giver: Option<String>,
    /// It got a prompt since the last link; `inputs` has no short ones.
    prompted: bool,
    /// Tasks and prompts since the last link, oldest first.
    inputs: Vec<String>,
    /// One came that `about` doesn't cover yet.
    about_due: bool,
    /// Oldest first.
    reports: Vec<Said>,
    /// The last line in `reports` is a message that stands in for the end of
    /// the turn it was sent in. Over with that end, or with a prompt or task:
    /// after an Esc there is no end.
    messaged: bool,
    name: Option<String>,
    about: Option<String>,
    /// `about` is only the start of the issue or task, as writing it failed.
    stand_in: bool,
    done: Vec<String>,
    next: Vec<String>,
    written_at: Option<u64>,
    written_by: Option<BriefWriter>,
    /// Asked for and not answered yet.
    wanted: Parts,
    failed: Parts,
    /// A writer's run doesn't outlive rlyehd, so neither do these two.
    #[serde(skip)]
    writing: bool,
    /// Asked for since the run that goes on started: that one doesn't settle it.
    #[serde(skip)]
    again: Parts,
    not_picked_up: bool,
    questions: Vec<Question>,
}

/// An issue as last read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    issue: IssueRef,
    body: String,
    /// When that reading began.
    read_at: u64,
}

/// A suggested issue. Without a `source` (an older file), it only stays one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Suggested {
    #[serde(flatten)]
    known: Known,
    source: Source,
}

/// What a task's lookup asks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Asked {
    nr: u64,
    keys: Vec<String>,
    under: Option<String>,
    /// Its lookup doesn't outlive rlyehd.
    #[serde(skip)]
    running: bool,
}

/// A message to the giver or a session above, or the text at a turn's end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Said {
    text: String,
    at: u64,
    /// The brief shows it: a message, or the end of a turn without one.
    line: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Parts {
    about: bool,
    done: bool,
}

impl Parts {
    fn of(&mut self, part: Part) -> &mut bool {
        match part {
            Part::About => &mut self.about,
            Part::Done => &mut self.done,
        }
    }
}

impl Entry {
    fn open_issue(&self) -> Option<&IssueRef> {
        self.issue.as_ref().map(|k| &k.issue).filter(|i| i.open)
    }

    fn is_linked(&self, key: &str) -> bool {
        self.issue.as_ref().is_some_and(|k| k.issue.key == key)
    }

    fn is_suggested(&self, key: &str) -> bool {
        self.suggestion.as_ref().is_some_and(|s| s.known.issue.key == key)
    }

    /// The parts asked for and not answered yet. Without `Done` while Apple
    /// writes, which can't.
    fn unfinished(&self, writer: BriefWriter) -> impl Iterator<Item = Part> {
        let claude = writer == BriefWriter::Claude;
        [(self.wanted.about, Part::About), (self.wanted.done && claude, Part::Done)].into_iter().filter(|(w, _)| *w).map(|(_, p)| p)
    }

    fn has_brief(&self) -> bool {
        // What it said about an issue outlives the link.
        let said = !self.unlinked.is_empty() && !self.reports.is_empty();
        self.issue.is_some() || self.suggestion.is_some() || self.giver.is_some() || self.prompted || said
    }

    fn ask(&mut self, session: &str, part: Part) -> Action {
        *self.wanted.of(part) = true;
        *self.failed.of(part) = false;
        if self.writing {
            *self.again.of(part) = true;
        }
        if part == Part::About {
            self.about_due = false;
        }
        Action::Write { session: session.to_owned(), part }
    }

    /// Asks for `About` if no issue says what it's about, and a task or
    /// prompt came that it doesn't cover.
    fn ask_if_due(&mut self, session: &str) -> Vec<Action> {
        if self.issue.is_some() || !self.about_due {
            return vec![];
        }
        vec![self.ask(session, Part::About)]
    }

    /// What was written before stays. Without that, the start of the issue
    /// or task stands in for `about`.
    fn fail(&mut self, part: Part) {
        *self.failed.of(part) = true;
        if part == Part::About && (self.about.is_none() || self.stand_in) {
            let text = self.issue.as_ref().map_or_else(|| self.task_text(), |k| k.body.clone());
            self.about = Some(cut(text.trim(), STAND_IN_CHARS)).filter(|t| !t.is_empty());
            self.stand_in = true;
        }
    }

    /// Drops everything written so far, and what is being written.
    fn start_over(&mut self) {
        self.generation += 1;
        (self.name, self.about, self.written_at, self.written_by) = (None, None, None, None);
        self.stand_in = false;
        self.drop_done();
        (self.wanted, self.failed, self.again) = Default::default();
        (self.writing, self.not_picked_up) = (false, false);
    }

    /// So an old summary never stands beside newer reports.
    fn drop_done(&mut self) {
        self.done.clear();
        self.next.clear();
        (self.wanted.done, self.failed.done, self.again.done) = (false, false, false);
    }

    fn link(&mut self, session: &str, known: Known) -> Vec<Action> {
        self.unlinked.retain(|k| *k != known.issue.key);
        self.dismissed.retain(|k| *k != known.issue.key);
        self.issue = Some(known);
        self.suggestion = None;
        self.inputs.clear();
        self.reports.clear();
        (self.prompted, self.messaged) = (false, false);
        self.start_over();
        vec![self.ask(session, Part::About)]
    }

    /// The user doesn't want issue `key` here: a task that waits for its
    /// lookup doesn't bring it back. In its keys, a web address puts the
    /// project before the short key.
    fn refuse(&mut self, key: &str) {
        if let Some(t) = &mut self.task {
            t.keys.retain(|k| !k.ends_with(key));
        }
        self.task.take_if(|t| t.keys.is_empty());
    }

    /// Its reports stay, as they are still what the session said; what was
    /// written about the issue goes.
    fn unlink(&mut self, session: &str) -> Vec<Action> {
        self.issue = None;
        self.start_over();
        if self.inputs.is_empty() { vec![] } else { vec![self.ask(session, Part::About)] }
    }

    /// The session got a task or a prompt.
    fn got(&mut self, text: &str) {
        self.messaged = false;
        if text.trim().chars().count() > SHORT_INPUT_CHARS {
            self.inputs.push(text.to_owned());
            if self.inputs.len() > MAX_INPUTS {
                self.inputs.remove(0);
            }
            self.about_due = true;
        }
    }

    fn say(&mut self, text: &str, at: u64, line: bool) {
        self.reports.push(Said { text: text.to_owned(), at, line });
        if self.reports.len() > MAX_REPORTS {
            self.reports.remove(0);
        }
    }

    /// The tasks and prompts, taken together.
    fn task_text(&self) -> String {
        self.inputs.join("\n\n")
    }

    fn material(&self, part: Part, limit: usize) -> Option<String> {
        let text = match (part, &self.issue) {
            (Part::About, Some(k)) => format!("{}\n\n{}", k.issue.title, k.body),
            (Part::About, None) => self.task_text(),
            (Part::Done, _) => self.newest_reports(limit),
        };
        let text = text.trim();
        (!text.is_empty()).then(|| cut(text, limit))
    }

    /// The newest reports that fit `limit` characters, oldest first; at
    /// least the newest, even if it doesn't.
    fn newest_reports(&self, limit: usize) -> String {
        let mut size = 0;
        let fit = self.reports.iter().rev().take_while(|r| {
            let between = if size == 0 { 0 } else { BETWEEN_REPORTS.chars().count() };
            size += between + r.text.chars().count();
            size <= limit
        });
        let from = self.reports.len() - fit.count().max(1).min(self.reports.len());
        self.reports[from..].iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(BETWEEN_REPORTS)
    }

    fn info(&self, session: &str, writer: BriefWriter) -> BriefInfo {
        let mut so_far: Vec<Report> = vec![];
        for r in self.reports.iter().filter(|r| r.line) {
            if let Some(text) = headline(&r.text).filter(|t| so_far.last().is_none_or(|l| l.text != *t)) {
                so_far.push(Report { text, at: r.at });
            }
        }
        so_far.reverse();
        so_far.truncate(MAX_SO_FAR);
        let shown = self.reports.iter().rfind(|r| r.line);
        BriefInfo {
            session: session.to_owned(),
            issue: self.issue.as_ref().map(|k| k.issue.clone()),
            suggestion: self.suggestion.as_ref().map(|s| Suggestion { issue: s.known.issue.clone(), switch: self.open_issue().is_some() }),
            name: self.name.clone(),
            about: self.about.clone(),
            done: self.done.clone(),
            next: self.next.clone(),
            report: shown.map(|r| Report { text: r.text.clone(), at: r.at }),
            so_far,
            questions: self.questions.clone(),
            writing: self.writing || self.unfinished(writer).next().is_some(),
            failed: self.failed.about || self.failed.done,
            not_picked_up: self.not_picked_up,
            written_at: self.written_at,
            written_by: self.written_by,
        }
    }
}

fn look_up(session: &str, keys: Vec<String>, source: Source, under: Option<String>) -> Vec<Action> {
    if keys.is_empty() {
        return vec![];
    }
    vec![Action::LookUp { session: session.to_owned(), keys, source, under }]
}

/// A writer's text as one line; None if there's nothing in it.
pub(crate) fn tidy(s: &str) -> Option<String> {
    let s = clean_text(s).split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

fn points(list: &[String], max: usize) -> Vec<String> {
    list.iter().filter_map(|p| tidy(p)).take(max).collect()
}

impl BriefBook {
    /// Applies `f` to the entry of `id` and announces it if that changed its
    /// brief. An entry with nothing in it isn't kept.
    fn change(&mut self, id: &str, f: impl FnOnce(&mut Entry) -> Vec<Action>) -> Vec<Action> {
        let before = self.info(id);
        let entry = self.entries.entry(id.to_owned()).or_default();
        let mut actions = f(entry);
        if *entry == Entry::default() {
            self.entries.remove(id);
        }
        if self.info(id) != before {
            actions.push(Action::Announce { session: id.to_owned() });
        }
        actions
    }

    /// The sessions for which somebody chose another issue since the last
    /// call. Not those that got one by a message or a folder, or as theirs was
    /// closed: that happens while a finished session helps to clean up, too.
    pub fn take_linked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.linked)
    }

    /// The user sent `text` to the session, maybe in the middle of a turn.
    pub fn prompt(&mut self, id: &str, text: &str, mentions: &[Mention]) -> Vec<Action> {
        let nr = self.next();
        self.change(id, |e| {
            e.not_picked_up = false;
            if mentions.iter().any(|m| m.phrase && e.is_linked(&m.key)) {
                // What a drop types. It must not bring the issue back into
                // the brief once that is unlinked.
                e.messaged = false;
                // The user says that it stays on its issue: whatever named
                // another one is older.
                (e.suggestion, e.task, e.decided) = (None, None, nr);
            } else {
                e.prompted = true;
                e.got(text);
            }
            let phrases: Vec<String> = mentions.iter().filter(|m| m.phrase).map(|m| m.key.clone()).collect();
            let look_ups = if !phrases.is_empty() {
                look_up(id, phrases, Source::Phrase, None)
            } else if e.open_issue().is_none() {
                let refused = |k: &String| e.unlinked.contains(k) || e.dismissed.contains(k);
                let keys = mentions.iter().map(|m| m.key.clone()).filter(|k| !refused(k)).collect();
                look_up(id, keys, Source::Mention, None)
            } else {
                vec![]
            };
            // Later prompts wait for the turn's end.
            if look_ups.is_empty() && e.about.is_none() { e.ask_if_due(id) } else { look_ups }
        })
    }

    /// A message between two sessions: a report to a session above the
    /// sender, or to the one that gave it its latest task; else a task. The
    /// log announces a message up to twice; it counts once.
    pub fn message(&mut self, m: &MessageInfo, mentions: &[Mention], tree: &Tree) -> Vec<Action> {
        let (Some(from), Some(to)) = (m.from.as_deref(), m.to.as_deref()) else {
            return vec![];
        };
        if self.counted.contains(&(m.id, m.at)) {
            return vec![];
        }
        self.counted.push_back((m.id, m.at));
        if self.counted.len() > MAX_MESSAGES {
            self.counted.pop_front();
        }
        let sender = self.entries.get(from);
        let to_giver = sender.is_some_and(|e| e.giver.as_deref() == Some(to));
        if to_giver || tree.is_above(to, from) {
            let writer = self.writer;
            return self.change(from, |e| {
                if e.messaged {
                    // The last one of a turn stands in for it.
                    if let Some(r) = e.reports.iter_mut().rfind(|r| r.line) {
                        r.line = false;
                    }
                }
                e.say(&m.text, m.at, true);
                e.messaged = true;
                if writer == BriefWriter::Apple {
                    e.drop_done();
                }
                vec![]
            });
        }
        let under = sender.and_then(|e| e.issue.as_ref()).map(|k| k.issue.key.clone());
        let keys: Vec<String> = mentions.iter().map(|m| m.key.clone()).collect();
        let nr = self.next();
        self.change(to, |e| {
            e.giver = Some(from.to_owned());
            e.got(&m.text);
            if !keys.is_empty() {
                e.task = Some(Asked { nr, keys: keys.clone(), under: under.clone(), running: true });
            }
            let look_ups = look_up(to, keys, Source::Task, under);
            if look_ups.is_empty() { e.ask_if_due(to) } else { look_ups }
        })
    }

    /// The session sent a message that stands in for the end of the turn it
    /// was sent in, and that turn goes on: its end, even without a text,
    /// changes the book (`report`).
    pub fn has_open_message(&self, id: &str) -> bool {
        self.entries.get(id).is_some_and(|e| e.messaged)
    }

    /// The text at the end of a turn. A blank one only says that it ended.
    pub fn report(&mut self, id: &str, text: &str, now: u64) -> Vec<Action> {
        let writer = self.writer;
        self.change(id, |e| {
            let line = !std::mem::take(&mut e.messaged);
            if text.trim().is_empty() {
                return vec![];
            }
            e.say(text, now, line);
            let mut actions = e.ask_if_due(id);
            match writer {
                BriefWriter::Apple => e.drop_done(),
                BriefWriter::Claude if e.has_brief() => actions.push(e.ask(id, Part::Done)),
                BriefWriter::Claude => {}
            }
            actions
        })
    }

    /// The session is in a folder named for issue `key` (None: for no issue).
    pub fn folder(&self, id: &str, key: Option<&str>) -> Vec<Action> {
        let Some(key) = key else {
            return vec![];
        };
        // Every `cd` in the folder names the issue again. One that is only
        // suggested, or was dismissed, is settled beside another open one;
        // else this links it.
        let settled = |e: &Entry| {
            let suggested = e.is_suggested(key) || e.dismissed.iter().any(|k| k == key);
            e.unlinked.iter().any(|k| k == key) || e.open_issue().is_some_and(|i| i.key == key || suggested)
        };
        if self.entries.get(id).is_some_and(settled) {
            return vec![];
        }
        look_up(id, vec![key.to_owned()], Source::Folder, None)
    }

    /// What the session asks the user; empty: nothing any more.
    pub fn questions(&mut self, id: &str, q: Vec<Question>) -> Vec<Action> {
        self.change(id, |e| {
            e.questions = q;
            vec![]
        })
    }

    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// A `LookUp` starts; hand the number to `answered`.
    pub fn begin(&mut self, id: &str, source: Source, keys: &[String]) -> u64 {
        match self.entries.get(id).and_then(|e| e.task.as_ref()).filter(|t| source == Source::Task && t.keys == keys) {
            Some(task) => task.nr,
            None => self.next(),
        }
    }

    /// The answer to lookup `nr`, whose reading began at `at`. It changes
    /// nothing if something newer has changed the link or the suggestion:
    /// another lookup or the user. A task is then looked up once more
    /// (`retry`), unless that replaced it.
    pub fn answered(&mut self, id: &str, nr: u64, source: Source, answer: Answer, at: u64) -> Vec<Action> {
        let late = self.entries.get(id).is_some_and(|e| e.decided > nr);
        // What a lookup may change: the link, and the suggestion.
        let standing = |b: &BriefBook| {
            let e = b.entries.get(id);
            (e.map_or(0, |e| e.generation), e.and_then(|e| e.suggestion.as_ref()).map(|s| (s.known.issue.key.clone(), s.source)))
        };
        let before = standing(self);
        let failed = late || answer == Answer::Failed;
        let actions = match answer {
            Answer::Issue(d) if !late => self.found(id, source, Some(d), at),
            Answer::Stays if !late && matches!(source, Source::Task | Source::Phrase) => self.change(id, |e| {
                e.suggestion = None;
                vec![]
            }),
            // Without a link, `About` may be due.
            _ => self.found(id, source, None, at),
        };
        let changed = standing(self) != before;
        if let Some(e) = self.entries.get_mut(id) {
            if changed {
                e.decided = nr;
            }
            // What the user says to work on replaces an older task.
            let replaced = |t: &Asked| t.nr < nr && changed && source == Source::Phrase;
            e.task.take_if(|t| replaced(t) || (t.nr == nr && !failed));
            if let Some(t) = e.task.as_mut().filter(|t| t.nr == nr) {
                t.running = false;
            }
        }
        actions
    }

    /// The session's latest task, if its lookup had no answer: to be looked
    /// up again, as `(keys, under)` of a `LookUp`.
    pub fn retry(&mut self, id: &str) -> Option<(Vec<String>, Option<String>)> {
        let nr = self.count + 1;
        let task = self.entries.get_mut(id)?.task.as_mut().filter(|t| !t.running)?;
        (task.nr, task.running) = (nr, true);
        self.count = nr;
        Some((task.keys.clone(), task.under.clone()))
    }

    /// The user has decided about the session's issue: what is being looked
    /// up is older than that.
    fn decide(&mut self, id: &str) {
        let nr = self.next();
        if let Some(e) = self.entries.get_mut(id) {
            e.decided = nr;
        }
    }

    /// `source` names this issue, read at `now`; or none (any more). Links or
    /// suggests it, or does neither; without a linked issue, `About` is
    /// then due.
    pub fn found(&mut self, id: &str, source: Source, issue: Option<IssueDetails>, now: u64) -> Vec<Action> {
        let known = issue.filter(|d| d.issue.open).map(|d| Known { issue: d.issue, body: d.body, read_at: now });
        let had = self.issue(id).map(|i| i.key.clone());
        let actions = self.change(id, |e| {
            // Refused: looked up before that, or by its full address. Without
            // an open issue, a dismissed one is still linked.
            let refused = |k: &Known| {
                let has = |list: &[String]| list.contains(&k.issue.key);
                let suggests = source == Source::Mention || (e.open_issue().is_some() && matches!(source, Source::Task | Source::Folder));
                (matches!(source, Source::Folder | Source::Mention) && has(&e.unlinked)) || (suggests && has(&e.dismissed))
            };
            let Some(known) = known.filter(|k| !refused(k)) else {
                return e.ask_if_due(id);
            };
            match (e.open_issue(), source) {
                (Some(i), _) if i.key == known.issue.key => {}
                (Some(_), Source::Mention) => {}
                (Some(_), Source::Task | Source::Phrase | Source::Folder) | (None, Source::Mention) => {
                    e.suggestion = Some(Suggested { known, source });
                }
                (Some(_), Source::Drop) | (None, _) => return e.link(id, known),
            }
            e.ask_if_due(id)
        });
        if matches!(source, Source::Drop | Source::Phrase) {
            self.note_linked(id, had);
        }
        if source == Source::Drop {
            self.decide(id);
            if let Some(e) = self.entries.get_mut(id) {
                e.task = None;
            }
        }
        actions
    }

    /// Issue `key` was read again, from `now` on, for the sessions of its
    /// workspace. Where that closes the linked issue, `take_over` is next.
    pub fn reread(&mut self, key: &str, issue: &IssueDetails, workspace_sessions: &[String], now: u64) -> Vec<Action> {
        let known = Known { issue: issue.issue.clone(), body: issue.body.clone(), read_at: now };
        // Not over what was read later.
        let is_it = |k: &Known| k.issue.key == key && k.read_at <= now;
        let mut actions = vec![];
        for id in workspace_sessions {
            actions.extend(self.change(id, |e| {
                if let Some(s) = e.suggestion.as_mut().filter(|s| is_it(&s.known)) {
                    s.known = known.clone();
                }
                e.suggestion.take_if(|s| !s.known.issue.open);
                let Some(k) = e.issue.as_mut().filter(|k| is_it(k)) else {
                    return vec![];
                };
                let old = std::mem::replace(k, known.clone());
                let same_text = old.issue.title == known.issue.title && old.body == known.body;
                if same_text { vec![] } else { vec![e.ask(id, Part::About)] }
            }));
        }
        actions
    }

    /// If the session's linked issue is closed, the suggested one takes its
    /// place, unless it was only mentioned. `taken`: another session has it.
    /// Then a message or a folder only mentioned it, as it turns out.
    pub fn take_over(&mut self, id: &str, taken: bool) -> Vec<Action> {
        self.change(id, |e| {
            if e.issue.as_ref().is_none_or(|k| k.issue.open) {
                return vec![];
            }
            if let Some(s) = e.suggestion.as_mut().filter(|s| taken && s.source != Source::Phrase) {
                s.source = Source::Mention;
            }
            match e.suggestion.take_if(|s| s.source != Source::Mention) {
                Some(s) => e.link(id, s.known),
                None => vec![],
            }
        })
    }

    /// The complete list of the workspace's open issues, as of `at`: linked
    /// ones take their title and progress from it. Also returns the keys of
    /// those that aren't open or closed as the list has it, to be read again.
    pub fn listed(&mut self, issues: &[IssueInfo], workspace_sessions: &[String], at: u64) -> (Vec<Action>, Vec<String>) {
        let (mut actions, mut again) = (vec![], vec![]);
        for id in workspace_sessions {
            // What was read later knows better.
            let Some(linked) = self.entries.get(id).and_then(|e| e.issue.as_ref()).filter(|k| k.read_at <= at) else { continue };
            let key = linked.issue.key.clone();
            let listed = issues.iter().find(|i| i.key == key);
            if linked.issue.open != listed.is_some() && !again.contains(&key) {
                again.push(key);
            }
            let Some(now) = listed else { continue };
            actions.extend(self.change(id, |e| {
                let Some(k) = &mut e.issue else { return vec![] };
                k.issue.subs.clone_from(&now.subs);
                let old = std::mem::replace(&mut k.issue.title, now.title.clone());
                if old == now.title { vec![] } else { vec![e.ask(id, Part::About)] }
            }));
        }
        (actions, again)
    }

    /// The issue suggested for the session.
    pub fn suggestion(&self, id: &str) -> Option<&IssueRef> {
        self.entries.get(id)?.suggestion.as_ref().map(|s| &s.known.issue)
    }

    /// The issues in the session's brief, and when each was last read: the
    /// suggested one first, as it may take the place of the linked one.
    pub fn issues_shown(&self, id: &str) -> Vec<(String, u64)> {
        let shown = self.entries.get(id).into_iter().flat_map(|e| e.suggestion.iter().map(|s| &s.known).chain(&e.issue));
        shown.map(|k| (k.issue.key.clone(), k.read_at)).collect()
    }

    /// The session's linked issue, open or closed.
    pub fn issue(&self, id: &str) -> Option<&IssueRef> {
        self.entries.get(id)?.issue.as_ref().map(|k| &k.issue)
    }

    /// When the session's linked issue was last read.
    pub fn read_at(&self, id: &str) -> Option<u64> {
        self.entries.get(id)?.issue.as_ref().map(|k| k.read_at)
    }

    /// The user unlinks the issue.
    pub fn unlink(&mut self, id: &str) -> Vec<Action> {
        let actions = self.change(id, |e| {
            let Some(old) = &e.issue else {
                return vec![];
            };
            let key = old.issue.key.clone();
            e.refuse(&key);
            e.unlinked.push(key);
            e.unlink(id)
        });
        self.decide(id);
        actions
    }

    /// The session's issues come from somewhere else now: those it had mean
    /// nothing any more. An answer to a lookup from before comes too late.
    pub fn forget_issue(&mut self, id: &str) -> Vec<Action> {
        let actions = self.change(id, |e| {
            (e.suggestion, e.task) = (None, None);
            e.unlinked.clear();
            e.dismissed.clear();
            if e.issue.is_some() { e.unlink(id) } else { vec![] }
        });
        self.decide(id);
        actions
    }

    /// Issue `key` was dropped, but nothing could be typed. Unlike after
    /// `unlink`, its folder or a mention may bring it back.
    pub fn cancel_drop(&mut self, id: &str, key: &str) -> Vec<Action> {
        self.change(id, |e| if e.is_linked(key) { e.unlink(id) } else { vec![] })
    }

    /// What the book knows about a session with a linked issue, before a drop
    /// replaces that one; for `put_back_link`.
    pub fn link_before(&self, id: &str) -> Option<Entry> {
        self.entries.get(id).filter(|e| e.issue.is_some()).cloned()
    }

    /// The issue that replaced the one in `before` couldn't be typed: all is
    /// as it was, with what the session said and was told since.
    pub fn put_back_link(&mut self, id: &str, before: Entry) -> Vec<Action> {
        let writer = self.writer;
        self.change(id, |e| {
            let since = std::mem::replace(e, before);
            // What is being written is for neither of the two links.
            e.generation = since.generation + 1;
            (e.writing, e.again) = (false, Parts::default());
            (e.questions, e.giver) = (since.questions, since.giver);
            if let Some(t) = &mut e.task {
                // The drop has made its lookup's answer come too late.
                t.running = false;
            }
            e.task = since.task.or(e.task.take());
            e.suggestion = since.suggestion.or(e.suggestion.take());
            e.prompted |= since.prompted;
            for text in &since.inputs {
                e.got(text);
            }
            if !since.reports.is_empty() {
                if writer == BriefWriter::Apple {
                    e.drop_done();
                }
                e.wanted.done |= since.wanted.done;
                for r in since.reports {
                    e.say(&r.text, r.at, r.line);
                }
                e.messaged = since.messaged;
            }
            e.unfinished(writer).collect::<Vec<_>>().into_iter().map(|p| e.ask(id, p)).collect()
        })
    }

    /// The user accepts suggestion `key`, which was just read (None: it
    /// couldn't be). Links it, or drops it if it isn't open any more. By now
    /// another one may be suggested: that one stays.
    pub fn accept(&mut self, id: &str, key: &str, issue: Option<IssueDetails>, now: u64) -> Vec<Action> {
        if !self.entries.get(id).is_some_and(|e| e.is_suggested(key)) {
            return vec![];
        }
        self.decide(id);
        let had = self.issue(id).map(|i| i.key.clone());
        let actions = self.change(id, |e| {
            e.suggestion = None;
            let Some(d) = issue.filter(|d| d.issue.open) else { return vec![] };
            e.task = None;
            e.link(id, Known { issue: d.issue, body: d.body, read_at: now })
        });
        self.note_linked(id, had);
        actions
    }

    /// Issue `had` was the linked one before somebody chose.
    fn note_linked(&mut self, id: &str, had: Option<String>) {
        let has = self.issue(id).map(|i| i.key.clone());
        if has.is_some() && has != had {
            self.linked.push(id.to_owned());
        }
    }

    /// The session doesn't work on the suggested issue, says the user.
    pub fn dismiss(&mut self, id: &str) -> Vec<Action> {
        let Some(key) = self.suggestion(id).map(|i| i.key.clone()) else {
            return vec![];
        };
        self.decide(id);
        self.change(id, |e| {
            e.suggestion = None;
            e.refuse(&key);
            if !e.dismissed.contains(&key) {
                e.dismissed.push(key);
            }
            vec![]
        })
    }

    /// Whether the session started on the issue that was typed into it.
    pub fn picked_up(&mut self, id: &str, yes: bool) -> Vec<Action> {
        self.change(id, |e| {
            // It may have been unlinked meanwhile.
            e.not_picked_up = !yes && e.issue.is_some();
            vec![]
        })
    }

    /// The user wants everything written anew.
    pub fn refresh(&mut self, id: &str) -> Vec<Action> {
        let writer = self.writer;
        self.change(id, |e| {
            let mut parts = vec![Part::About];
            match writer {
                BriefWriter::Apple => e.drop_done(),
                BriefWriter::Claude => parts.push(Part::Done),
            }
            parts.retain(|p| e.has_brief() && e.material(*p, 1).is_some());
            parts.into_iter().map(|p| e.ask(id, p)).collect()
        })
    }

    /// What the writer gets, at most `limit` characters. None: there is
    /// nothing to write from, so don't start.
    pub fn material(&self, id: &str, part: Part, limit: usize) -> Option<String> {
        self.entries.get(id)?.material(part, limit)
    }

    /// A writer starts on the session's brief; hand the number to `written`.
    pub fn started(&mut self, id: &str) -> (u64, Vec<Action>) {
        let Some(generation) = self.entries.get(id).map(|e| e.generation) else {
            return (0, vec![]);
        };
        let actions = self.change(id, |e| {
            (e.writing, e.again) = (true, Parts::default());
            vec![]
        });
        (generation, actions)
    }

    /// The writer's answer. It's dropped if the session's issue changed since
    /// `started` gave `generation`, and if nobody wants the part any more
    /// (only an `Action::Write` of this book makes one wanted).
    pub fn written(&mut self, id: &str, part: Part, generation: u64, r: Result<Written, ()>, by: BriefWriter, now: u64) -> Vec<Action> {
        self.change(id, |e| {
            if e.generation != generation {
                return vec![];
            }
            e.writing = false;
            let again = std::mem::take(e.again.of(part));
            if !std::mem::replace(e.wanted.of(part), again) {
                return vec![];
            }
            if part == Part::Done && by == BriefWriter::Apple {
                // It was asked of Claude before the user switched to Apple,
                // which doesn't write this part.
                e.drop_done();
                return vec![];
            }
            let about = r.as_ref().ok().and_then(|w| w.about.as_deref()).and_then(tidy);
            // An `About` without a text is no answer.
            let Some(w) = r.ok().filter(|_| part == Part::Done || about.is_some()) else {
                e.fail(part);
                return vec![];
            };
            match part {
                Part::About => {
                    e.name = w.name.as_deref().and_then(tidy).map(|n| cut(&n, MAX_NAME_CHARS)).or(e.name.take());
                    (e.about, e.stand_in) = (about, false);
                }
                Part::Done => (e.done, e.next) = (points(&w.done, MAX_DONE), points(&w.next, MAX_NEXT)),
            }
            (e.written_at, e.written_by) = (Some(now), Some(by));
            *e.failed.of(part) = false;
            vec![]
        })
    }

    /// The run that `started` gave `generation` ended without an answer, as
    /// the writer isn't available. That's no failure, and `part` stays
    /// wanted; there is nothing to change about it here.
    pub fn put_back(&mut self, id: &str, _part: Part, generation: u64) -> Vec<Action> {
        self.change(id, |e| {
            if e.generation == generation {
                e.writing = false;
            }
            vec![]
        })
    }

    /// The parts asked for and not answered yet, to ask again after a
    /// restart. Without `Done` while Apple writes, which can't.
    pub fn unfinished(&self) -> Vec<(String, Part)> {
        self.entries.iter().flat_map(|(id, e)| e.unfinished(self.writer).map(|p| (id.clone(), p))).collect()
    }

    /// The session's brief; None if it has no issue, task, prompt or
    /// suggestion, and no reports kept from an unlinked issue.
    pub fn info(&self, id: &str) -> Option<BriefInfo> {
        self.entries.get(id).filter(|e| e.has_brief()).map(|e| e.info(id, self.writer))
    }

    pub fn all(&self) -> Vec<BriefInfo> {
        self.entries.keys().filter_map(|id| self.info(id)).collect()
    }

    /// True if the book knew something about the session.
    pub fn remove(&mut self, id: &str) -> bool {
        self.entries.remove(id).is_some()
    }

    pub fn keep_only(&mut self, ids: &[String]) {
        self.entries.retain(|id, _| ids.contains(id));
    }

    pub fn writer(&self) -> BriefWriter {
        self.writer
    }

    /// True if it wasn't `w` before. Briefs change only when they are next written.
    pub fn set_writer(&mut self, w: BriefWriter) -> bool {
        std::mem::replace(&mut self.writer, w) != w
    }

    /// As `MessageLog::load`: with a warning, the file was moved aside, or
    /// it's still in place and the caller must not save over it.
    pub fn load(path: &Path) -> (BriefBook, Option<String>) {
        crate::store::load_or_set_aside(
            path,
            "briefs",
            |why, name| format!("The saved briefs couldn't be read ({why}). They were moved to {name}, and the briefs started empty."),
            |why| format!("The saved briefs couldn't be read ({why}) and were left as they are. New briefs aren't saved until cthux restarts."),
        )
    }

    /// Atomic, and readable by the user only.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::store::write_durable_private(path, &serde_json::to_vec(self).expect("briefs serialize"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cthux_proto::{Agent, IssueRef, SessionState, Suggestion};

    const T: u64 = 1_000;

    fn issue(n: u32) -> IssueDetails {
        IssueDetails {
            issue: IssueRef {
                key: format!("#{n}"),
                title: format!("Issue {n}"),
                url: format!("https://github.com/o/r/issues/{n}"),
                open: true,
                subs: None,
            },
            body: format!("What {n} needs."),
            parent: None,
        }
    }

    fn closed(n: u32) -> IssueDetails {
        let mut d = issue(n);
        d.issue.open = false;
        d
    }

    fn mention(key: &str) -> Mention {
        Mention { key: key.into(), phrase: false }
    }

    fn phrase(key: &str) -> Mention {
        Mention { key: key.into(), phrase: true }
    }

    fn session(id: &str, parent: Option<&str>) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            name: id.into(),
            agent: Agent::Claude,
            cwd: "/w".into(),
            state: SessionState::Working,
            socket: "/s".into(),
            agent_session_id: None,
            workspace: None,
            parent: parent.map(Into::into),
            position: None,
            done: false,
            title: None,
            agent_cwd: None,
            activity: None,
            running: None,
            agent_session_cwd: None,
            created_at: None,
            question: None,
            orchestrator: false,
            answers: false,
            told: None,
            prompted: None,
            run: 0,
            instructions: None,
            instructions_hash: None,
            asked: vec![],
            pulls: vec![],
            waiting_since: None,
            dialog: 0,
            clashes: vec![],
            notice: false,
            dialogs: 0,
            dialogs_background: 0,
            dialogs_in_terminal: 0,
        }
    }

    fn msg(id: u64, from: &str, to: &str, text: &str) -> MessageInfo {
        MessageInfo {
            id,
            from: Some(from.into()),
            from_name: from.into(),
            to: Some(to.into()),
            to_name: to.into(),
            text: text.into(),
            summary: None,
            at: T + id,
            read: false,
        }
    }

    fn announce(id: &str) -> Action {
        Action::Announce { session: id.into() }
    }

    fn write(id: &str, part: Part) -> Action {
        Action::Write { session: id.into(), part }
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    fn look_up(id: &str, keys: &[&str], source: Source) -> Action {
        Action::LookUp { session: id.into(), keys: keys.iter().map(|k| k.to_string()).collect(), source, under: None }
    }

    /// Session `a`, linked to #`n`, nothing left to write.
    fn linked(n: u32) -> BriefBook {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(n)), T);
        finish(&mut b, Part::About, about("Name", "About it."));
        b
    }

    fn about(name: &str, about: &str) -> Written {
        Written { name: Some(name.into()), about: Some(about.into()), ..Written::default() }
    }

    fn done(points: &[&str], next: &[&str]) -> Written {
        let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Written { done: own(points), next: own(next), ..Written::default() }
    }

    /// One whole run of the writer for session `a`.
    fn finish(b: &mut BriefBook, part: Part, w: Written) -> Vec<Action> {
        let (generation, _) = b.started("a");
        let by = b.writer();
        b.written("a", part, generation, Ok(w), by, T)
    }

    fn info(b: &BriefBook) -> BriefInfo {
        b.info("a").expect("a brief")
    }

    fn key(b: &BriefBook) -> Option<String> {
        b.info("a").and_then(|i| i.issue).map(|i| i.key)
    }

    fn so_far(b: &BriefBook) -> Vec<String> {
        info(b).so_far.into_iter().map(|r| r.text).collect()
    }

    fn tree_of_two() -> Vec<SessionInfo> {
        vec![session("main", None), session("a", Some("main"))]
    }

    // Which issue

    #[test]
    fn only_a_chosen_issue_counts_as_new_work() {
        use Source::{Drop, Folder, Phrase, Task};
        let after_merge = || {
            let mut b = linked(1);
            b.take_linked();
            b.reread("#1", &closed(1), &["a".into()], T);
            b
        };
        for (source, counts) in [(Drop, true), (Phrase, true), (Task, false), (Folder, false)] {
            let mut b = after_merge();
            b.found("a", source, Some(issue(2)), T);
            assert_eq!(key(&b).as_deref(), Some("#2"), "{source:?}");
            assert_eq!(b.take_linked().len(), usize::from(counts), "{source:?}");
            b.found("a", source, Some(issue(2)), T);
            assert!(b.take_linked().is_empty(), "{source:?}: the same again");
        }
        // One suggested before the merge takes over by itself, or is accepted.
        for accepted in [false, true] {
            let mut b = linked(1);
            b.take_linked();
            b.found("a", Task, Some(issue(2)), T);
            b.reread("#1", &closed(1), &["a".into()], T);
            if accepted {
                b.accept("a", "#2", Some(issue(2)), T);
            } else {
                b.take_over("a", false);
            }
            assert_eq!(key(&b).as_deref(), Some("#2"));
            assert_eq!(b.take_linked().len(), usize::from(accepted));
        }
    }

    #[test]
    fn linking_table() {
        use Source::{Folder, Mention, Phrase, Task};
        let unlinked = BriefBook::default;
        let with_closed = || {
            let mut b = linked(1);
            b.reread("#1", &closed(1), &["a".into()], T);
            b
        };
        let links = |b: &mut BriefBook, source| {
            assert_eq!(b.found("a", source, Some(issue(2)), T), [write("a", Part::About), announce("a")], "{source:?}");
            assert_eq!((key(b).as_deref(), info(b).suggestion), (Some("#2"), None), "{source:?}");
        };
        let suggests = |b: &mut BriefBook, source, switch| {
            let before = key(b);
            assert_eq!(b.found("a", source, Some(issue(2)), T), [announce("a")], "{source:?}");
            assert_eq!(info(b).suggestion, Some(Suggestion { issue: issue(2).issue, switch }), "{source:?}");
            assert_eq!(key(b), before, "{source:?}");
        };
        // Nothing linked, or a closed issue.
        for source in [Source::Drop, Task, Phrase, Folder] {
            links(&mut unlinked(), source);
            links(&mut with_closed(), source);
        }
        suggests(&mut unlinked(), Mention, false);
        suggests(&mut with_closed(), Mention, false);
        // The same issue.
        for source in [Task, Phrase, Folder, Mention] {
            assert_eq!(linked(2).found("a", source, Some(issue(2)), T), [], "{source:?}");
        }
        // Another open issue.
        links(&mut linked(1), Source::Drop);
        for source in [Task, Phrase, Folder] {
            suggests(&mut linked(1), source, true);
        }
        let mut b = linked(1);
        assert_eq!(b.found("a", Mention, Some(issue(2)), T), []);
        assert_eq!((key(&b).as_deref(), info(&b).suggestion), (Some("#1"), None));
    }

    #[test]
    fn a_closed_or_missing_issue_changes_nothing() {
        for source in [Source::Drop, Source::Task, Source::Phrase, Source::Folder, Source::Mention] {
            for found in [None, Some(closed(2))] {
                assert_eq!(BriefBook::default().found("a", source, found.clone(), T), []);
                let mut b = linked(1);
                let before = info(&b);
                assert_eq!(b.found("a", source, found, T), []);
                assert_eq!(info(&b), before);
            }
        }
    }

    #[test]
    fn a_reopened_issue_starts_again() {
        let mut b = linked(1);
        b.reread("#1", &closed(1), &["a".into()], T);
        assert!(!info(&b).issue.unwrap().open);
        assert_eq!(b.found("a", Source::Drop, Some(issue(1)), T), [write("a", Part::About), announce("a")]);
        assert!(info(&b).issue.unwrap().open);
    }

    #[test]
    fn a_prompt_looks_up_what_it_names() {
        let mut b = BriefBook::default();
        assert_eq!(
            b.prompt("a", "look at #5 and o/r", &[mention("#5"), mention("o/r#6")]),
            [look_up("a", &["#5", "o/r#6"], Source::Mention), announce("a")]
        );
        assert_eq!(b.prompt("a", "see #5, work on #7", &[mention("#5"), phrase("#7")]), [look_up("a", &["#7"], Source::Phrase)]);
        // With an open issue only the working phrase counts.
        let mut b = linked(1);
        assert_eq!(b.prompt("a", "like #5", &[mention("#5")]), []);
        assert_eq!(b.prompt("a", "work on #7", &[phrase("#7")]), [look_up("a", &["#7"], Source::Phrase)]);
        b.reread("#1", &closed(1), &["a".into()], T);
        assert_eq!(b.prompt("a", "like #5", &[mention("#5")]), [look_up("a", &["#5"], Source::Mention)]);
    }

    #[test]
    fn a_folder_names_its_issue() {
        let mut b = BriefBook::default();
        assert_eq!(b.folder("a", None), []);
        assert_eq!(b.folder("a", Some("#803")), [look_up("a", &["#803"], Source::Folder)]);
        assert_eq!(b.found("a", Source::Folder, Some(issue(803)), T), [write("a", Part::About), announce("a")]);
        // Every `cd` inside it says so again.
        assert_eq!(b.folder("a", Some("#803")), []);
        assert_eq!(b.folder("a", Some("#804")), [look_up("a", &["#804"], Source::Folder)]);
        b.found("a", Source::Folder, Some(issue(804)), T);
        assert_eq!(b.folder("a", Some("#804")), [], "suggested already");
        // Its folder links what a prompt only suggested.
        let mut b = BriefBook::default();
        b.found("a", Source::Mention, Some(issue(803)), T);
        assert_eq!(b.folder("a", Some("#803")), [look_up("a", &["#803"], Source::Folder)]);
        b.found("a", Source::Folder, Some(issue(803)), T);
        assert_eq!(key(&b).as_deref(), Some("#803"));
    }

    #[test]
    fn unlink_sticks_for_the_folder() {
        let mut b = linked(803);
        b.unlink("a");
        assert_eq!(b.folder("a", Some("#803")), []);
        assert_eq!(b.found("a", Source::Folder, Some(issue(803)), T), [], "looked up before the unlink");
        assert_eq!(b.prompt("a", "#803?", &[mention("#803")]), [announce("a")], "the brief of the prompt, no lookup");
        assert_eq!(b.prompt("a", "#803, #9", &[mention("#803"), mention("#9")]), [look_up("a", &["#9"], Source::Mention)]);
        assert_eq!(b.found("a", Source::Mention, Some(issue(803)), T), [], "a full address was looked up");
        assert_eq!(b.prompt("a", "work on #803", &[phrase("#803")]), [look_up("a", &["#803"], Source::Phrase)]);
        b.found("a", Source::Phrase, Some(issue(803)), T);
        assert_eq!(key(&b).as_deref(), Some("#803"));
        // Linked by another source, so it's forgotten.
        b.reread("#803", &closed(803), &["a".into()], T);
        assert_eq!(b.folder("a", Some("#803")), [look_up("a", &["#803"], Source::Folder)]);
    }

    #[test]
    fn a_new_link_starts_a_new_brief() {
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.prompt("a", "Use the green from the palette", &[]);
        b.report("a", "The hero is done.", T);
        finish(&mut b, Part::Done, done(&["Hero"], &["Cards"]));
        b.found("a", Source::Task, Some(issue(2)), T);
        assert!(info(&b).suggestion.is_some_and(|s| s.switch));
        assert_eq!(b.accept("a", "#2", Some(issue(2)), T), [write("a", Part::About), announce("a")]);
        assert_eq!(info(&b), BriefInfo { session: "a".into(), issue: Some(issue(2).issue), writing: true, ..BriefInfo::default() });
        assert_eq!(b.material("a", Part::Done, 9_000), None);
        assert_eq!(b.accept("a", "#2", Some(issue(2)), T), [], "nothing left to accept");
        // The prompts are gone too.
        b.unlink("a");
        assert_eq!(b.info("a"), None);
    }

    #[test]
    fn a_suggestion_takes_over_from_a_closed_issue() {
        let here = ["a".to_string(), "b".into()];
        for source in [Source::Task, Source::Phrase, Source::Folder] {
            let mut b = linked(1);
            b.found("a", source, Some(issue(2)), T);
            assert!(info(&b).suggestion.unwrap().switch);
            assert_eq!(b.take_over("a", false), [], "still open");
            b.reread("#1", &closed(1), &here, T);
            assert_eq!(b.take_over("a", false), [write("a", Part::About), announce("a")], "{source:?}");
            assert_eq!((key(&b).as_deref(), info(&b).suggestion), (Some("#2"), None), "{source:?}");
        }
        // One that was only mentioned stays a suggestion.
        let mut b = linked(1);
        b.reread("#1", &closed(1), &here, T);
        b.found("a", Source::Mention, Some(issue(2)), T);
        assert_eq!(b.take_over("a", false), []);
        assert_eq!(info(&b).suggestion, Some(Suggestion { issue: issue(2).issue, switch: false }));
        assert_eq!(key(&b).as_deref(), Some("#1"));
        // Closed since: there's nothing to link any more.
        assert_eq!(b.reread("#2", &closed(2), &here, T), [announce("a")]);
        assert_eq!(info(&b).suggestion, None);
        assert_eq!(b.take_over("a", false), []);
        // One that another session has stays a suggestion, also once nobody
        // has it, unless the user said to work on it.
        for source in [Source::Task, Source::Phrase, Source::Folder] {
            let mut b = linked(1);
            b.found("a", source, Some(issue(2)), T);
            b.reread("#1", &closed(1), &here, T);
            b.take_over("a", true);
            b.take_over("a", false);
            let now = if source == Source::Phrase { ("#2", false) } else { ("#1", true) };
            assert_eq!((key(&b).as_deref(), info(&b).suggestion.is_some()), (Some(now.0), now.1), "{source:?}");
        }
    }

    #[test]
    fn accepting_takes_what_was_read() {
        let suggested = || {
            let mut b = linked(1);
            b.found("a", Source::Task, Some(issue(2)), T);
            b
        };
        let mut b = suggested();
        let now = IssueDetails { body: "New.".into(), ..issue(2) };
        assert_eq!(b.accept("a", "#2", Some(now), T), [write("a", Part::About), announce("a")]);
        assert_eq!(b.material("a", Part::About, 100).as_deref(), Some("Issue 2\n\nNew."));
        for gone in [None, Some(closed(2))] {
            let mut b = suggested();
            assert_eq!(b.accept("a", "#2", gone, T), [announce("a")]);
            assert_eq!((key(&b).as_deref(), info(&b).suggestion), (Some("#1"), None));
        }
        // Another one is suggested by the time it's read.
        let mut b = suggested();
        b.found("a", Source::Task, Some(issue(3)), T);
        assert_eq!(b.accept("a", "#2", Some(issue(2)), T), []);
        assert_eq!((key(&b).as_deref(), info(&b).suggestion.unwrap().issue.key.as_str()), (Some("#1"), "#3"));
    }

    #[test]
    fn dismissed_is_not_suggested_again() {
        use Source::{Folder, Mention, Phrase, Task};
        let dismissed = |mut b: BriefBook, source| {
            b.found("a", source, Some(issue(2)), T);
            assert_eq!(b.dismiss("a"), [announce("a")], "{source:?}");
            assert_eq!(b.dismiss("a"), [], "nothing left to dismiss");
            b
        };
        for source in [Task, Folder] {
            let mut b = dismissed(linked(1), source);
            assert_eq!(b.folder("a", Some("#2")), [], "no lookup");
            for again in [Task, Folder] {
                assert_eq!(b.found("a", again, Some(issue(2)), T), [], "{again:?}");
            }
            // The user names it after all.
            assert_eq!(b.found("a", Phrase, Some(issue(2)), T), [announce("a")]);
            assert_eq!(info(&b).suggestion.unwrap().issue.key, "#2");
        }
        // The linked issue is closed, or gone.
        for source in [Task, Folder] {
            let mut b = dismissed(linked(1), Task);
            b.reread("#1", &closed(1), &["a".into()], T);
            assert_eq!(b.found("a", Mention, Some(issue(2)), T), []);
            assert_eq!(b.found("a", source, Some(issue(2)), T), [write("a", Part::About), announce("a")]);
            let mut b = dismissed(linked(1), Task);
            b.unlink("a");
            assert_eq!(b.folder("a", Some("#2")).len(), 1);
            b.found("a", source, Some(issue(2)), T);
            assert_eq!(key(&b).as_deref(), Some("#2"), "{source:?}");
            // Linked, so it's forgotten.
            b.found("a", Task, Some(issue(3)), T);
            b.accept("a", "#3", Some(issue(3)), T);
            assert_eq!(b.found("a", Task, Some(issue(2)), T), [announce("a")]);
        }
        // Only mentioned.
        let mut b = dismissed(BriefBook::default(), Mention);
        assert_eq!(b.info("a"), None);
        assert_eq!(b.prompt("a", "#2?", &[mention("#2")]), [announce("a")], "the brief of the prompt, no lookup");
        assert_eq!(b.found("a", Mention, Some(issue(2)), T), []);
        b.found("a", Source::Drop, Some(issue(2)), T);
        assert_eq!(key(&b).as_deref(), Some("#2"));
    }

    #[test]
    fn a_prompt_for_the_linked_issue_ends_a_suggestion() {
        let mut b = linked(1);
        b.found("a", Source::Folder, Some(issue(2)), T);
        b.prompt("a", "like #1", &[mention("#1")]);
        b.prompt("a", "work on #2", &[phrase("#2")]);
        assert!(info(&b).suggestion.is_some());
        b.prompt("a", "work on #1", &[phrase("#1")]);
        assert_eq!(info(&b).suggestion, None);
    }

    // Lookups that take a while

    #[test]
    fn the_newest_word_counts() {
        use Source::{Folder, Task};
        let found = |n| Answer::Issue(issue(n));
        // Two lookups at once: the older one answers last.
        let mut b = BriefBook::default();
        let (old, new) = (b.begin("a", Folder, &keys(&["#1"])), b.begin("a", Folder, &keys(&["#2"])));
        b.answered("a", new, Folder, found(2), T);
        assert_eq!(b.answered("a", old, Folder, found(1), T), []);
        assert_eq!((key(&b).as_deref(), info(&b).suggestion), (Some("#2"), None));
        // In order: the newer one is judged by what the older one linked.
        let mut b = BriefBook::default();
        let (old, new) = (b.begin("a", Folder, &keys(&["#1"])), b.begin("a", Folder, &keys(&["#2"])));
        b.answered("a", old, Folder, found(1), T);
        b.answered("a", new, Folder, found(2), T);
        assert_eq!((key(&b).as_deref(), info(&b).suggestion.unwrap().issue.key.as_str()), (Some("#1"), "#2"));
        // What the user does is newer than any lookup that runs.
        let acts: [&dyn Fn(&mut BriefBook); 4] = [
            &|b| drop(b.found("a", Source::Drop, Some(issue(3)), T)),
            &|b| drop(b.unlink("a")),
            &|b| drop(b.dismiss("a")),
            &|b| drop(b.accept("a", "#2", Some(issue(2)), T)),
        ];
        for (i, act) in acts.iter().enumerate() {
            let mut b = linked(1);
            b.found("a", Task, Some(issue(2)), T);
            let nr = b.begin("a", Folder, &keys(&["#4"]));
            act(&mut b);
            let before = info(&b);
            assert_eq!(b.answered("a", nr, Folder, found(4), T), [], "{i}");
            assert_eq!(info(&b), before, "{i}");
            // A lookup from then on counts.
            let nr = b.begin("a", Folder, &keys(&["#4"]));
            assert!(!b.answered("a", nr, Folder, found(4), T).is_empty(), "{i}");
        }
        // One that changes nothing is no obstacle.
        let mut b = linked(1);
        let (old, new) = (b.begin("a", Task, &keys(&["#2"])), b.begin("a", Folder, &keys(&["#1"])));
        b.answered("a", new, Folder, Answer::Nothing, T);
        assert_eq!(b.answered("a", old, Task, found(2), T), [announce("a")]);
    }

    #[test]
    fn a_task_stays_until_it_is_answered() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let task = |b: &mut BriefBook, id: u64, n: &str| b.message(&msg(id, "main", "a", &format!("Please take {n} next, thanks")), &[mention(n)], &tree);
        let wants = |b: &mut BriefBook| b.retry("a").map(|(keys, _)| keys);
        let look = |b: &mut BriefBook, n: &str, answer: Answer| {
            let nr = b.begin("a", Source::Task, &keys(&[n]));
            b.answered("a", nr, Source::Task, answer, T)
        };
        let mut b = BriefBook::default();
        b.found("main", Source::Drop, Some(issue(811)), T);
        task(&mut b, 1, "#2");
        assert_eq!(wants(&mut b), None, "its lookup runs");
        assert_eq!(look(&mut b, "#2", Answer::Failed), [write("a", Part::About), announce("a")], "without a link, the task says what it's about");
        // One that names no issue doesn't replace it.
        b.message(&msg(2, "main", "a", "Use the green from the palette"), &[], &tree);
        assert_eq!(b.retry("a"), Some((keys(&["#2"]), Some("#811".into()))));
        assert_eq!(wants(&mut b), None, "one at a time");
        look(&mut b, "#2", Answer::Failed);
        assert_eq!(wants(&mut b), Some(keys(&["#2"])));
        look(&mut b, "#2", Answer::Issue(issue(2)));
        assert_eq!((key(&b).as_deref(), wants(&mut b)), (Some("#2"), None));
        // Every other answer ends it too.
        for answer in [Answer::Nothing, Answer::Stays] {
            task(&mut b, 3, "#404");
            look(&mut b, "#404", answer);
            assert_eq!(wants(&mut b), None);
        }
        // A newer one replaces it, whatever the older one's lookup says.
        for (i, last) in [Answer::Failed, Answer::Nothing].into_iter().enumerate() {
            let mut b = BriefBook::default();
            task(&mut b, 10, "#3");
            let old = b.begin("a", Source::Task, &keys(&["#3"]));
            task(&mut b, 11, "#4");
            look(&mut b, "#4", Answer::Failed);
            b.answered("a", old, Source::Task, last, T);
            assert_eq!(wants(&mut b), Some(keys(&["#4"])), "{i}");
        }
        // So does what the user says to work on. What isn't about that, or
        // comes from a folder, doesn't.
        type Act<'a> = (&'a dyn Fn(&mut BriefBook), bool);
        let acts: [Act; 6] = [
            (&|b| drop(b.found("a", Source::Drop, Some(issue(6)), T)), false),
            (&|b| drop(b.accept("a", "#2", Some(issue(2)), T)), false),
            (&|b| drop(b.prompt("a", "work on #1", &[phrase("#1")])), false),
            (&|b| {
                let nr = b.begin("a", Source::Phrase, &keys(&["#7"]));
                b.answered("a", nr, Source::Phrase, Answer::Issue(issue(7)), T);
            }, false),
            (&|b| {
                let nr = b.begin("a", Source::Folder, &keys(&["#7"]));
                b.answered("a", nr, Source::Folder, Answer::Issue(issue(7)), T);
            }, true),
            (&|b| drop(b.unlink("a")), true),
        ];
        for (i, (act, stays)) in acts.into_iter().enumerate() {
            let mut b = linked(1);
            b.found("a", Source::Task, Some(issue(2)), T);
            task(&mut b, 20, "#5");
            look(&mut b, "#5", Answer::Failed);
            act(&mut b);
            assert_eq!(wants(&mut b), stays.then(|| keys(&["#5"])), "{i}");
        }
    }

    #[test]
    fn what_the_user_refused_leaves_a_waiting_task() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        // Named by its web address, or beside another one.
        let cases: [(&[&str], Option<&[&str]>); 4] = [
            (&["o/r#803"], None),
            (&["#803", "O/R#803"], None),
            (&["o/r#803", "#804"], Some(&["#804"])),
            (&["#1803", "o/r#80"], Some(&["#1803", "o/r#80"])),
        ];
        for (named, left) in cases {
            for dismissed in [false, true] {
                let mut b = if dismissed { linked(1) } else { linked(803) };
                if dismissed {
                    b.found("a", Source::Task, Some(issue(803)), T);
                }
                let mentions: Vec<Mention> = named.iter().map(|k| mention(k)).collect();
                b.message(&msg(1, "main", "a", "Please take it, thanks"), &mentions, &tree);
                let nr = b.begin("a", Source::Task, &keys(named));
                b.answered("a", nr, Source::Task, Answer::Failed, T);
                if dismissed { b.dismiss("a") } else { b.unlink("a") };
                assert_eq!(b.retry("a").map(|(k, _)| k), left.map(keys), "{named:?}, dismissed: {dismissed}");
            }
        }
    }

    #[test]
    fn a_task_for_the_linked_issue_ends_a_suggestion() {
        let mut b = linked(1);
        b.found("a", Source::Folder, Some(issue(2)), T);
        let nr = b.begin("a", Source::Folder, &keys(&["#1"]));
        assert_eq!(b.answered("a", nr, Source::Folder, Answer::Stays, T), [], "only its folder");
        let nr = b.begin("a", Source::Task, &keys(&["#1"]));
        assert_eq!(b.answered("a", nr, Source::Task, Answer::Stays, T), [announce("a")]);
        assert_eq!((key(&b).as_deref(), info(&b).suggestion), (Some("#1"), None));
    }

    // The list

    #[test]
    fn a_list_brings_titles_and_progress() {
        let of = |n: u32, title: &str, done: u32| cthux_proto::IssueInfo {
            key: format!("#{n}"),
            title: title.into(),
            url: String::new(),
            parent: None,
            subs: Some(cthux_proto::SubIssues { done, total: 12 }),
            updated_at: String::new(),
            mine: false,
            status: None,
        };
        let here = ["a".to_string(), "b".into(), "nobody".into()];
        let mut b = linked(1);
        b.found("b", Source::Drop, Some(issue(1)), T);
        b.found("elsewhere", Source::Drop, Some(issue(1)), T);
        let (actions, again) = b.listed(&[of(2, "Issue 2", 3), of(1, "Issue 1", 8)], &here, T);
        assert_eq!((actions, again), (vec![announce("a"), announce("b")], vec![]), "the same text, new numbers");
        assert_eq!(info(&b).issue.unwrap().subs, Some(cthux_proto::SubIssues { done: 8, total: 12 }));
        assert_eq!(b.listed(&[of(1, "Issue 1", 8)], &here, T), (vec![], vec![]), "nothing new");
        let (actions, _) = b.listed(&[of(1, "New title", 8)], &here[..1], T);
        assert_eq!(actions, [write("a", Part::About), announce("a")]);
        assert_eq!(b.material("a", Part::About, 100).as_deref(), Some("New title\n\nWhat 1 needs."));
        // Older than what was read: it doesn't count.
        assert_eq!(b.listed(&[], &here, T - 1), (vec![], vec![]));
        // Closed, or so it seems: to be read, once for both.
        assert_eq!(b.listed(&[], &here, T), (vec![], keys(&["#1"])));
        assert!(info(&b).issue.unwrap().open, "until it's read");
        b.reread("#1", &closed(1), &here, T);
        assert_eq!(b.listed(&[], &here, T), (vec![], vec![]));
        // Opened again.
        assert_eq!(b.listed(&[of(1, "Issue 1", 8)], &here, T).1, keys(&["#1"]));
    }

    #[test]
    fn unlinking_a_bare_link_leaves_no_brief() {
        let mut b = linked(1);
        assert_eq!(b.unlink("a"), [announce("a")]);
        assert_eq!(b.info("a"), None);
        assert_eq!(b.all(), []);
        assert_eq!(b.unlink("a"), [], "nothing to unlink");
    }

    #[test]
    fn unlinking_goes_back_to_the_prompts() {
        let mut b = linked(1);
        b.prompt("a", "Use the green from the palette", &[]);
        b.report("a", "The hero is done.", T);
        assert_eq!(b.unlink("a"), [write("a", Part::About), announce("a")]);
        let i = info(&b);
        assert_eq!((i.issue, i.name, i.about), (None, None, None), "they were about the issue");
        assert_eq!(i.report.unwrap().text, "The hero is done.");
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some("Use the green from the palette"));
    }

    #[test]
    fn what_a_drop_typed_goes_with_the_issue() {
        let mut b = linked(858);
        assert_eq!(b.prompt("a", "work on gh issue #858", &[phrase("#858")]), [look_up("a", &["#858"], Source::Phrase)]);
        assert_eq!(b.unlink("a"), [announce("a")], "nothing to write about");
        assert_eq!(b.info("a"), None);
        // What the session said stays, and so does its brief.
        let mut b = linked(858);
        b.prompt("a", "work on gh issue #858", &[phrase("#858")]);
        b.report("a", "The hero is done.", T);
        b.prompt("a", "Use the green from the palette", &[]);
        b.unlink("a");
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some("Use the green from the palette"));
        let mut b = linked(858);
        b.prompt("a", "work on gh issue #858", &[phrase("#858")]);
        b.report("a", "The hero is done.", T);
        assert_eq!(b.unlink("a"), [announce("a")]);
        assert_eq!((so_far(&b), info(&b).issue), (vec!["The hero is done.".to_string()], None));
    }

    #[test]
    fn what_a_dropped_parent_issue_typed_goes_too() {
        let tracker = crate::issues::tracker(&Default::default());
        let mut d = issue(811);
        d.issue.subs = Some(cthux_proto::SubIssues { done: 8, total: 12 });
        let typed = tracker.phrase(&d.issue);
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(d), T);
        b.prompt("a", &typed, &tracker.mentions(&typed));
        b.prompt("a", "Use the green from the palette", &[]);
        b.unlink("a");
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some("Use the green from the palette"));
    }

    #[test]
    fn a_failed_drop_is_undone() {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(858)), T);
        assert_eq!(b.cancel_drop("a", "#9"), [], "another issue is linked by now");
        assert_eq!(key(&b).as_deref(), Some("#858"));
        assert_eq!(b.cancel_drop("a", "#858"), [announce("a")]);
        assert_eq!((b.info("a"), b.unfinished()), (None, vec![]));
        assert_eq!(b.cancel_drop("a", "#858"), []);
        // The user didn't unlink it.
        assert_eq!(b.folder("a", Some("#858")), [look_up("a", &["#858"], Source::Folder)]);
        b.found("a", Source::Folder, Some(issue(858)), T);
        assert_eq!(key(&b).as_deref(), Some("#858"));
    }

    #[test]
    fn a_link_put_back_is_as_before() {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(799)), T);
        b.prompt("a", "Build the page for new customers", &[]);
        b.report("a", "The hero is done.", T);
        b.found("a", Source::Folder, Some(issue(804)), T);
        b.dismiss("a");
        let (old, _) = b.started("a");
        let before = b.info("a").unwrap();

        let entry = b.link_before("a").unwrap();
        b.unlink("a");
        b.found("a", Source::Drop, Some(issue(858)), T);
        let (new, _) = b.started("a");
        // Said while the phrase was typed.
        b.report("a", "The footer is next.", T + 1);
        let actions = b.put_back_link("a", entry);
        assert_eq!(actions, [write("a", Part::About), announce("a")]);
        let now = b.info("a").unwrap();
        assert_eq!((now.issue, now.writing), (before.issue, true));
        assert_eq!(now.report.unwrap().text, "The footer is next.");
        assert_eq!(now.so_far.len(), 2);
        // No list has changed: the old one isn't refused, 804 still is.
        assert_eq!((&b.entries["a"].unlinked, &b.entries["a"].dismissed), (&vec![], &vec!["#804".to_string()]));
        // Neither writer's answer is about this link any more.
        for generation in [old, new] {
            let w = Written { about: Some("Late.".into()), ..Written::default() };
            assert_eq!(b.written("a", Part::About, generation, Ok(w), BriefWriter::Apple, T), []);
        }
        assert_eq!(b.info("a").unwrap().about, None);
        assert_eq!(b.link_before("b"), None);
    }

    // Tasks and reports

    #[test]
    fn a_workers_report_never_links_main() {
        let tree = tree_of_two();
        let mut b = BriefBook::default();
        b.prompt("a", "Build the admin orders page", &[]);
        let actions = b.message(&msg(1, "a", "main", "#803 is done"), &[mention("#803")], &Tree { sessions: &tree });
        assert_eq!(actions, [announce("a")]);
        assert_eq!(b.info("main"), None);
        assert_eq!(info(&b).report, Some(cthux_proto::Report { text: "#803 is done".into(), at: T + 1 }));
        // Also from a child's child.
        let tree = [session("main", None), session("mid", Some("main")), session("a", Some("mid"))];
        assert_eq!(b.message(&msg(2, "a", "main", "#804 is done"), &[mention("#804")], &Tree { sessions: &tree }), [announce("a")]);
        assert_eq!(b.info("main"), None);
    }

    #[test]
    fn a_worker_without_a_tree_link_reports_to_its_giver() {
        let tree = [session("main", None), session("a", None)];
        let tree = Tree { sessions: &tree };
        let mut b = BriefBook::default();
        let actions = b.message(&msg(1, "main", "a", "take #803"), &[mention("#803")], &tree);
        assert_eq!(actions, [look_up("a", &["#803"], Source::Task), announce("a")]);
        b.found("a", Source::Task, Some(issue(803)), T);
        assert_eq!(b.message(&msg(2, "a", "main", "#803 is done"), &[mention("#803")], &tree), [announce("a")]);
        assert_eq!(info(&b).report.unwrap().text, "#803 is done");
        assert_eq!(b.info("main"), None);
        // To anyone else it's a task.
        let actions = b.message(&msg(3, "a", "other", "take #804"), &[mention("#804")], &tree);
        assert_eq!(actions[0], Action::LookUp { session: "other".into(), keys: vec!["#804".into()], source: Source::Task, under: Some("#803".into()) });
    }

    #[test]
    fn a_task_prefers_the_senders_sub_issue() {
        let tree = tree_of_two();
        let mut b = BriefBook::default();
        b.found("main", Source::Drop, Some(issue(811)), T);
        let actions = b.message(&msg(1, "main", "a", "part of #811: take #803"), &[mention("#811"), mention("#803")], &Tree { sessions: &tree });
        let expected = Action::LookUp { session: "a".into(), keys: vec!["#811".into(), "#803".into()], source: Source::Task, under: Some("#811".into()) };
        assert_eq!(actions, [expected, announce("a")]);
    }

    #[test]
    fn a_message_counts_once() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = BriefBook::default();
        let mut m = msg(7, "main", "a", "take #803");
        assert_eq!(b.message(&m, &[mention("#803")], &tree).len(), 2);
        // The log announces it again when it's read, here after a later one.
        b.message(&msg(8, "a", "main", "On it."), &[], &tree);
        m.read = true;
        assert_eq!(b.message(&m, &[mention("#803")], &tree), []);
        b.report("a", "Reported to main.", T);
        assert_eq!(info(&b).report.unwrap().text, "On it.", "no new task began");
        // A log that was set aside counts from 0 again.
        let mut first = msg(7, "main", "a", "take #804");
        first.at = T + 5_000;
        assert_eq!(b.message(&first, &[mention("#804")], &tree), [look_up("a", &["#804"], Source::Task)]);
    }

    #[test]
    fn messages_from_or_to_outside_do_not_count() {
        let tree = tree_of_two();
        let mut b = BriefBook::default();
        for (from, to) in [(None, Some("a")), (Some("a"), None)] {
            let m = MessageInfo { from: from.map(Into::into), to: to.map(Into::into), ..msg(1, "main", "a", "take #803") };
            assert_eq!(b.message(&m, &[mention("#803")], &Tree { sessions: &tree }), []);
        }
        assert_eq!(b, BriefBook::default());
    }

    #[test]
    fn a_loop_in_the_tree_ends() {
        let tree = [session("a", Some("b")), session("b", Some("a")), session("c", None)];
        assert!(Tree { sessions: &tree }.is_above("b", "a"));
        assert!(!Tree { sessions: &tree }.is_above("c", "a"));
    }

    #[test]
    fn a_task_without_an_issue_is_summarised_at_once() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = BriefBook::default();
        assert_eq!(b.message(&msg(1, "main", "a", "Tidy up the price form"), &[], &tree), [write("a", Part::About), announce("a")]);
        assert_eq!(b.message(&msg(2, "main", "a", "yes"), &[], &tree), [], "no new task");
    }

    #[test]
    fn tasks_and_prompts_together() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = BriefBook::default();
        b.message(&msg(1, "main", "a", "Tidy up the price form"), &[], &tree);
        b.prompt("a", "Keep the old field names please", &[]);
        b.message(&msg(2, "main", "a", "go on"), &[], &tree);
        b.message(&msg(3, "main", "a", "Use the green from the palette"), &[], &tree);
        let all = "Tidy up the price form\n\nKeep the old field names please\n\nUse the green from the palette";
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some(all), "main's answer doesn't replace the task");
        for i in 0..4 {
            b.prompt("a", &format!("Prompt with the number {i}"), &[]);
        }
        let last = b.material("a", Part::About, 9_000).unwrap();
        assert!(last.starts_with("Keep the old field names please\n\nUse the green") && last.ends_with("number 3"), "the last 6: {last}");
        // Only a short task: a brief, but nothing to write it from.
        let mut b = BriefBook::default();
        assert_eq!(b.message(&msg(4, "main", "a", "go on"), &[], &tree), [announce("a")]);
        assert_eq!(b.material("a", Part::About, 9_000), None);
        assert_eq!(b.message(&msg(5, "a", "main", "Done."), &[], &tree), [announce("a")]);
    }

    #[test]
    fn a_short_task_makes_a_giver() {
        let tree = [session("main", None), session("a", None)];
        let tree = Tree { sessions: &tree };
        let mut b = BriefBook::default();
        b.message(&msg(1, "main", "a", "go on"), &[], &tree);
        b.message(&msg(2, "a", "main", "The hero is done."), &[], &tree);
        assert_eq!(info(&b).report.unwrap().text, "The hero is done.");
        assert_eq!(b.info("main"), None);
    }

    #[test]
    fn the_message_beats_the_turns_end() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.prompt("a", "go on", &[]);
        b.message(&msg(1, "a", "main", "First try."), &[], &tree);
        b.message(&msg(2, "a", "main", "The hero is done."), &[], &tree);
        assert_eq!(so_far(&b), ["The hero is done."], "the last one of the turn");
        b.report("a", "Reported to main.", T + 10);
        let i = info(&b);
        assert_eq!(i.report, Some(cthux_proto::Report { text: "The hero is done.".into(), at: T + 2 }));
        assert_eq!(so_far(&b), ["The hero is done."]);
        assert!(b.material("a", Part::Done, 9_000).unwrap().contains("Reported to main."), "the writer gets both");
        b.prompt("a", "and now?", &[]);
        assert_eq!(info(&b).report.unwrap().text, "The hero is done.", "until there's a new one");
        b.report("a", "The cards are next.", T + 20);
        assert_eq!(info(&b).report, Some(cthux_proto::Report { text: "The cards are next.".into(), at: T + 20 }));
        assert_eq!(so_far(&b), ["The cards are next.", "The hero is done."]);
    }

    #[test]
    fn a_message_stands_in_for_its_own_turn_only() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = linked(1);
        b.message(&msg(1, "a", "main", "The hero is done."), &[], &tree);
        assert_eq!(b.report("a", "Reported to main.", T + 10), [], "nothing new to show");
        // Woken by something that is no prompt or task.
        b.report("a", "The checks are green.", T + 20);
        assert_eq!(info(&b).report, Some(cthux_proto::Report { text: "The checks are green.".into(), at: T + 20 }));
        assert_eq!(so_far(&b), ["The checks are green.", "The hero is done."]);
        // A message in the next turn doesn't replace the last one's line.
        b.message(&msg(2, "a", "main", "The PR is open."), &[], &tree);
        b.report("a", "Reported again.", T + 30);
        assert_eq!(so_far(&b), ["The PR is open.", "The checks are green.", "The hero is done."]);
    }

    #[test]
    fn a_turns_end_without_a_text_only_ends_the_turn() {
        let tree = tree_of_two();
        let mut b = BriefBook::default();
        b.set_writer(BriefWriter::Claude);
        b.prompt("a", "yes", &[]);
        b.message(&msg(1, "a", "main", "The hero is done."), &[], &Tree { sessions: &tree });
        let before = info(&b);
        assert_eq!(b.report("a", " \n", T + 10), []);
        assert_eq!(info(&b), before);
        assert_eq!(b.material("a", Part::Done, 9_000).as_deref(), Some("The hero is done."));
        b.report("a", "The checks are green.", T + 20);
        assert_eq!(so_far(&b), ["The checks are green.", "The hero is done."]);
    }

    #[test]
    fn a_prompt_or_task_ends_what_a_message_stands_for() {
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        // In the middle of the turn, or after an Esc: the book can't tell.
        let prompt = |b: &mut BriefBook| b.prompt("a", "also the footer", &[]);
        let task = |b: &mut BriefBook| b.message(&msg(2, "main", "a", "also the footer"), &[], &tree);
        for next in [&prompt as &dyn Fn(&mut BriefBook) -> Vec<Action>, &task] {
            let mut b = linked(1);
            b.message(&msg(1, "a", "main", "The hero is done."), &[], &tree);
            next(&mut b);
            assert_eq!(info(&b).report.unwrap().text, "The hero is done.", "until there's a new one");
            b.report("a", "The footer is done too.", T + 10);
            assert_eq!(info(&b).report.unwrap().text, "The footer is done too.");
            assert_eq!(so_far(&b), ["The footer is done too.", "The hero is done."]);
        }
    }

    #[test]
    fn so_far_is_short() {
        let mut b = linked(1);
        for (i, text) in ["One.", "Two.", "Two.", "|a|b|", "Three.", "Four.", "Five.", "Six.", "Seven."].iter().enumerate() {
            b.prompt("a", "go on", &[]);
            b.report("a", text, T + i as u64);
        }
        assert_eq!(so_far(&b), ["Seven.", "Six.", "Five.", "Four.", "Three.", "Two."]);
        assert_eq!(info(&b).so_far[5].at, T + 1, "when it was first said");
    }

    // What the writer gets

    #[test]
    fn short_answers_are_not_the_task() {
        let mut b = BriefBook::default();
        b.prompt("a", "Refactor the price form into signals", &[]);
        b.prompt("a", "yes", &[]);
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some("Refactor the price form into signals"));
        for i in 0..7 {
            b.prompt("a", &format!("Prompt with the number {i}"), &[]);
        }
        let all = b.material("a", Part::About, 9_000).unwrap();
        assert!(!all.contains("Refactor") && !all.contains("number 0") && all.starts_with("Prompt with the number 1\n\n"), "the last 6: {all}");
        // 20 characters are short, 21 aren't.
        let mut b = BriefBook::default();
        b.prompt("a", &"ü".repeat(20), &[]);
        assert_eq!(b.material("a", Part::About, 9_000), None);
        assert!(b.info("a").is_some(), "it still got a prompt");
        b.prompt("a", &"ü".repeat(21), &[]);
        assert!(b.material("a", Part::About, 9_000).is_some());
    }

    #[test]
    fn the_issue_is_the_material() {
        let mut b = linked(1);
        b.prompt("a", "Refactor the price form into signals", &[]);
        assert_eq!(b.material("a", Part::About, 9_000).as_deref(), Some("Issue 1\n\nWhat 1 needs."));
        assert_eq!(b.material("a", Part::About, 12).as_deref(), Some("Issue 1\n\nWh…"));
        assert_eq!(b.material("nobody", Part::About, 9_000), None);
    }

    #[test]
    fn old_reports_give_way() {
        let mut b = linked(1);
        let text = |i: u64| format!("{i}{}", "ü".repeat(1_999));
        for i in 0..10 {
            b.report("a", &text(i), T + i);
        }
        let m = b.material("a", Part::Done, 9_000).unwrap();
        assert!(m.chars().count() <= 9_000);
        let order: Vec<char> = m.chars().filter(char::is_ascii_digit).collect();
        assert_eq!(order, ['6', '7', '8', '9']);
        // Not even the newest fits.
        let m = b.material("a", Part::Done, 100).unwrap();
        assert_eq!((m.chars().count(), m.chars().next(), m.chars().last()), (100, Some('9'), Some('…')));
    }

    #[test]
    fn twenty_reports_are_kept() {
        let mut b = linked(1);
        for i in 0..25 {
            b.report("a", &format!("r{i};"), T + i);
        }
        let m = b.material("a", Part::Done, 60_000).unwrap();
        assert_eq!(m.matches(';').count(), 20);
        assert!(m.starts_with("r5;") && m.ends_with("r24;"));
    }

    // Asking for summaries

    #[test]
    fn apple_never_asks_for_done() {
        let mut b = linked(1);
        assert_eq!(b.writer(), BriefWriter::Apple);
        assert_eq!(b.report("a", "The hero is done.", T), [announce("a")]);
        assert_eq!(b.refresh("a"), [write("a", Part::About), announce("a")]);
        finish(&mut b, Part::About, about("Name", "About it."));
        assert!(b.set_writer(BriefWriter::Claude));
        assert!(!b.set_writer(BriefWriter::Claude), "no change");
        assert_eq!(b.report("a", "The cards are done.", T), [write("a", Part::Done), announce("a")]);
        assert_eq!(b.refresh("a"), [write("a", Part::About), write("a", Part::Done)]);
    }

    #[test]
    fn switching_back_to_apple_clears_done() {
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.report("a", "The hero is done.", T);
        finish(&mut b, Part::Done, done(&["Hero"], &["Cards"]));
        b.report("a", "The cards are done.", T);
        let (generation, _) = b.started("a");
        b.set_writer(BriefWriter::Apple);
        assert_eq!(info(&b).done, ["Hero"], "until the next report");
        b.report("a", "The footer is done.", T);
        assert_eq!((info(&b).done, info(&b).next), (vec![], vec![]));
        assert_eq!(b.unfinished(), []);
        // What Claude was still writing is older than the last report.
        b.written("a", Part::Done, generation, Ok(done(&["Hero", "Cards"], &[])), BriefWriter::Claude, T);
        assert_eq!(info(&b).done, Vec::<String>::new());
        assert!(!info(&b).writing);
    }

    #[test]
    fn a_refresh_under_apple_drops_done() {
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.report("a", "The hero is done.", T);
        finish(&mut b, Part::Done, done(&["Hero"], &["Cards"]));
        b.report("a", "The cards are done.", T);
        let (generation, _) = b.started("a");
        b.written("a", Part::Done, generation, Err(()), BriefWriter::Claude, T);
        assert!(info(&b).failed);
        b.set_writer(BriefWriter::Apple);
        assert_eq!(b.refresh("a"), [write("a", Part::About), announce("a")]);
        finish(&mut b, Part::About, about("Name", "About it."));
        assert_eq!((info(&b).failed, info(&b).done, info(&b).next), (false, vec![], vec![]));
        // Still wanted at the switch: nothing for Apple to write after a restart.
        b.set_writer(BriefWriter::Claude);
        b.report("a", "The footer is done.", T);
        assert_eq!(b.unfinished(), [("a".to_string(), Part::Done)]);
        b.set_writer(BriefWriter::Apple);
        assert_eq!(b.unfinished(), []);
    }

    #[test]
    fn a_done_left_for_apple_is_no_failure() {
        // Asked of Claude, still waiting when the user switched.
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.report("a", "The hero is done.", T);
        finish(&mut b, Part::Done, done(&["Hero"], &[]));
        b.report("a", "The cards are done.", T);
        b.set_writer(BriefWriter::Apple);
        let (generation, _) = b.started("a");
        b.written("a", Part::Done, generation, Err(()), BriefWriter::Apple, T);
        assert!(!info(&b).failed);
        assert_eq!(info(&b).done, Vec::<String>::new(), "it was older than the last report");
        assert_eq!(b.unfinished(), []);
    }

    #[test]
    fn the_first_prompt_asks_for_about_at_once() {
        let mut b = BriefBook::default();
        assert_eq!(b.prompt("a", "yes", &[]), [announce("a")], "nothing to write from");
        assert_eq!(b.prompt("a", "Refactor the price form into signals", &[]), [write("a", Part::About), announce("a")]);
        assert_eq!(b.report("a", "Done.", T), [announce("a")], "asked for already");
        finish(&mut b, Part::About, about("Price form", "Signals."));
        // Later ones wait for the turn's end.
        assert_eq!(b.prompt("a", "Keep the old field names please", &[]), []);
        assert_eq!(b.report("a", "Checked.", T), [write("a", Part::About), announce("a")]);
        finish(&mut b, Part::About, about("Price form", "Signals, old names."));
        b.prompt("a", "yes", &[]);
        assert_eq!(b.report("a", "Merged.", T), [announce("a")], "nothing new to say what it's about");
        // With an issue, prompts don't change what it's about.
        let mut b = linked(1);
        assert_eq!(b.prompt("a", "Refactor the price form into signals", &[]), []);
        assert_eq!(b.report("a", "Done.", T), [announce("a")]);
    }

    #[test]
    fn a_lookup_without_a_link_asks_for_about() {
        let text = "Review PR #860 and fix the comments";
        let start = || {
            let mut b = BriefBook::default();
            assert_eq!(b.prompt("a", text, &[mention("#860")]), [look_up("a", &["#860"], Source::Mention), announce("a")]);
            b
        };
        for missing in [None, Some(closed(860))] {
            let mut b = start();
            assert_eq!(b.found("a", Source::Mention, missing, T), [write("a", Part::About), announce("a")]);
            assert_eq!(b.found("a", Source::Mention, None, T), [], "asked for already");
        }
        // Only suggested.
        assert_eq!(start().found("a", Source::Mention, Some(issue(860)), T), [write("a", Part::About), announce("a")]);
        // The same for a task, also when there is an About already.
        let tree = tree_of_two();
        let tree = Tree { sessions: &tree };
        let mut b = start();
        b.found("a", Source::Mention, None, T);
        finish(&mut b, Part::About, about("Review", "A review."));
        b.message(&msg(1, "main", "a", "Now the same for PR #861"), &[mention("#861")], &tree);
        assert_eq!(b.found("a", Source::Task, None, T), [write("a", Part::About), announce("a")]);
        // A linked issue says what it's about.
        let mut b = linked(1);
        b.prompt("a", "Now work on #861 as well", &[phrase("#861")]);
        assert_eq!(b.found("a", Source::Phrase, None, T), []);
        // The user unlinked the only one it names: there's nothing to look up.
        let mut b = linked(860);
        b.unlink("a");
        assert_eq!(b.prompt("a", text, &[mention("#860")]), [write("a", Part::About), announce("a")]);
    }

    #[test]
    fn no_brief_no_summary() {
        // A session cthux saw no prompt or task of.
        let mut b = BriefBook::default();
        b.set_writer(BriefWriter::Claude);
        assert_eq!(b.report("a", "Done.", T), []);
        assert_eq!((b.info("a"), b.refresh("a")), (None, vec![]));
    }

    #[test]
    fn a_reread_asks_only_for_a_new_text() {
        let mut b = linked(1);
        b.found("b", Source::Drop, Some(issue(1)), T);
        b.found("elsewhere", Source::Drop, Some(issue(1)), T);
        assert_eq!(b.read_at("a"), Some(T));
        let here = ["a".to_string(), "b".into(), "nobody".into()];
        assert_eq!(b.reread("#1", &issue(1), &here, T + 1), []);
        assert_eq!((b.read_at("a"), b.read_at("elsewhere"), b.read_at("nobody")), (Some(T + 1), Some(T), None));
        let mut d = issue(1);
        d.issue.subs = Some(cthux_proto::SubIssues { done: 8, total: 12 });
        assert_eq!(b.reread("#1", &d, &here, T), [], "this began before the last one: it may be older");
        assert_eq!(b.reread("#1", &d, &here, T + 1), [announce("a"), announce("b")]);
        d.body = "More.".into();
        assert_eq!(b.reread("#1", &d, &here[..1], T + 1), [write("a", Part::About), announce("a")]);
        d.issue.title = "New title".into();
        assert_eq!(b.reread("#1", &d, &here[..1], T + 1), [write("a", Part::About), announce("a")]);
        assert_eq!(b.reread("#2", &issue(2), &here, T), []);
    }

    // What comes back

    #[test]
    fn a_written_about_shows() {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(1)), T);
        assert!(info(&b).writing, "from the moment it's wanted");
        let (generation, actions) = b.started("a");
        assert_eq!(actions, []);
        assert!(info(&b).writing);
        assert_eq!(b.written("a", Part::About, generation, Ok(about("Hero", "A hero.")), BriefWriter::Apple, T + 5), [announce("a")]);
        let expected = BriefInfo {
            session: "a".into(),
            issue: Some(issue(1).issue),
            name: Some("Hero".into()),
            about: Some("A hero.".into()),
            written_at: Some(T + 5),
            written_by: Some(BriefWriter::Apple),
            ..BriefInfo::default()
        };
        assert_eq!(info(&b), expected);
        assert_eq!(b.all(), [expected]);
        assert_eq!(b.started("nobody"), (0, vec![]));
        assert_eq!(b.info("nobody"), None);
    }

    #[test]
    fn limits_are_applied() {
        let mut b = linked(1);
        b.refresh("a");
        finish(&mut b, Part::About, about(&"ü".repeat(60), " What\n it \x1b[31mis.\x1b[0m "));
        let name = info(&b).name.unwrap();
        assert_eq!((name.chars().count(), name.chars().last()), (40, Some('…')));
        assert_eq!(info(&b).about.as_deref(), Some("What it is."));
        b.refresh("a");
        b.set_writer(BriefWriter::Claude);
        b.report("a", "Done.", T);
        let points: Vec<String> = (0..9).map(|i| format!(" p{i}\n")).chain([" ".into()]).collect();
        let points: Vec<&str> = points.iter().map(String::as_str).collect();
        finish(&mut b, Part::Done, done(&["", points[0], points[1], points[2], points[3], points[4], points[5], points[6], points[7], points[8]], &points));
        assert_eq!(info(&b).done, ["p0", "p1", "p2", "p3", "p4", "p5"]);
        assert_eq!(info(&b).next, ["p0", "p1"]);
    }

    #[test]
    fn a_failed_first_summary_shows_the_issues_start() {
        let fail = |b: &mut BriefBook| {
            let (generation, _) = b.started("a");
            b.written("a", Part::About, generation, Err(()), BriefWriter::Apple, T)
        };
        let mut b = BriefBook::default();
        let mut d = issue(1);
        d.body = "ü".repeat(300);
        b.found("a", Source::Drop, Some(d), T);
        fail(&mut b);
        let i = info(&b);
        assert_eq!((i.failed, i.writing, i.written_at), (true, false, None));
        let text = i.about.unwrap();
        assert_eq!((text.chars().count(), text.chars().last()), (200, Some('…')));
        // The user tries again.
        assert_eq!(b.refresh("a"), [write("a", Part::About), announce("a")]);
        assert!(!info(&b).failed);
        finish(&mut b, Part::About, about("Hero", "A hero."));
        b.refresh("a");
        fail(&mut b);
        assert_eq!((info(&b).failed, info(&b).about.as_deref()), (true, Some("A hero.")), "the old text stays");
        // Without an issue: the start of the task.
        let mut b = BriefBook::default();
        b.prompt("a", "Refactor the price form into signals", &[]);
        b.report("a", "Done.", T);
        fail(&mut b);
        assert_eq!(info(&b).about.as_deref(), Some("Refactor the price form into signals"));
    }

    #[test]
    fn an_answer_without_a_text_is_a_failure() {
        for empty in [about("Hero", " \n"), Written { about: None, ..about("Hero", "") }] {
            let mut b = linked(1);
            b.refresh("a");
            finish(&mut b, Part::About, empty.clone());
            let i = info(&b);
            assert_eq!((i.failed, i.name.as_deref(), i.about.as_deref()), (true, Some("Name"), Some("About it.")));
            let mut b = BriefBook::default();
            b.found("a", Source::Drop, Some(issue(1)), T);
            finish(&mut b, Part::About, empty);
            let i = info(&b);
            assert_eq!((i.failed, i.name, i.about.as_deref(), i.written_at), (true, None, Some("What 1 needs."), None));
        }
    }

    #[test]
    fn a_stand_in_follows_the_text() {
        let fail = |b: &mut BriefBook| {
            let (generation, _) = b.started("a");
            b.written("a", Part::About, generation, Err(()), BriefWriter::Apple, T);
        };
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(1)), T);
        fail(&mut b);
        assert_eq!(info(&b).about.as_deref(), Some("What 1 needs."));
        let changed = |body: &str| IssueDetails { body: body.into(), ..issue(1) };
        b.reread("#1", &changed("Something else."), &["a".into()], T);
        fail(&mut b);
        assert_eq!(info(&b).about.as_deref(), Some("Something else."));
        // What a writer wrote stays.
        b.refresh("a");
        finish(&mut b, Part::About, about("Hero", "A hero."));
        b.reread("#1", &changed("A third text."), &["a".into()], T);
        fail(&mut b);
        assert_eq!(info(&b).about.as_deref(), Some("A hero."));
        // The same for a task.
        let mut b = BriefBook::default();
        b.prompt("a", "Refactor the price form into signals", &[]);
        fail(&mut b);
        b.prompt("a", "Keep the old field names please", &[]);
        b.report("a", "Done.", T);
        fail(&mut b);
        assert_eq!(info(&b).about.as_deref(), Some("Refactor the price form into signals\n\nKeep the old field names please"));
    }

    #[test]
    fn one_part_does_not_hide_the_others_failure() {
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.refresh("a");
        b.report("a", "Done.", T);
        let (generation, _) = b.started("a");
        b.written("a", Part::About, generation, Err(()), BriefWriter::Claude, T);
        finish(&mut b, Part::Done, done(&["Hero"], &[]));
        assert!(info(&b).failed);
        b.refresh("a");
        finish(&mut b, Part::About, about("Hero", "A hero."));
        assert!(!info(&b).failed);
    }

    #[test]
    fn a_late_result_does_not_land_under_the_next_issue() {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(1)), T);
        let (old, _) = b.started("a");
        b.found("a", Source::Drop, Some(issue(2)), T);
        assert_eq!(b.written("a", Part::About, old, Ok(about("One", "About 1.")), BriefWriter::Apple, T), []);
        assert_eq!(b.written("a", Part::About, old, Err(()), BriefWriter::Apple, T), []);
        assert_eq!((info(&b).name, info(&b).about, info(&b).failed), (None, None, false));
        assert_eq!(b.unfinished(), [("a".to_string(), Part::About)], "still wanted for #2");
        let (new, _) = b.started("a");
        assert_ne!(old, new);
        // Nor after an unlink.
        b.unlink("a");
        b.prompt("a", "Refactor the price form into signals", &[]);
        assert_eq!(b.written("a", Part::About, new, Ok(about("Two", "About 2.")), BriefWriter::Apple, T), []);
        assert_eq!(info(&b).about, None);
    }

    #[test]
    fn unfinished_until_written() {
        let mut b = BriefBook::default();
        b.set_writer(BriefWriter::Claude);
        b.found("a", Source::Drop, Some(issue(1)), T);
        b.report("a", "The hero is done.", T);
        let both = [("a".to_string(), Part::About), ("a".into(), Part::Done)];
        assert_eq!(b.unfinished(), both);
        finish(&mut b, Part::About, about("Hero", "A hero."));
        assert_eq!(b.unfinished(), both[1..]);
        // Asked again while it's being written: one more run is due.
        let (generation, _) = b.started("a");
        b.report("a", "The cards are done.", T);
        b.written("a", Part::Done, generation, Ok(done(&["Hero"], &[])), BriefWriter::Claude, T);
        assert_eq!(b.unfinished(), both[1..]);
        // A failure leaves it to the user.
        let (generation, _) = b.started("a");
        b.written("a", Part::Done, generation, Err(()), BriefWriter::Claude, T);
        assert_eq!(b.unfinished(), []);
        assert!(info(&b).failed);
    }

    #[test]
    fn a_run_put_back_stays_wanted() {
        let mut b = BriefBook::default();
        b.found("a", Source::Drop, Some(issue(1)), T);
        let (old, _) = b.started("a");
        assert_eq!(b.put_back("a", Part::About, old), [], "it still waits for the writer");
        assert_eq!((info(&b).writing, info(&b).failed, info(&b).about), (true, false, None));
        assert_eq!(b.unfinished(), [("a".to_string(), Part::About)]);
        // Written when the writer is back.
        finish(&mut b, Part::About, about("Hero", "A hero."));
        assert_eq!((info(&b).about.as_deref(), b.unfinished()), (Some("A hero."), vec![]));
        // An earlier failure of the other part stays.
        b.set_writer(BriefWriter::Claude);
        b.report("a", "Done.", T);
        let (generation, _) = b.started("a");
        b.written("a", Part::Done, generation, Err(()), BriefWriter::Claude, T);
        b.reread("#1", &IssueDetails { body: "More.".into(), ..issue(1) }, &["a".into()], T);
        let (generation, _) = b.started("a");
        b.put_back("a", Part::About, generation);
        assert!(info(&b).failed);
        // A run for the issue before this one ends nothing.
        b.found("a", Source::Drop, Some(issue(2)), T);
        b.started("a");
        assert_eq!(b.put_back("a", Part::About, generation), []);
        assert!(info(&b).writing);
        assert_eq!(b.put_back("nobody", Part::About, 0), []);
        assert_eq!(b.info("nobody"), None);
    }

    #[test]
    fn a_done_apple_dropped_is_not_put_back() {
        let mut b = linked(1);
        b.set_writer(BriefWriter::Claude);
        b.report("a", "The hero is done.", T);
        let (generation, _) = b.started("a");
        b.set_writer(BriefWriter::Apple);
        b.report("a", "The cards are done.", T);
        b.put_back("a", Part::Done, generation);
        assert_eq!((info(&b).writing, b.unfinished()), (false, vec![]));
    }

    // The rest of the brief

    #[test]
    fn questions_show_and_clear() {
        let q = vec![Question { text: "Which one?".into(), choices: vec!["A".into(), "B".into()] }];
        let mut b = linked(1);
        assert_eq!(b.questions("a", q.clone()), [announce("a")]);
        assert_eq!(info(&b).questions, q);
        assert_eq!(b.questions("a", q), [], "nothing changed");
        assert_eq!(b.questions("a", vec![]), [announce("a")]);
        assert_eq!(b.questions("a", vec![]), []);
        // A session without a task has no brief to show them in.
        let mut b = BriefBook::default();
        assert_eq!(b.questions("a", vec![]), []);
        assert_eq!(b, BriefBook::default(), "and leaves nothing behind");
    }

    #[test]
    fn not_picked_up_until_a_prompt() {
        let mut b = linked(1);
        assert_eq!(b.picked_up("a", false), [announce("a")]);
        assert!(info(&b).not_picked_up);
        assert_eq!(b.prompt("a", "work on gh issue #1", &[phrase("#1")]), [look_up("a", &["#1"], Source::Phrase), announce("a")]);
        assert!(!info(&b).not_picked_up);
        b.picked_up("a", false);
        assert_eq!(b.picked_up("a", true), [announce("a")]);
        // Unlinked within the 10 seconds.
        b.unlink("a");
        assert_eq!(b.picked_up("a", false), []);
        assert_eq!(b.picked_up("nobody", false), []);
        assert_eq!(b.info("nobody"), None);
    }

    #[test]
    fn ended_sessions_go() {
        let mut b = BriefBook::default();
        for id in ["a", "b", "c"] {
            b.found(id, Source::Drop, Some(issue(1)), T);
        }
        let ids = |b: &BriefBook| b.all().into_iter().map(|i| i.session).collect::<Vec<_>>();
        b.remove("b");
        assert_eq!(ids(&b), ["a", "c"]);
        assert_eq!(b.written("b", Part::About, 1, Ok(about("n", "a")), BriefWriter::Apple, T), []);
        b.keep_only(&["c".into(), "d".into()]);
        assert_eq!(ids(&b), ["c"]);
        assert_eq!(b.unfinished(), [("c".to_string(), Part::About)]);
    }

    // The file

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rlyehd-briefs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip_and_damaged_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("rt");
        let path = dir.join("briefs.json");
        assert_eq!(BriefBook::load(&path), (BriefBook::default(), None), "no file yet");

        let tree = tree_of_two();
        let mut b = BriefBook::default();
        b.set_writer(BriefWriter::Claude);
        let m = msg(1, "main", "a", "take #803");
        b.message(&m, &[mention("#803")], &Tree { sessions: &tree });
        let nr = b.begin("a", Source::Task, &keys(&["#803"]));
        b.answered("a", nr, Source::Task, Answer::Issue(issue(803)), T);
        b.prompt("a", "Use the green from the palette", &[]);
        b.report("a", "The hero is done.", T);
        b.found("a", Source::Folder, Some(issue(804)), T);
        b.questions("a", vec![Question { text: "Which?".into(), choices: vec![] }]);
        b.save(&path).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        let (mut loaded, warning) = BriefBook::load(&path);
        assert_eq!((&loaded, warning), (&b, None));
        assert_eq!(loaded.unfinished().len(), 2);
        assert_eq!(loaded.message(&m, &[mention("#803")], &Tree { sessions: &tree }), [], "still counts once");
        // A restart ends a writer's run, not the wish for it; and a task's
        // lookup, not the task.
        b.started("a");
        b.message(&msg(2, "main", "a", "now #805"), &[mention("#805")], &Tree { sessions: &tree });
        b.save(&path).unwrap();
        let mut loaded = BriefBook::load(&path).0;
        assert!(!loaded.entries["a"].writing);
        assert_eq!(loaded.unfinished().len(), 2);
        assert_eq!((b.retry("a"), loaded.retry("a")), (None, Some((keys(&["#805"]), None))));

        std::fs::write(&path, "{oops").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let (loaded, warning) = BriefBook::load(&path);
        assert_eq!(loaded, BriefBook::default());
        let warning = warning.expect("a warning");
        assert!(warning.starts_with("The saved briefs couldn't be read ("), "{warning}");
        assert!(warning.contains("). They were moved to briefs.json.unreadable-"), "{warning}");
        assert!(warning.ends_with(", and the briefs started empty."), "{warning}");
        assert!(!path.exists());
        b.save(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_without_some_fields_loads() {
        let dir = tmp("fields");
        let path = dir.join("briefs.json");
        let mut b = linked(1);
        b.report("a", "The hero is done.", T);
        b.found("a", Source::Task, Some(issue(2)), T);
        b.save(&path).unwrap();
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for (at, field) in [
            ("/entries/a/issue", "read_at"),
            ("/entries/a/reports/0", "at"),
            ("/entries/a", "generation"),
            // Not in the first builds with briefs.
            ("", "count"),
            ("/entries/a", "dismissed"),
            ("/entries/a", "decided"),
            ("/entries/a", "task"),
            ("/entries/a/suggestion", "source"),
        ] {
            let removed = v.pointer_mut(at).unwrap().as_object_mut().unwrap().remove(field);
            assert!(removed.is_some(), "{at}/{field}");
        }
        std::fs::write(&path, v.to_string()).unwrap();
        let (mut loaded, warning) = BriefBook::load(&path);
        assert_eq!(warning, None);
        assert_eq!((key(&loaded).as_deref(), so_far(&loaded)), (Some("#1"), vec!["The hero is done.".to_string()]));
        assert_eq!(info(&loaded).suggestion.unwrap().issue.key, "#2");
        // What named it isn't known, so it's left to the user.
        loaded.reread("#1", &closed(1), &["a".into()], T);
        loaded.take_over("a", false);
        assert_eq!((key(&loaded).as_deref(), info(&loaded).suggestion.unwrap().switch), (Some("#1"), false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_set_aside_stays() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp("stuck");
        let path = dir.join("briefs.json");
        std::fs::write(&path, "{oops").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (loaded, warning) = BriefBook::load(&path);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(loaded, BriefBook::default());
        let warning = warning.expect("a warning");
        assert!(warning.ends_with(") and were left as they are. New briefs aren't saved until cthux restarts."), "{warning}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{oops");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
