//! Terminal modes the child has set, tracked from its output, so a replay
//! that starts after the ring's cut can restore them first: DEC private
//! modes (`CSI ? Pm h` / `l`: bracketed paste, focus events, cursor
//! visibility, mouse, alternate screen…), the kitty keyboard flags stack
//! (`CSI > Ps u` push, `CSI < Ps u` pop, `CSI = Ps ; Ps u` set) and xterm's
//! modifyOtherKeys (`CSI > 4 ; Ps m`). Sequences may be split across reads.

use std::collections::BTreeMap;
use std::io::Write;

/// Most DEC modes tracked (new ones past it are ignored).
const MAX_DEC_MODES: usize = 64;
/// Deepest kitty flags stack (the oldest entry goes, as in kitty).
const MAX_KITTY: usize = 16;
/// Most parameters per sequence (more make it ignored).
const MAX_PARAMS: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Modes {
    dec: BTreeMap<u16, bool>,
    kitty: Vec<u32>,
    modify_other_keys: Option<u32>,
    parser: Parser,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Esc,
    Csi,
    /// OSC, DCS, SOS, PM or APC: up to BEL or ESC.
    Str,
}

#[derive(Debug, Clone, Default)]
struct Parser {
    state: State,
    /// `?`, `>`, `<` or `=` right after `CSI`, else 0.
    prefix: u8,
    params: Vec<Option<u32>>,
    cur: Option<u32>,
    /// Intermediate bytes, a misplaced prefix or too many params: a
    /// sequence this table doesn't track.
    other: bool,
}

impl Modes {
    pub fn feed(&mut self, bytes: impl IntoIterator<Item = u8>) {
        for b in bytes {
            self.byte(b);
        }
    }

    fn byte(&mut self, b: u8) {
        let p = &mut self.parser;
        match p.state {
            State::Ground => {
                if b == 0x1b {
                    p.state = State::Esc;
                }
            }
            State::Esc => {
                p.state = State::Ground;
                match b {
                    b'[' => {
                        // Keeps `params`' allocation: this runs for every SGR.
                        p.state = State::Csi;
                        p.prefix = 0;
                        p.params.clear();
                        p.cur = None;
                        p.other = false;
                    }
                    b']' | b'P' | b'X' | b'^' | b'_' => p.state = State::Str,
                    b'c' => self.reset(),
                    0x1b => p.state = State::Esc,
                    _ => {}
                }
            }
            State::Csi => match b {
                b'0'..=b'9' => p.cur = Some(p.cur.unwrap_or(0).saturating_mul(10).saturating_add(u32::from(b - b'0'))),
                b';' | b':' => {
                    if p.params.len() < MAX_PARAMS {
                        p.params.push(p.cur.take());
                    } else {
                        p.other = true;
                    }
                }
                b'<'..=b'?' => {
                    if p.prefix == 0 && p.params.is_empty() && p.cur.is_none() {
                        p.prefix = b;
                    } else {
                        p.other = true;
                    }
                }
                0x20..=0x2f => p.other = true,
                0x40..=0x7e => {
                    p.state = State::Ground;
                    if !p.other {
                        let prefix = p.prefix;
                        let mut params = std::mem::take(&mut p.params);
                        params.push(p.cur.take());
                        self.dispatch(prefix, &params, b);
                        self.parser.params = params;
                    }
                }
                0x1b => p.state = State::Esc,
                0x18 | 0x1a => p.state = State::Ground,
                // Other controls run inside a sequence without ending it.
                _ => {}
            },
            State::Str => match b {
                0x07 | 0x18 | 0x1a => p.state = State::Ground,
                0x1b => p.state = State::Esc,
                _ => {}
            },
        }
    }

