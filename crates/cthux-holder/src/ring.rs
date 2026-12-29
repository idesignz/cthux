//! Bounded scrollback for replay on attach.

use crate::modes::Modes;
use std::collections::VecDeque;

/// Keeps the latest `cap` bytes of child output.
pub struct Ring {
    buf: VecDeque<u8>,
    cap: usize,
    wrapped: bool,
    /// The terminal modes as of the cut: every dropped byte, parsed.
    cut: Modes,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Ring { buf: VecDeque::with_capacity(cap), cap, wrapped: false, cut: Modes::default() }
    }

    pub fn push(&mut self, data: &[u8]) {
        let data = if data.len() > self.cap {
            self.wrapped = true;
            self.cut.feed(self.buf.drain(..));
            let (dropped, kept) = data.split_at(data.len() - self.cap);
            self.cut.feed(dropped.iter().copied());
            kept
        } else {
            data
        };
        let over = (self.buf.len() + data.len()).saturating_sub(self.cap);
        if over > 0 {
            self.wrapped = true;
            self.cut.feed(self.buf.drain(..over));
        }
        self.buf.extend(data);
    }

    /// Everything held, or, once bytes have been dropped, only what follows
    /// the first `\n` past the cut, so a replay never starts mid-sequence.
    /// In that case the modes the program had set by that point (bracketed
    /// paste, cursor, mouse, keyboard protocols) are restored first, so the
    /// replay of a long-running session doesn't start from the terminal's
    /// defaults.
    pub fn snapshot(&self) -> Vec<u8> {
        let (a, b) = self.buf.as_slices();
        let (start, mut out) = if self.wrapped {
            let start = a.iter().chain(b).position(|&c| c == b'\n').map_or(self.buf.len(), |i| i + 1);
            let mut modes = self.cut.clone();
            modes.feed(self.buf.range(..start).copied());
            (start, modes.restore())
        } else {
            (0, Vec::new())
        };
        out.reserve(self.buf.len() - start);
        if start < a.len() {
            out.extend_from_slice(&a[start..]);
            out.extend_from_slice(b);
        } else {
            out.extend_from_slice(&b[start - a.len()..]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Ring;

    #[test]
    fn ring_keeps_latest_bytes() {
        let mut r = Ring::new(10);
        r.push(b"aaaa\nbbbb\ncccc\n");
        assert_eq!(r.snapshot(), b"cccc\n");

        let mut r = Ring::new(10);
        r.push(b"ab\n");
        r.push(b"cd");
        assert_eq!(r.snapshot(), b"ab\ncd");
    }

    #[test]
    fn ring_wraps_across_pushes() {
        let mut r = Ring::new(10);
        for chunk in [&b"aaaa\n"[..], b"bbbb\n", b"cc", b"cc\n"] {
            r.push(chunk);
        }
        assert_eq!(r.snapshot(), b"cccc\n");
        // Exactly at capacity has not wrapped yet.
        let mut r = Ring::new(4);
        r.push(b"\x1b[1m");
        assert_eq!(r.snapshot(), b"\x1b[1m");
    }

    #[test]
    fn replay_after_wrap_restores_modes_set_before_the_cut() {
        let mut r = Ring::new(16);
        r.push(b"\x1b[?2004h\x1b[?25l");
        r.push(b"line-1\nline-2\nline-3\n");
        assert_eq!(r.snapshot(), b"\x1b[?25l\x1b[?2004hline-2\nline-3\n");
        // Changes in the part skipped up to the first newline count too.
        r.push(b"\x1b[?2004lline-4\nline-5\n");
        assert_eq!(r.snapshot(), b"\x1b[?25l\x1b[?2004lline-5\n");
    }

    #[test]
    fn sequence_split_by_the_cut_still_counts() {
        // The cut falls inside `ESC [ ? 2004 h`; its end is skipped with
        // the partial line.
        let mut r = Ring::new(8);
        r.push(b"\x1b[?2004h\nxy\n");
        assert_eq!(r.snapshot(), b"\x1b[?2004hxy\n");
        // Dropped across two pushes.
        let mut r = Ring::new(6);
        r.push(b"\x1b[?20");
        r.push(b"04h\nab\ncd\n");
        assert_eq!(r.snapshot(), b"\x1b[?2004hcd\n");
    }

    #[test]
    fn no_prefix_before_the_ring_wraps() {
        let mut r = Ring::new(64);
        r.push(b"\x1b[?2004hprompt$ ");
        assert_eq!(r.snapshot(), b"\x1b[?2004hprompt$ ");
    }

    #[test]
    fn ring_never_replays_from_mid_line_after_wrap() {
        // No newline past the cut: nothing is safe to replay.
        let mut r = Ring::new(4);
        r.push(b"\x1b[31mred");
        assert_eq!(r.snapshot(), b"");
        r.push(b"\nok");
        assert_eq!(r.snapshot(), b"ok");
    }
}
