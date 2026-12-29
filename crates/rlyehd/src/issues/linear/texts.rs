//! Issues of a team in texts and folder names.

use crate::issues::{phrases, Mention};
use std::path::Path;

/// What the typed text calls an issue: `linear issue SHOP-12`.
pub(super) const WORD: &str = "linear";
/// What may stand between "work on" and the key.
const FILLERS: &[&str] = &["linear", "issue", "ticket", "the"];
const SITE: &str = "https://linear.app/";

/// The number and the length of the key of team `team` that `s` begins with,
/// in any case. What follows it doesn't matter.
fn key_at(team: &str, s: &str) -> Option<(u64, usize)> {
    let rest = s.get(..team.len()).filter(|t| t.eq_ignore_ascii_case(team)).and_then(|_| s[team.len()..].strip_prefix('-'))?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let number = rest[..digits].parse().ok().filter(|n| *n > 0 && digits <= 9 && !rest.starts_with('0'))?;
    Some((number, team.len() + 1 + digits))
}

/// The number of `key`, if it is one of the team's and nothing else.
pub(super) fn number_of(team: &str, key: &str) -> Option<u64> {
    key_at(team, key).filter(|(_, len)| *len == key.len()).map(|(n, _)| n)
}

pub(super) fn mentions(team: &str, text: &str) -> Vec<Mention> {
    let mut found: Vec<Mention> = Vec::new();
    let mut add = |number: u64, phrase: bool| {
        let key = format!("{team}-{number}");
        match found.iter_mut().find(|m| m.key == key) {
            Some(m) => m.phrase |= phrase,
            None => found.push(Mention { key, phrase }),
        }
    };
    let parent = phrases::parent_key_at(WORD, text, |s| key_at(team, s).map(|(_, len)| len));
    let mut skip = 0;
    for (i, _) in text.char_indices() {
        if i < skip {
            continue;
        }
        let rest = &text[i..];
        if let Some((number, len)) = address_at(team, rest) {
            add(number, phrases::after_work_on(&text[..i], FILLERS));
            skip = i + len;
        } else if let Some((number, len)) = key_at(team, rest).filter(|(_, len)| stands_alone(&text[..i], &rest[*len..])) {
            let phrase = phrases::after_work_on(&text[..i], FILLERS) || parent == Some(i);
            // Sessions made for an issue are called `shop-12`: a small one is
            // the session, unless it is said to work on it.
            if phrase || rest.starts_with(team) {
                add(number, phrase);
            }
            skip = i + len;
        }
    }
    found
}

/// Not a part of a word, a path or a branch.
fn stands_alone(before: &str, after: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut next = after.chars();
    let ends = match next.next() {
        Some('-') => !next.next().is_some_and(word),
        c => !c.is_some_and(word),
    };
    ends && !before.chars().next_back().is_some_and(|c| word(c) || "-/&=?#".contains(c))
}

/// `https://linear.app/<organisation>/issue/<key>`, and what follows up to a space.
fn address_at(team: &str, s: &str) -> Option<(u64, usize)> {
    let (_, path) = s.strip_prefix(SITE)?.split_once('/')?;
    let key = path.strip_prefix("issue/")?;
    let (number, len) = key_at(team, key)?;
    let ends = !key[len..].starts_with(|c: char| c.is_alphanumeric());
    let length = s.find(char::is_whitespace).unwrap_or(s.len());
    // The parts above may lie in a later address.
    (ends && s.len() - key.len() < length).then_some((number, length))
}

/// The issue that the innermost folder of `cwd` below `workspace` is named for.
pub(super) fn from_folder(team: &str, cwd: &Path, workspace: &Path) -> Option<String> {
    let below = cwd.strip_prefix(workspace).ok()?;
    below.components().rev().find_map(|c| {
        let name = c.as_os_str().to_str()?;
        let (number, len) = key_at(team, name)?;
        (len == name.len() || name[len..].starts_with('-')).then(|| format!("{team}-{number}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cthux_proto::{IssueRef, SubIssues};

    fn found(text: &str) -> Vec<(String, bool)> {
        mentions("SHOP", text).into_iter().map(|m| (m.key, m.phrase)).collect()
    }

    #[test]
    fn mentions_are_found() {
        for text in ["see SHOP-754", "SHOP-754", "(SHOP-754)", "SHOP-754: E2E", "https://linear.app/acme/issue/SHOP-754/some-title", "https://linear.app/acme/issue/shop-754"] {
            assert_eq!(found(text), [("SHOP-754".into(), false)], "{text}");
        }
        for text in [
            "work on SHOP-754",
            "Please work on shop-754 now",
            "work on linear issue shop-754",
            "work on the ticket SHOP-754.",
            "work on https://linear.app/acme/issue/SHOP-754/some-title",
        ] {
            assert_eq!(found(text), [("SHOP-754".into(), true)], "{text}");
        }
        assert_eq!(found("ä SHOP-1, then SHOP-2 and SHOP-1"), [("SHOP-1".into(), false), ("SHOP-2".into(), false)]);
    }

    #[test]
    fn what_only_looks_like_one_isnt() {
        for text in [
            "ask shop-754 to rebase",
            "ADR-040",
            "work on ADR-040",
            "#12",
            "work on #12",
            "XSHOP-754",
            "SHOP-754x",
            "SHOP-0",
            "SHOP-",
            "SHOP-1234567890",
            "torstenwolter/SHOP-754-e2e",
            "SHOP-754-e2e",
            "src/SHOP-754",
            "https://linear.app/acme/issue/WEB-754/x",
            "https://linear.app/acme/team/WEB and /issue/SHOP-754",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn what_a_drop_types_is_recognised() {
        let mut issue = IssueRef { key: "SHOP-754".into(), title: "T".into(), url: String::new(), open: true, subs: None };
        assert_eq!(phrases::phrase(WORD, &issue), "work on linear issue SHOP-754");
        assert_eq!(found(&phrases::phrase(WORD, &issue)), [("SHOP-754".into(), true)]);
        issue.subs = Some(SubIssues { done: 1, total: 3 });
        let text = "Read linear issue SHOP-754 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.";
        assert_eq!(phrases::phrase(WORD, &issue), text);
        assert_eq!(found(text), [("SHOP-754".into(), true)]);
    }

    #[test]
    fn folders_name_an_issue() {
        let of = |cwd: &str| from_folder("SHOP", Path::new(cwd), Path::new("/w"));
        for (cwd, key) in [
            ("/w/.claude/worktrees/shop-469", "SHOP-469"),
            ("/w/SHOP-469-fix/src", "SHOP-469"),
            ("/w/shop-523-spike", "SHOP-523"),
            ("/w/shop-1/shop-2", "SHOP-2"),
        ] {
            assert_eq!(of(cwd).as_deref(), Some(key), "{cwd}");
        }
        for cwd in ["/w/workshop-4", "/w/shop-x", "/w/shop-4x", "/w", "/shop-1"] {
            assert_eq!(of(cwd), None, "{cwd}");
        }
    }
}
