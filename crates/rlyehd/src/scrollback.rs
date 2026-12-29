//! A session's saved output: what its holder showed, kept in
//! `sessions/<id>/scrollback` (and `scrollback.1`, the part before it) so
//! that it can be shown again after a restart; and the dump a restored
//! session prints. Agent-agnostic.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `scrollback` rotates to `scrollback.1` past this.
pub const FILE_CAP: usize = 2 * 1024 * 1024;
/// The most saved output a restore shows.
pub const RESTORE_CAP: usize = 2 * 1024 * 1024;

/// Undoes what saved output may have left set: attributes and charset,
/// application cursor and keypad, autowrap off, a hidden cursor, mouse and
/// focus reporting, bracketed paste, synchronized output, and the kitty and
/// xterm (modifyOtherKeys) keyboard modes.
const RESET: &[u8] = b"\x1b[0m\x1b(B\x1b[?1l\x1b>\x1b[?7h\x1b[?25h\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\x1b[?1004l\x1b[?2004l\x1b[?2026l\x1b[=0;1u\x1b[>4m";

/// The output file of one session, written as its holder's output arrives.
pub struct Scrollback {
    path: PathBuf,
    /// Open, written at its end; `None` until the first write, and after a
    /// failed one (the next write opens it again).
    file: Option<File>,
    /// Bytes in `file`.
    len: usize,
    cap: usize,
}

impl Scrollback {
    /// Opens nothing until the first write.
    pub fn new(path: PathBuf) -> Scrollback {
        Scrollback::with_cap(path, FILE_CAP)
    }