    fn dispatch(&mut self, prefix: u8, params: &[Option<u32>], fin: u8) {
        let arg = |i: usize| params.get(i).copied().flatten();
        match (prefix, fin) {
            (b'?', b'h' | b'l') => {
                for m in params.iter().filter_map(|p| p.and_then(|p| u16::try_from(p).ok())) {
                    if self.dec.len() < MAX_DEC_MODES || self.dec.contains_key(&m) {
                        self.dec.insert(m, fin == b'h');
                    }
                }
            }
            (b'>', b'u') => {
                if self.kitty.len() == MAX_KITTY {
                    self.kitty.remove(0);
                }
                self.kitty.push(arg(0).unwrap_or(0));
            }
            (b'<', b'u') => {
                let n = arg(0).unwrap_or(1).max(1) as usize;
                self.kitty.truncate(self.kitty.len().saturating_sub(n));
            }
            (b'=', b'u') => {
                let flags = arg(0).unwrap_or(0);
                let how = arg(1).unwrap_or(1);
                if !(1..=3).contains(&how) {
                    return;
                }
                if self.kitty.is_empty() {
                    self.kitty.push(0);
                }
                let top = self.kitty.last_mut().expect("not empty");
                match how {
                    1 => *top = flags,
                    2 => *top |= flags,
                    _ => *top &= !flags,
                }
            }
            // `CSI > m` resets every resource, `CSI > 4 m` modifyOtherKeys.
            (b'>', b'm') => match (arg(0), arg(1)) {
                (None, _) | (Some(4), None) => self.modify_other_keys = None,
                (Some(4), Some(n)) => self.modify_other_keys = Some(n),
                _ => {}
            },
            (b'>', b'n') if arg(0) == Some(4) => self.modify_other_keys = None,
            _ => {}
        }
    }

    /// `ESC c`: the terminal is back to its defaults.
    fn reset(&mut self) {
        self.dec.clear();
        self.kitty.clear();
        self.modify_other_keys = None;
    }

