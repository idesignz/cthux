//! The first sentence of a report, for "So far" in a brief. Reports mostly
//! open with their result, so that sentence, word for word, says better than
//! a summary what was done (`docs/spike/briefs-facts.md`).

use crate::agent::text::cut;

const MAX_CHARS: usize = 160;

/// The first sentence of a report, as plain text; None if there is none.
/// Headings, tables, rules and code blocks are no sentences. Expects a
/// cleaned text (`clean_text`).
pub fn headline(report: &str) -> Option<String> {
    let mut code_block: Option<&str> = None;
    for line in report.lines().map(str::trim) {
        if let Some(fence) = code_block {
            // Closed by at least as many of the same mark, and nothing else.
            if line.strip_prefix(fence).is_some_and(|rest| rest.bytes().all(|b| b == fence.as_bytes()[0])) {
                code_block = None;
            }
            continue;
        }
        code_block = fence(line);
        if code_block.is_some() || is_heading(line) || line.starts_with('|') {
            continue;
        }
        let text = plain(line);
        let text = first_sentence(&text).trim_end_matches([':', ' ']);
        // A rule has nothing to read either.
        if text.contains(char::is_alphanumeric) {
            return Some(cut(text, MAX_CHARS));
        }
    }
    None
}

/// The marks that open a code block. Three backticks with another one behind
/// them are code within a line.
pub(crate) fn fence(line: &str) -> Option<&str> {
    let mark = line.chars().next().filter(|c| "`~".contains(*c))?;
    let n = line.len() - line.trim_start_matches(mark).len();
    (n >= 3 && (mark == '~' || !line[n..].contains('`'))).then(|| &line[..n])
}

