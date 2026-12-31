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

/// For an orchestrator, while sessions for the sub-issues `subs` start below it.
pub fn lead_phrase(word: &str, issue: &IssueRef, subs: &[String]) -> String {
    let (sessions, them) = if subs.len() == 1 { ("a session", "it") } else { ("sessions", "them") };
    let keys = match subs {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => subs.concat(),
    };
    let key = &issue.key;
    format!("Read {word} issue {key}{PARENT}. cthux is starting {sessions} below you for {keys}. Coordinate {them}, and don't work on the sub-issues yourself.")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_for_a_lead() {
        let issue = IssueRef { key: "#403".into(), ..IssueRef::default() };
        let text = |subs: &[&str]| lead_phrase("gh", &issue, &subs.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            text(&["#407"]),
            "Read gh issue #403 and its open sub-issues. cthux is starting a session below you for #407. Coordinate it, and don't work on the sub-issues yourself."
        );
        let two = text(&["#407", "#412"]);
        assert!(two.contains(" is starting sessions below you for #407 and #412. Coordinate them, "), "{two}");
        assert!(text(&["#1", "#2", "#3"]).contains(" for #1, #2 and #3. "));
        assert_eq!(parent_key_at("gh", &two, |s| s.starts_with("#403").then_some(4)), Some("Read gh issue ".len()));
    }
}