    /// Sequences that put a terminal fresh from a reset into this state.
    pub fn restore(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (m, on) in &self.dec {
            let _ = write!(out, "\x1b[?{m}{}", if *on { 'h' } else { 'l' });
        }
        for f in &self.kitty {
            let _ = write!(out, "\x1b[>{f}u");
        }
        if let Some(n) = self.modify_other_keys {
            let _ = write!(out, "\x1b[>4;{n}m");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Modes;

    fn after(bytes: &[u8]) -> Vec<u8> {
        let mut m = Modes::default();
        m.feed(bytes.iter().copied());
        m.restore()
    }

    fn s(b: &[u8]) -> String {
        String::from_utf8_lossy(b).escape_debug().to_string()
    }

    #[test]
    fn dec_private_modes_with_several_params() {
        assert_eq!(s(&after(b"\x1b[?1;2004;1004h\x1b[?1l\x1b[?25l")), s(b"\x1b[?1l\x1b[?25l\x1b[?1004h\x1b[?2004h"));
        assert_eq!(after(b""), b"");
        // No params, or one out of range: nothing.
        assert_eq!(after(b"\x1b[?h\x1b[?99999h"), b"");
    }

    #[test]
    fn kitty_keyboard_stack() {
        assert_eq!(s(&after(b"\x1b[>1u\x1b[>3u")), s(b"\x1b[>1u\x1b[>3u"));
        assert_eq!(s(&after(b"\x1b[>1u\x1b[>3u\x1b[<u")), s(b"\x1b[>1u"));
        // `=`: set (1, the default), or (2), and-not (3) on the top entry.
        assert_eq!(s(&after(b"\x1b[>1u\x1b[=5;2u")), s(b"\x1b[>5u"));
        assert_eq!(s(&after(b"\x1b[>7u\x1b[=4;3u")), s(b"\x1b[>3u"));
        assert_eq!(s(&after(b"\x1b[>7u\x1b[=2u")), s(b"\x1b[>2u"));
        // On an empty stack `=` sets the base entry, as in kitty.
        assert_eq!(s(&after(b"\x1b[=2u")), s(b"\x1b[>2u"));
        assert_eq!(after(b"\x1b[>1u\x1b[>2u\x1b[<10u"), b"");
        // `CSI > u` pushes 0; `CSI < 0 u` pops one; the query changes nothing.
        assert_eq!(s(&after(b"\x1b[>u\x1b[?u")), s(b"\x1b[>0u"));
        assert_eq!(after(b"\x1b[>1u\x1b[<0u"), b"");
    }

    #[test]
    fn kitty_stack_is_bounded() {
        let mut input = Vec::new();
        for i in 1..=40 {
            input.extend_from_slice(format!("\x1b[>{i}u").as_bytes());
        }
        let out = String::from_utf8(after(&input)).unwrap();
        assert_eq!(out.matches("\x1b[>").count(), 16);
        // The oldest entries were evicted.
        assert!(out.starts_with("\x1b[>25u") && out.ends_with("\x1b[>40u"), "{out:?}");
    }

    #[test]
    fn modify_other_keys() {
        assert_eq!(s(&after(b"\x1b[>4;2m")), s(b"\x1b[>4;2m"));
        assert_eq!(after(b"\x1b[>4;2m\x1b[>4m"), b"");
        assert_eq!(after(b"\x1b[>4;2m\x1b[>4n"), b"");
        assert_eq!(after(b"\x1b[>4;1m\x1b[>m"), b"");
        // SGR underline and modifyCursorKeys are not it.
        assert_eq!(after(b"\x1b[4;2m\x1b[>1;2m"), b"");
    }

    #[test]
    fn full_reset_forgets_everything() {
        assert_eq!(after(b"\x1b[?2004h\x1b[>1u\x1b[>4;2m\x1bc"), b"");
        assert_eq!(s(&after(b"\x1bc\x1b[?2004h")), s(b"\x1b[?2004h"));
    }

    #[test]
    fn only_real_csi_sequences_count() {
        // Inside strings (OSC title, DCS) the text is not a sequence.
        assert_eq!(after(b"\x1b]0;[?2004h\x07\x1bPq[?1h\x1b\\"), b"");
        // ...but an ESC ends the string, as in a terminal.
        assert_eq!(s(&after(b"\x1b]0;title\x1b\\\x1b[?2004h")), s(b"\x1b[?2004h"));
        // 0x9b is a UTF-8 continuation byte here, never C1 CSI.
        assert_eq!(after("\u{c29b}?2004h \u{9b}?1h".as_bytes()), b"");
        // ESC aborts a sequence; CAN cancels it.
        assert_eq!(s(&after(b"\x1b[?20\x1b[?1h\x1b[?25\x18l")), s(b"\x1b[?1h"));
        // With intermediates it is another sequence (DECRQM, DECSTR).
        assert_eq!(after(b"\x1b[?2004$p\x1b[!p"), b"");
        // Prefix bytes only count first.
        assert_eq!(after(b"\x1b[1?h\x1b[?>1u"), b"");
        // C0 controls inside a sequence don't end it.
        assert_eq!(s(&after(b"\x1b[?20\n04h")), s(b"\x1b[?2004h"));
    }

    #[test]
    fn long_parameter_lists_are_ignored() {
        let mut input = b"\x1b[?".to_vec();
        input.extend(std::iter::repeat_n(&b"1;"[..], 10_000).flatten());
        input.extend_from_slice(b"2004h\x1b[?25l");
        let mut m = Modes::default();
        m.feed(input.iter().copied());
        assert!(m.parser.params.capacity() <= 64, "{}", m.parser.params.capacity());
        assert_eq!(s(&m.restore()), s(b"\x1b[?25l"));
    }

    #[test]
    fn mode_table_is_bounded() {
        let mut input = Vec::new();
        for i in 1..=200 {
            input.extend_from_slice(format!("\x1b[?{i}h").as_bytes());
        }
        input.extend_from_slice(b"\x1b[?1l");
        let out = String::from_utf8(after(&input)).unwrap();
        assert_eq!(out.matches("\x1b[?").count(), 64);
        // Modes already in the table still change.
        assert!(out.starts_with("\x1b[?1l"), "{out:?}");
    }

    #[test]
    fn split_anywhere_gives_the_same_state() {
        let input: &[u8] = b"x\x1b[?1;2004h\x1b]2;t\x07\x1b[>5u\x1b[=1;2u\x1b[>4;2m\x1b[?25l\x1b[<u\x1b[?1l\r\n";
        let whole = after(input);
        assert!(!whole.is_empty());
        for cut in 0..=input.len() {
            let mut m = Modes::default();
            m.feed(input[..cut].iter().copied());
            m.feed(input[cut..].iter().copied());
            assert_eq!(s(&m.restore()), s(&whole), "split at {cut}");
        }
    }
}