/// `# …` to `###### …`; `#410 is …` is an issue.
pub(crate) fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && (rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// `line` without list and quote marks, `**`, `` ` `` and addresses.
pub(crate) fn plain(line: &str) -> String {
    let mut line = line;
    while let Some(rest) = after_mark(line) {
        line = rest.trim_start();
    }
    let text = without_link_addresses(line).replace("**", "").replace('`', "");
    without_web_addresses(&text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What follows a `>`, `-`, `*`, `+`, `1.` or `1)` at the start.
fn after_mark(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix('>') {
        return Some(rest);
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = match digits {
        0 => line.strip_prefix(['-', '*', '+']),
        _ => line[digits..].strip_prefix(['.', ')']),
    };
    rest.filter(|r| r.starts_with(char::is_whitespace))
}

/// `[text](address)` becomes `text`.
fn without_link_addresses(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(mid) = rest.find("](") {
        let address = &rest[mid + 2..];
        let (Some(open), Some(end)) = (rest[..mid].rfind('['), closing_bracket(address)) else {
            out.push_str(&rest[..mid + 2]);
            rest = address;
            continue;
        };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..mid]);
        rest = &address[end + 1..];
    }
    out + rest
}

/// Where the `)` is that closes a bracket opened before `s`.
fn closing_bracket(s: &str) -> Option<usize> {
    let mut open = 1;
    s.char_indices().find_map(|(i, c)| {
        open += i32::from(c == '(') - i32::from(c == ')');
        (open == 0).then_some(i)
    })
}

/// `text` without web addresses and the brackets around them. The sentence
/// goes on behind one, as in "Merged <address>, but the deploy failed."
fn without_web_addresses(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = ["https://", "http://"].iter().filter_map(|p| rest.find(p)).min() {
        out.push_str(&rest[..at]);
        let mut before = out.trim_end();
        let mut after = &rest[at + address_len(&rest[at..])..];
        let brackets = [('(', ')'), ('<', '>'), ('[', ']')];
        if let Some((b, a)) = brackets.iter().find_map(|(o, c)| Some((before.strip_suffix(*o)?, after.strip_prefix(*c)?))) {
            (before, after) = (b.trim_end(), a);
        }
        if after.trim().is_empty() || ends_sentence(after) {
            before = before.trim_end_matches([':', ' ']);
        }
        if before.is_empty() {
            after = after.trim_start_matches(|c: char| c.is_whitespace() || PUNCTUATION.contains(&c));
        }
        out.truncate(before.len());
        if !after.starts_with(PUNCTUATION) && !after.starts_with(')') {
            out.push(' ');
        }
        rest = after;
    }
    out + rest
}

const PUNCTUATION: [char; 6] = ['.', ',', ';', ':', '!', '?'];

/// The length of the web address `s` starts with. Punctuation at its end
/// belongs to the sentence, and so does a bracket it didn't open.
fn address_len(s: &str) -> usize {
    let end = s.find(|c: char| c.is_whitespace() || "<>\"".contains(c)).unwrap_or(s.len());
    let mut address = &s[..end];
    loop {
        let not_opened = |open: char, close: char| address.matches(close).count() > address.matches(open).count();
        let shorter = address
            .strip_suffix(PUNCTUATION)
            .or_else(|| address.strip_suffix(')').filter(|_| not_opened('(', ')')))
            .or_else(|| address.strip_suffix(']').filter(|_| not_opened('[', ']')));
        match shorter {
            Some(s) => address = s,
            None => return address.len(),
        }
    }
}

/// `s` starts with a `.`, `!` or `?` that ends a sentence: nothing follows,
/// or a space and a capital letter. So not the ones in `v1.1.0` or `e.g. this`.
pub(crate) fn ends_sentence(s: &str) -> bool {
    let Some(rest) = s.strip_prefix(['.', '!', '?']) else {
        return false;
    };
    let next = rest.trim_start();
    next.is_empty() || (next.len() < rest.len() && next.starts_with(char::is_uppercase))
}

fn first_sentence(text: &str) -> &str {
    let end = text.match_indices(['.', '!', '?']).map(|(i, _)| i).find(|i| ends_sentence(&text[*i..]));
    end.map_or(text, |i| &text[..=i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(report: &str) -> String {
        headline(report).unwrap_or_else(|| "(none)".into())
    }

    #[test]
    fn headlines_from_reports() {
        assert_eq!(
            h("The PR for part 2 is open and GitHub reports it as mergeable: https://github.com/o/r/pull/859"),
            "The PR for part 2 is open and GitHub reports it as mergeable"
        );
        assert_eq!(h("**#410 is finished and closed.** All ten items are done."), "#410 is finished and closed.");
        assert_eq!(h("#846 is merged and everything after it is done:\n\n- a\n- b"), "#846 is merged and everything after it is done");
        assert_eq!(h("## Result\n\nBuilt v1.1.0 for the host. Next up: tests."), "Built v1.1.0 for the host.");
        assert_eq!(headline("| PR | State |\n|---|---|\n| 859 | open |"), None);
    }

    #[test]
    fn what_is_no_sentence_is_skipped() {
        assert_eq!(h("\n  \n---\n***\n___\n###\n# Title\nText"), "Text");
        assert_eq!(h("```sh\ncargo test\n```\nAll green."), "All green.");
        assert_eq!(h("````md\n```\nx\n```\n````\n~~~\ny\n~~~\nAll green."), "All green.");
        assert_eq!(headline("```\nnever closed"), None);
        assert_eq!(headline(""), None);
        assert_eq!(h("https://github.com/o/r/pull/859\nIt's open."), "It's open.");
    }

    #[test]
    fn marks_go() {
        assert_eq!(h("- **Done:** the `main` branch"), "Done: the main branch");
        assert_eq!(h("* one"), "one");
        assert_eq!(h("+ one"), "one");
        assert_eq!(h("12. one"), "one");
        assert_eq!(h("2) one"), "one");
        assert_eq!(h("> - one"), "one");
        assert_eq!(h("3.5 GB\tare   free"), "3.5 GB are free");
        assert_eq!(h("-5 degrees"), "-5 degrees");
        // Open or ticked matters, so that stays.
        assert_eq!(h("- [ ] write tests"), "[ ] write tests");
    }

    #[test]
    fn link_addresses_go() {
        assert_eq!(h("[PR 859](https://x.de/a_(b)) is open: all green. More."), "PR 859 is open: all green.");
        assert_eq!(h("See [the plan](docs/plan.md) and [this](x)"), "See the plan and this");
        assert_eq!(h("a[0] and [b](unclosed"), "a[0] and [b](unclosed");
    }

    #[test]
    fn web_addresses_go() {
        // In the middle of a sentence, which goes on.
        assert_eq!(h("The PR https://github.com/o/r/pull/859 is merged"), "The PR is merged");
        assert_eq!(h("Merged https://github.com/o/r/pull/859, but the deploy failed."), "Merged, but the deploy failed.");
        assert_eq!(h("The PR (https://x.de/1) is open"), "The PR is open");
        assert_eq!(h("The PR (see https://x.de/1) is open"), "The PR (see) is open");
        assert_eq!(h("The docs https://x.de/a_(b) are new"), "The docs are new");
        assert_eq!(h("Both https://x.de/1 and http://x.de/2 failed"), "Both and failed");
        assert_eq!(h("Next: https://x.de/1 needs a review"), "Next: needs a review");
        // At its end.
        assert_eq!(h("The backend PR is open: https://github.com/o/r/pull/853. It merges cleanly."), "The backend PR is open.");
        assert_eq!(h("The backend PR is open: (https://x.de/853)."), "The backend PR is open.");
        assert_eq!(h("Opened <http://x.de/1>. It waits."), "Opened.");
        assert_eq!(h("Opened: **https://x.de/1**"), "Opened");
        assert_eq!(h("It's open : https://x.de/1"), "It's open");
        assert_eq!(h("Merged. See https://x.de/1 for more"), "Merged.");
        assert_eq!(h("Is https://x.de/1 up? Yes."), "Is up?");
        assert_eq!(h("https://x.de/1. It's open."), "It's open.");
    }

    #[test]
    fn where_a_sentence_ends() {
        assert_eq!(h("Works, e.g. this one. Übrig: nichts."), "Works, e.g. this one.");
        assert_eq!(h("Is it done? Yes!"), "Is it done?");
        assert_eq!(h("Done! It works."), "Done!");
        assert_eq!(h("Merged. #847 is next"), "Merged. #847 is next");
        assert_eq!(h("No end\nNext line."), "No end");
    }

    #[test]
    fn at_most_160_characters() {
        let text = h(&"ü".repeat(161));
        assert_eq!((text.chars().count(), text.chars().last()), (160, Some('…')));
        assert_eq!(h(&"ü".repeat(160)), "ü".repeat(160));
    }
}
