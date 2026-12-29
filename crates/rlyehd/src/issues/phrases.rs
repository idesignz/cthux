//! What is typed into a session to have it work on an issue, and how that is
//! recognised when it comes back as a prompt. `word` names the tracker: `gh`.

use cthux_proto::{IssueRef, SubIssues};

/// How the text for an issue with open sub-issues goes on after its key.
const PARENT: &str = " and its open sub-issues";

pub fn phrase(word: &str, issue: &IssueRef) -> String {
    let key = &issue.key;
    match issue.subs {
        Some(SubIssues { done, total }) if done < total => {
            format!("Read {word} issue {key}{PARENT} and suggest how to split them across sessions. Don't start working on it until I say so.")
        }
        _ => format!("work on {word} issue {key}"),
    }
}

/// `before` ends with `work on`, then only `fillers`.
pub fn after_work_on(before: &str, fillers: &[&str]) -> bool {
    let mut words = before.split_whitespace().rev().map(str::to_ascii_lowercase);
    let mut w = words.next();
    while w.as_deref().is_some_and(|w| fillers.contains(&w)) {
        w = words.next();
    }
    w.as_deref() == Some("on") && words.next().as_deref() == Some("work")
}

/// Where the key is if `text` begins as `phrase` does for an issue with open
/// sub-issues, in any case. `key`: the length of the one that a text begins with.
pub fn parent_key_at(word: &str, text: &str, key: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let begins = |s: &str, with: &str| s.get(..with.len()).is_some_and(|s| s.eq_ignore_ascii_case(with));
    let before = format!("Read {word} issue ");
    let at = text.len() - text.trim_start().len();
    if !begins(&text[at..], &before) {
        return None;
    }
    let at = at + before.len();
    let len = key(&text[at..])?;
    begins(&text[at + len..], PARENT).then_some(at)
}
