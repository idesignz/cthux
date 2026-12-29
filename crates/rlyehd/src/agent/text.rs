//! Text cleaning shared by every adapter and by message texts: what could
//! garble or disguise a line where it is shown is dropped here.

/// `s` without what could garble or disguise it where it is shown:
/// - escape sequences with their payloads (CSI, OSC, DCS, SOS, PM, APC and
///   any other `ESC` sequence, also in their one-char C1 forms); an
///   unterminated string drops to the end of the input;
/// - control characters other than `\n` and `\t`; `\r\n` and a lone `\r`
///   become `\n`;
/// - format characters (`is_format_char`: bidi controls, zero-width marks).
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    skip_csi(&mut chars);
                }
                Some(']') => {
                    chars.next();
                    skip_string(&mut chars, true);
                }
                Some('P' | 'X' | '^' | '_') => {
                    chars.next();
                    skip_string(&mut chars, false);
                }
                _ => {
                    // Intermediates, then a final byte.
                    while chars.next_if(|f| ('\u{20}'..='\u{2f}').contains(f)).is_some() {}
                    chars.next_if(|f| ('\u{30}'..='\u{7e}').contains(f));
                }
            },
            '\u{9b}' => skip_csi(&mut chars),
            '\u{9d}' => skip_string(&mut chars, true),
            '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars, false),
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() || is_format_char(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// `s` with what one can't see written out, as `\u{200b}`: control and format
/// characters other than `\n` and `\t`, and those that are blank or change
/// the one before. For what the user is to allow, which
/// `clean_text` would show as something else than it is.
pub fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() && !matches!(c, '\n' | '\t') || is_format_char(c) || is_blank(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// Looks like a space or like nothing, and isn't a space.
fn is_blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, ' ' | '\n' | '\t')
        || matches!(u32::from(c), 0x34F | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFFA0 | 0xE0100..=0xE01EF)
}

/// Parameters and intermediates of a CSI sequence, then its final byte.
fn skip_csi(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while let Some(&f) = chars.peek() {
        if !('\u{20}'..='\u{7e}').contains(&f) {
            break;
        }
        chars.next();
        if ('\u{40}'..='\u{7e}').contains(&f) {
            break;
        }
    }
}

/// A string sequence up to its terminator: ST (`ESC \` or U+009C), and for
/// an OSC (`bel`) also BEL. Without one, to the end of the input.
fn skip_string(chars: &mut std::iter::Peekable<std::str::Chars>, bel: bool) {
    while let Some(c) = chars.next() {
        match c {
            '\u{9c}' => return,
            '\u{7}' if bel => return,
            '\u{1b}' if chars.next_if_eq(&'\\').is_some() => return,
            _ => {}
        }
    }
}

/// The first line of `clean_text(s)` with anything on it, whitespace
/// collapsed to single spaces.
pub fn first_line(s: &str) -> Option<String> {
    clean_text(s).lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).find(|l| !l.is_empty())
}

/// At most `max` chars, ending in `…` when cut.
pub fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Unicode category Cf (format): bidi controls, zero-width marks, tag
/// characters and the like. They reorder or hide text.
pub fn is_format_char(c: char) -> bool {
    matches!(u32::from(c),
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF
        | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_text_drops_sequences_and_format_chars() {
        assert_eq!(clean_text("a\x1b]0;title\x07b"), "ab");
        assert_eq!(clean_text("a\x1b]0;title\x1b\\b"), "ab");
        assert_eq!(clean_text("a\x1bPq#0;2\x1b\\b"), "ab");
        assert_eq!(clean_text("a\x1b_app\u{9c}b"), "ab");
        assert_eq!(clean_text("a\x1b[31;1mb\x1b[0m"), "ab");
        assert_eq!(clean_text("a\u{9b}31mb"), "ab");
        assert_eq!(clean_text("a\u{9d}0;t\x07b"), "ab");
        assert_eq!(clean_text("a\x1b(Bb"), "ab");
        assert_eq!(clean_text("a\x1b]8;;http://x"), "a");
        assert_eq!(clean_text("a\x1b\nb"), "a\nb");
        assert_eq!(clean_text("a\u{ad}b\u{2061}c\u{e0041}d"), "abcd");
        assert_eq!(clean_text("l1\r\nl2\rl3\tx"), "l1\nl2\nl3\tx");
        assert_eq!(clean_text("a\x07\x00\x7fb"), "ab");
    }

    #[test]
    fn first_line_collapses_and_skips_empty_lines() {
        assert_eq!(first_line("\u{200b}\x1b\n  a \t b \nc").as_deref(), Some("a b"));
        assert_eq!(first_line(" \n\u{200f}"), None);
    }

    #[test]
    fn cut_ends_in_an_ellipsis() {
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("abcd", 3), "ab…");
    }

    #[test]
    fn is_format_char_matches_the_list() {
        let ranges: [(u32, u32); 21] = [
            (0xAD, 0xAD), (0x600, 0x605), (0x61C, 0x61C), (0x6DD, 0x6DD), (0x70F, 0x70F), (0x890, 0x891),
            (0x8E2, 0x8E2), (0x180E, 0x180E), (0x200B, 0x200F), (0x202A, 0x202E), (0x2060, 0x2064),
            (0x2066, 0x206F), (0xFEFF, 0xFEFF), (0xFFF9, 0xFFFB), (0x110BD, 0x110BD), (0x110CD, 0x110CD),
            (0x13430, 0x1343F), (0x1BCA0, 0x1BCA3), (0x1D173, 0x1D17A), (0xE0001, 0xE0001), (0xE0020, 0xE007F),
        ];
        let f = |n: u32| char::from_u32(n).is_some_and(is_format_char);
        for (lo, hi) in ranges {
            assert!(f(lo) && f(hi), "{lo:x}..{hi:x} ends");
            assert!(!f(lo - 1) || ranges.iter().any(|(l, h)| (l..=h).contains(&&(lo - 1))), "{:x} before", lo - 1);
            assert!(!f(hi + 1) || ranges.iter().any(|(l, h)| (l..=h).contains(&&(hi + 1))), "{:x} after", hi + 1);
        }
        assert!(f(0x2064) && !f(0x2065) && f(0x2066));
        assert!(!f(0xAC) && !f(0xAE) && !f(0x606) && !f(0xE0000) && !f(0xE0002) && !f(0xE007F + 1));
        assert!(!f('a' as u32) && !f(0x20));
    }
}