    pub fn with_cap(path: PathBuf, cap: usize) -> Scrollback {
        Scrollback { path, file: None, len: 0, cap }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `scrollback` = the last `cap` bytes (never starting mid-line, see
    /// `tail`); `scrollback.1` removed. Written beside it and renamed: a
    /// crash keeps the old file whole.
    pub fn reset(&mut self, replay: &[u8]) -> std::io::Result<()> {
        self.file = None;
        let tail = tail(replay, self.cap);
        let tmp = with_suffix(&self.path, ".tmp");
        let written = create(&tmp).and_then(|mut f| {
            f.write_all(tail)?;
            std::fs::rename(&tmp, &self.path)?;
            Ok(f)
        });
        match written {
            Ok(f) => {
                (self.file, self.len) = (Some(f), tail.len());
                remove_if_there(&with_suffix(&self.path, ".1"))
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    /// Past `cap`: the file becomes `scrollback.1` (replacing it), and a new
    /// one starts.
    pub fn append(&mut self, out: &[u8]) -> std::io::Result<()> {
        // Put back only after a write that worked: after a failed one, part
        // of it may be in the file, and the next open counts again.
        let mut f = match self.file.take() {
            Some(f) => f,
            None => self.open()?,
        };
        if self.len > 0 && self.len + out.len() > self.cap {
            drop(f);
            std::fs::rename(&self.path, with_suffix(&self.path, ".1"))?;
            f = self.open()?;
        }
        f.write_all(out)?;
        (self.file, self.len) = (Some(f), self.len + out.len());
        Ok(())
    }

    /// Opens (or creates) the file for appending; `len` is then its size.
    fn open(&mut self) -> std::io::Result<File> {
        let f = OpenOptions::new().create(true).append(true).mode(0o600).open(&self.path)?;
        self.len = f.metadata()?.len() as usize;
        Ok(f)
    }
}

fn create(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// `path` with `suffix` added to its file name (`scrollback` → `scrollback.1`).
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = OsString::from(path.as_os_str());
    s.push(suffix);
    s.into()
}

/// The last `max` bytes of `bytes`, never starting mid-line: when that cuts
/// a line, from after the first `\n` in them. With no line starting in them
/// (no `\n` but maybe the last byte), all of them.
fn tail(bytes: &[u8], max: usize) -> &[u8] {
    if bytes.len() <= max {
        return bytes;
    }
    let start = bytes.len() - max;
    let cut = &bytes[start..];
    if bytes[start - 1] == b'\n' {
        return cut;
    }
    match cut.iter().position(|&b| b == b'\n') {
        Some(i) if i + 1 < cut.len() => &cut[i + 1..],
        _ => cut,
    }
}

/// `scrollback.1` then `scrollback`: the last `max` bytes (never starting
/// mid-line, see `tail`), and the newest mtime. None: neither file exists.
pub fn saved_tail(path: &Path, max: usize) -> Option<(Vec<u8>, SystemTime)> {
    let read = |p: &Path| Some((std::fs::read(p).ok()?, std::fs::metadata(p).and_then(|m| m.modified()).ok()?));
    let parts: Vec<_> = [with_suffix(path, ".1"), path.to_path_buf()].iter().filter_map(|p| read(p)).collect();
    let mtime = parts.iter().map(|(_, t)| *t).max()?;
    let all: Vec<u8> = parts.into_iter().flat_map(|(b, _)| b).collect();
    Some((tail(&all, max).to_vec(), mtime))
}

/// Whether `bytes` leave the terminal in the alternate screen: the last
/// complete `CSI ? Pm h` or `CSI ? Pm l` whose params include 47, 1047 or
/// 1049 decides it. A sequence cut off at the end counts as absent.
pub fn ends_in_alt_screen(bytes: &[u8]) -> bool {
    const CSI_DEC: &[u8] = b"\x1b[?";
    let mut alt = false;
    let mut i = 0;
    while let Some(at) = bytes[i..].windows(CSI_DEC.len()).position(|w| w == CSI_DEC) {
        let params = i + at + CSI_DEC.len();
        let end = params + bytes[params..].iter().take_while(|b| b.is_ascii_digit() || **b == b';').count();
        if let Some(&fin @ (b'h' | b'l')) = bytes.get(end) {
            if bytes[params..end].split(|&b| b == b';').any(|p| matches!(p, b"47" | b"1047" | b"1049")) {
                alt = fin == b'h';
            }
        }
        i = end;
    }
    alt
}

/// What a restored session prints before it starts: its saved output (if
/// any), a reset of every terminal mode that output may have left on, a
/// dim separator, and `notes`, one per line.
pub fn restore_dump(tail: Option<(&[u8], SystemTime)>, notes: &[String]) -> Vec<u8> {
    // An empty file is no saved output.
    let tail = tail.filter(|(b, _)| !b.is_empty());
    let mut out = vec![];
    if let Some((bytes, _)) = tail {
        out.extend_from_slice(bytes);
        if ends_in_alt_screen(bytes) {
            out.extend_from_slice(b"\x1b[?1049l");
        }
    }
    out.extend_from_slice(RESET);
    let separator = match tail {
        Some((_, mtime)) => {
            out.extend_from_slice(b"\r\n");
            format!("── restored after a restart · output above is from {} ──", local_minute(mtime))
        }
        None => "── restored after a restart ──".to_string(),
    };
    for line in std::iter::once(separator).chain(notes.iter().map(|n| format!("[cthux] {n}"))) {
        out.extend_from_slice(format!("\x1b[2m{line}\x1b[0m\r\n").as_bytes());
    }
    out
}

/// `t` as `YYYY-MM-DD HH:MM` in local time.
pub fn local_minute(t: SystemTime) -> String {
    // Up to the year 9999: `localtime_r` can't overflow.
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().min(253_402_300_799));
    let secs = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return "1970-01-01 00:00".to_string();
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, UNIX_EPOCH};

    /// A temp folder for one test, removed on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let p = std::env::temp_dir().join(format!("rlyehd-sb-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }

        fn file(&self) -> PathBuf {
            self.0.join("scrollback")
        }

        fn rotated(&self) -> PathBuf {
            self.0.join("scrollback.1")
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn append_rotates_past_the_cap() {
        let d = Dir::new("rotate");
        let mut sb = Scrollback::with_cap(d.file(), 10);
        sb.append(b"first\n").unwrap();
        assert!(!d.rotated().exists());
        sb.append(b"second").unwrap();
        assert_eq!(std::fs::read(d.rotated()).unwrap(), b"first\n");
        assert_eq!(std::fs::read(d.file()).unwrap(), b"second");
        assert_eq!(saved_tail(&d.file(), 100).unwrap().0, b"first\nsecond");
        assert_eq!((mode(&d.file()), mode(&d.rotated())), (0o600, 0o600));
        // The next rotation replaces `.1`.
        sb.append(b"third\n").unwrap();
        assert_eq!(std::fs::read(d.rotated()).unwrap(), b"second");
        assert_eq!(std::fs::read(d.file()).unwrap(), b"third\n");
    }

    #[test]
    fn tail_is_cut_after_the_first_newline() {
        let d = Dir::new("tail");
        assert_eq!(saved_tail(&d.file(), 6), None);
        std::fs::write(d.file(), b"aaa\nbbb\nccc").unwrap();
        let mtime = std::fs::metadata(d.file()).unwrap().modified().unwrap();
        assert_eq!(saved_tail(&d.file(), 6), Some((b"ccc".to_vec(), mtime)));
        // Not cut: all of it.
        assert_eq!(saved_tail(&d.file(), 11).unwrap().0, b"aaa\nbbb\nccc");
        // Only `.1` left: that.
        std::fs::rename(d.file(), d.rotated()).unwrap();
        assert_eq!(saved_tail(&d.file(), 6).unwrap().0, b"ccc");
    }

    #[test]
    fn tail_never_starts_mid_line() {
        let d = Dir::new("midline");
        // The window starts right after a `\n`: a whole line, kept.
        std::fs::write(d.file(), b"aaa\nbbb\nccc").unwrap();
        assert_eq!(saved_tail(&d.file(), 7).unwrap().0, b"bbb\nccc");
        // Its only `\n` is its last byte: no line starts in it, so all of it.
        std::fs::write(d.file(), b"aaaaaaaaaa\n").unwrap();
        assert_eq!(saved_tail(&d.file(), 6).unwrap().0, b"aaaaa\n");
        // The same cut for a reset.
        let mut sb = Scrollback::with_cap(d.file(), 7);
        sb.reset(b"aaa\nbbb\nccc").unwrap();
        assert_eq!(std::fs::read(d.file()).unwrap(), b"bbb\nccc");
        sb.reset(b"aaaaaaaaaa\n").unwrap();
        assert_eq!(std::fs::read(d.file()).unwrap(), b"aaaaaa\n");
    }

    #[test]
    fn reset_replaces_both_files() {
        let d = Dir::new("reset");
        let mut sb = Scrollback::with_cap(d.file(), 10);
        sb.append(b"old-1\n").unwrap();
        sb.append(b"old-2\n").unwrap();
        assert!(d.rotated().exists());
        sb.reset(b"replay").unwrap();
        assert_eq!(std::fs::read(d.file()).unwrap(), b"replay");
        assert!(!d.rotated().exists());
        assert_eq!(mode(&d.file()), 0o600);
        // Longer than the cap: its last 10 bytes, from the first newline.
        sb.reset(b"0123456\nabcdefgh").unwrap();
        assert_eq!(std::fs::read(d.file()).unwrap(), b"abcdefgh");
        // Appends count from what the reset left.
        sb.append(b"ij").unwrap();
        assert_eq!(std::fs::read(d.file()).unwrap(), b"abcdefghij");
        sb.append(b"k").unwrap();
        assert_eq!(std::fs::read(d.rotated()).unwrap(), b"abcdefghij");
        assert_eq!(std::fs::read(d.file()).unwrap(), b"k");
    }

    #[test]
    fn alt_screen() {
        for (bytes, want) in [
            (&b"\x1b[?1049h"[..], true),
            (b"\x1b[?1049hx\x1b[?1049l", false),
            (b"\x1b[?25;1049h", true),
            (b"\x1b[?47h", true),
            (b"\x1b[?1047l", false),
            (b"", false),
            (b"\x1b[?1049", false),
            (b"\x1b[?10490h", false),
        ] {
            assert_eq!(ends_in_alt_screen(bytes), want, "{:?}", String::from_utf8_lossy(bytes));
        }
        // A cut sequence after a complete one leaves that one deciding.
        assert!(ends_in_alt_screen(b"\x1b[?1049hvim\x1b[?1049"));
    }

    #[test]
    fn restore_dump_resets_terminal_modes() {
        let tail = b"old\n\x1b[?1049h\x1b[?1000h\x1b[?25lscreen";
        let t = UNIX_EPOCH + Duration::from_secs(1_766_412_180);
        let dump = restore_dump(Some((tail, t)), &["note-1".to_string()]);
        let head = [&tail[..], b"\x1b[?1049l", RESET, b"\r\n"].concat();
        assert!(dump.starts_with(&head), "{:?}", String::from_utf8_lossy(&dump));
        let rest = String::from_utf8(dump[head.len()..].to_vec()).unwrap();
        assert!(rest.contains("output above is from "), "{rest:?}");
        let separator = format!("\x1b[2m── restored after a restart · output above is from {} ──\x1b[0m\r\n", local_minute(t));
        assert_eq!(rest, format!("{separator}\x1b[2m[cthux] note-1\x1b[0m\r\n"));

        // Cut mid-sequence, not in the alternate screen: the reset follows.
        let cut = b"ok\n\x1b[?10";
        let dump = restore_dump(Some((cut, t)), &[]);
        assert!(dump.starts_with(&[&cut[..], RESET, b"\r\n"].concat()), "{:?}", String::from_utf8_lossy(&dump));

        let dump = restore_dump(None, &[]);
        assert_eq!(dump, [RESET, "\x1b[2m── restored after a restart ──\x1b[0m\r\n".as_bytes()].concat());
        // An empty saved file is no output to show.
        assert_eq!(restore_dump(Some((b"", t)), &[]), dump);
    }

    #[test]
    fn local_minute_shape() {
        let s = local_minute(SystemTime::now());
        let shape: String = s.chars().map(|c| if c.is_ascii_digit() { 'd' } else { c }).collect();
        assert_eq!(shape, "dddd-dd-dd dd:dd", "{s:?}");
    }
}
