//! The question an agent asks in the text that ends its turn.

use crate::agent::text::cut;
use crate::headline::{ends_sentence, fence, is_heading, plain};
use cthux_proto::OpenQuestion;

const MAX_LINE_CHARS: usize = 160;
const MAX_TEXT_CHARS: usize = 2000;
/// Agents often add a paragraph after the question ("Or say so if …").
const PARAGRAPHS: usize = 2;
/// Stands for a `?` in code while a line is taken apart.
const CODE_MARK: char = '\u{e000}';

/// The question in the last paragraphs of a report, the last one first;
/// None if they ask nothing. Code, web addresses, quotes, headings and tables
/// don't count. Expects a cleaned text (`clean_text`).
pub fn open_question(report: &str) -> Option<OpenQuestion> {
    paragraphs(report).iter().rev().take(PARAGRAPHS).find_map(|lines| {
        let line = lines.iter().find_map(|l| asking_sentence(l))?;
        Some(OpenQuestion { line: cut(&line, MAX_LINE_CHARS), text: cut(&lines.join("\n"), MAX_TEXT_CHARS), context: Some(report.into()) })
    })
}

/// The paragraphs that hold words, without code blocks.
fn paragraphs(report: &str) -> Vec<Vec<&str>> {
    let mut all = vec![vec![]];
    let mut code_block: Option<&str> = None;
    for line in report.lines() {
        let bare = line.trim();
        if let Some(mark) = code_block {
            if bare.strip_prefix(mark).is_some_and(|rest| rest.bytes().all(|b| b == mark.as_bytes()[0])) {
                code_block = None;
            }
            continue;
        }
        code_block = fence(bare);
        if code_block.is_some() || bare.is_empty() {
            all.push(vec![]);
        } else {
            all.last_mut().expect("never empty").push(line.trim_end());
        }
    }
    all.retain(|p| p.iter().any(|l| l.contains(char::is_alphanumeric)));
    all
}

/// The first sentence of a line that asks something, as plain text.
fn asking_sentence(line: &str) -> Option<String> {
    let start = line.trim_start();
    if start.starts_with(['>', '|']) || is_heading(start) {
        return None;
    }
    let text = plain(&with_code_marks(line));
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let (sentence, after) = rest.split_at(sentence_len(rest));
        if asks(sentence) {
            return Some(sentence.trim().replace(CODE_MARK, "?"));
        }
        rest = after;
    }
    None
}

/// `line` with every `?` in code as `CODE_MARK`. Code ends at as many
/// backticks as it began with; without them, it is none.
fn with_code_marks(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('`') {
        let (before, from) = rest.split_at(at);
        let inner = from.trim_start_matches('`');
        let ticks = &from[..from.len() - inner.len()];
        out.push_str(before);
        out.push_str(ticks);
        rest = inner;
        if let Some(end) = closing_ticks(inner, ticks.len()) {
            out.push_str(&inner[..end].replace('?', &CODE_MARK.to_string()));
            out.push_str(ticks);
            rest = &inner[end + ticks.len()..];
        }
    }
    out + rest
}

/// Where a run of exactly `n` backticks starts in `s`.
fn closing_ticks(s: &str, n: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(i) = s[at..].find('`') {
        let start = at + i;
        let run = s[start..].bytes().take_while(|&b| b == b'`').count();
        if run == n {
            return Some(start);
        }
        at = start + run;
    }
    None
}

/// The length of the sentence `text` starts with; an abbreviation like the
/// ones in `z. B. this` or `e.g. That` doesn't end it.
fn sentence_len(text: &str) -> usize {
    let ends = text.match_indices(['.', '!', '?']).filter(|(i, _)| ends_sentence(&text[*i..]));
    let end = ends.map(|(i, _)| i).find(|&i| !(text[i..].starts_with('.') && is_abbreviation(&text[..i])));
    end.map_or(text.len(), |i| i + 1)
}

/// `before` ends in a single letter: `z`, `e.g`.
fn is_abbreviation(before: &str) -> bool {
    let mut back = before.chars().rev();
    back.next().is_some_and(char::is_alphabetic) && back.next().is_none_or(|c| !c.is_alphanumeric())
}

/// A question mark ends a word in it. Not one inside an address (`/x?id=1`),
/// in `(?)` or before a closing quote: that question is only quoted.
fn asks(sentence: &str) -> bool {
    sentence.match_indices(['?', '？']).any(|(i, mark)| {
        let (before, after) = (&sentence[..i], &sentence[i + mark.len()..]);
        let after = after.trim_start_matches(['?', '!', '？', '！', '*', '_', ')', ']']);
        let quoted = after.starts_with(['"', '\'', '”', '“', '’', '‘', '»', '«', '」']);
        let after = after.trim_start_matches([',', ';', ':', '.', '–', '—']);
        let ends_word = mark == "？" || after.is_empty() || after.starts_with(char::is_whitespace);
        before.contains(char::is_alphanumeric) && !before.ends_with('(') && !quoted && ends_word
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(report: &str) -> Option<String> {
        open_question(report).map(|q| q.line)
    }

    fn asks_for(report: &str, want: &str) {
        assert_eq!(line(report).as_deref(), Some(want), "{report}");
    }

    #[test]
    fn the_last_two_paragraphs_count() {
        asks_for("All done.\n\nWhich way should I go?", "Which way should I go?");
        asks_for("A or B?\n\nOr if you'd rather I just dive in, say so.", "A or B?");
        asks_for("First?\n\nSecond?", "Second?");
        assert_eq!(line("Shall I?\n\nNo, I looked it up.\n\nAll done."), None);
        assert_eq!(line("All done.\n\nNothing is left."), None);
        assert_eq!(line(""), None);
    }

    #[test]
    fn a_rule_or_a_code_block_is_no_paragraph() {
        asks_for("Shall I run this?\n\n---\n\n```sh\nrm -r x\n\nls\n```\n\nSay so.", "Shall I run this?");
    }

    #[test]
    fn the_sentence_and_its_paragraph() {
        let q = open_question("Built it.\n\n**Next:** all checks pass. Shall I open the **PR** for `main`? If so, say so.\nIt's small.").unwrap();
        assert_eq!(q.line, "Shall I open the PR for main?");
        assert_eq!(q.text, "**Next:** all checks pass. Shall I open the **PR** for `main`? If so, say so.\nIt's small.");
        asks_for("**What I need:**\n1. Are [the PDFs](http://x.de/a?b=1) OK?\n2. Did it scan?", "Are the PDFs OK?");
        asks_for("The mood decides: **what should it feel like?**", "The mood decides: what should it feel like?");
        asks_for("Soll ich z. B. Postgres nehmen? Sonst bleibt es.", "Soll ich z. B. Postgres nehmen?");
        asks_for("Use a database, e.g. Postgres?", "Use a database, e.g. Postgres?");
        asks_for("要我继续吗？", "要我继续吗？");
    }

    #[test]
    fn marks_that_ask_nothing() {
        for text in [
            "See http://x.de/a?id=1 and /list?page=2 for more.",
            "[Open it](http://x.de/a?id=1).",
            "The pattern `colou?r ?` is new.",
            "```\nReally?\n```",
            "Done.\n\n```\nnever closed\n\nReally?",
            "The dialog says \"Really delete?\" now.",
            "Der Dialog fragt „Wirklich löschen?“ und wartet.",
            "The cause (?) is unknown.",
            "Sent this to Ana:\n\n> Can you deploy today?",
            "| Step | Done? |\n|---|---|\n| Build | yes |",
            "## What changed?\n- The button.",
            "Use ``a ? b`` or ``c` ? `` here.",
            "Renamed file?.txt to file.txt.",
            "???",
        ] {
            assert_eq!(line(text), None, "{text}");
        }
        asks_for("Is `a?` right?", "Is a? right?");
        asks_for("Is it up at http://x.de/a?", "Is it up at?");
        asks_for("#87 is next, right?", "#87 is next, right?");
        asks_for("Is it A?, or B", "Is it A?, or B");
        asks_for("An odd ` in here, right?", "An odd in here, right?");
    }

    #[test]
    fn limits() {
        let q = open_question(&format!("{}?", "ü".repeat(3000))).unwrap();
        assert_eq!((q.line.chars().count(), q.text.chars().count()), (MAX_LINE_CHARS, MAX_TEXT_CHARS));
    }
}
