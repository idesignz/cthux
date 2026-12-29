//! The launchd LaunchAgent that starts `rlyehd` at login, so sessions come
//! back after a Mac restart. Only the installed app owns it.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const LABEL: &str = "org.idesignz.cthux.rlyehd";

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The agent's property list.
pub fn plist(rlyehd: &Path, home: &Path, log: &Path) -> String {
    let (rlyehd, home, log) = (xml(&rlyehd.to_string_lossy()), xml(&home.to_string_lossy()), xml(&log.to_string_lossy()));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>Label</key><string>{LABEL}</string>\n\
\t<key>ProgramArguments</key><array><string>{rlyehd}</string></array>\n\
\t<key>RunAtLoad</key><true/>\n\
\t<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>\n\
\t<key>ProcessType</key><string>Interactive</string>\n\
\t<key>AbandonProcessGroup</key><true/>\n\
\t<key>WorkingDirectory</key><string>{home}</string>\n\
\t<key>StandardOutPath</key><string>{log}</string>\n\
\t<key>StandardErrorPath</key><string>{log}</string>\n\
</dict>\n\
</plist>\n"
    )
}

/// `launchctl`, as far as `ensure` needs it.
pub trait Launchctl {
    /// Runs it with `args`; the exit status.
    fn run(&self, args: &[&str]) -> std::io::Result<i32>;
}

/// The real `/bin/launchctl`.
pub struct System;

impl Launchctl for System {
    fn run(&self, args: &[&str]) -> std::io::Result<i32> {
        let st = Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        Ok(st.code().unwrap_or(-1))
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Installed,
    Updated,
}

/// Makes the agent file match `plist(…)` and the agent loaded.
pub fn ensure(agents_dir: &Path, uid: u32, rlyehd: &Path, home: &Path, log: &Path, ctl: &dyn Launchctl) -> Result<Outcome, String> {
    let file = agents_dir.join(format!("{LABEL}.plist"));
    let want = plist(rlyehd, home, log);
    let target = format!("gui/{uid}/{LABEL}");
    let domain = format!("gui/{uid}");
    let loaded = ctl.run(&["print", &target]).map_err(|e| format!("launchctl print: {e}"))? == 0;
    if loaded && std::fs::read_to_string(&file).is_ok_and(|have| have == want) {
        return Ok(Outcome::Unchanged);
    }
    write_atomic(agents_dir, &file, &want).map_err(|e| format!("{}: {e}", file.display()))?;
    let path = file.to_string_lossy();
    if loaded {
        let _ = ctl.run(&["bootout", &target]);
    }
    match ctl.run(&["bootstrap", &domain, &path]).map_err(|e| format!("launchctl bootstrap: {e}"))? {
        0 => Ok(if loaded { Outcome::Updated } else { Outcome::Installed }),
        st => Err(format!("launchctl bootstrap {domain} {path} exited with status {st}")),
    }
}

fn write_atomic(dir: &Path, file: &Path, text: &str) -> std::io::Result<()> {
    if !dir.exists() {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o755).create(dir)?;
    }
    let tmp = file.with_extension("plist.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, file)
}

/// The file that turns the agent off for good: `no-launch-agent` in the
/// default state folder of the user whose home is `home`.
pub fn opt_out_file(home: &Path) -> PathBuf {
    home.join(".local/state/cthux/no-launch-agent")
}

/// `exe` is below `/Applications` or `<home>/Applications`.
pub fn in_applications(exe: &Path, home: &Path) -> bool {
    exe.starts_with("/Applications") || exe.starts_with(home.join("Applications"))
}

/// This copy of the app may start nothing: a release that was opened from the
/// disk image, Downloads or the like. Its service would go on running from
/// there, and a copy of the same build in Applications would keep using it.
/// `exe`: a program of the app. With a state folder of its own it can't get
/// in the way.
pub fn must_move(exe: &Path, home: &Path, cthux_home: Option<&OsStr>, debug: bool) -> bool {
    !debug && !in_applications(exe, home) && cthux_home.is_none_or(|h| h.is_empty())
}

/// The app owns the agent only as an installed bundle: `X.app/Contents/MacOS/rlyehd`, with `X.app`
/// directly in `/Applications` or `<home>/Applications` (not a build folder, not an App
/// Translocation copy). And only with the default state folder (`CTHUX_HOME` unset or empty),
/// without `CTHUX_NO_LAUNCH_AGENT`, and without `opt_out_file(home)`.
pub fn wanted(rlyehd: &Path, home: &Path, cthux_home: Option<&OsStr>, opt_out: Option<&OsStr>) -> bool {
    fn named<'a>(p: Option<&'a Path>, name: &str) -> Option<&'a Path> {
        p.filter(|p| p.file_name() == Some(OsStr::new(name)))
    }
    let contents = named(named(rlyehd.parent(), "MacOS").and_then(Path::parent), "Contents");
    let bundle = contents.and_then(Path::parent).filter(|a| a.extension() == Some(OsStr::new("app")));
    let installed = bundle
        .and_then(Path::parent)
        .is_some_and(|dir| dir == Path::new("/Applications") || dir == home.join("Applications"));
    installed && cthux_home.is_none_or(|h| h.is_empty()) && opt_out.is_none() && !opt_out_file(home).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        calls: RefCell<Vec<Vec<String>>>,
        prints: RefCell<Vec<i32>>,
        bootstrap: i32,
    }
    impl Fake {
        fn new(prints: &[i32], bootstrap: i32) -> Fake {
            Fake { calls: RefCell::default(), prints: RefCell::new(prints.to_vec()), bootstrap }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.borrow().iter().map(|c| c.join(" ")).collect()
        }
    }
    impl Launchctl for Fake {
        fn run(&self, args: &[&str]) -> std::io::Result<i32> {
            self.calls.borrow_mut().push(args.iter().map(|s| s.to_string()).collect());
            Ok(match args[0] {
                "print" => self.prints.borrow_mut().remove(0),
                "bootstrap" => self.bootstrap,
                _ => 0,
            })
        }
    }

    fn temp() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = PathBuf::from(format!("/tmp/cxl-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    const BIN: &str = "/Applications/cthux.app/Contents/MacOS/rlyehd";

    #[test]
    fn plist_shape() {
        let text = plist(Path::new("/A & B/cthux.app/Contents/MacOS/rlyehd"), Path::new("/Users/me"), Path::new("/Users/me/.local/state/cthux/rlyehd.log"));
        let want = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
\t<key>Label</key><string>org.idesignz.cthux.rlyehd</string>
\t<key>ProgramArguments</key><array><string>/A &amp; B/cthux.app/Contents/MacOS/rlyehd</string></array>
\t<key>RunAtLoad</key><true/>
\t<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
\t<key>ProcessType</key><string>Interactive</string>
\t<key>AbandonProcessGroup</key><true/>
\t<key>WorkingDirectory</key><string>/Users/me</string>
\t<key>StandardOutPath</key><string>/Users/me/.local/state/cthux/rlyehd.log</string>
\t<key>StandardErrorPath</key><string>/Users/me/.local/state/cthux/rlyehd.log</string>
</dict>
</plist>
";
        assert_eq!(text, want);
    }

    #[test]
    fn ensure_installs_then_is_unchanged() {
        let dir = temp().join("LaunchAgents");
        let (bin, home, log) = (Path::new(BIN), Path::new("/h"), Path::new("/h/rlyehd.log"));
        let ctl = Fake::new(&[113, 0], 0);
        assert_eq!(ensure(&dir, 501, bin, home, log, &ctl), Ok(Outcome::Installed));
        let file = dir.join(format!("{LABEL}.plist"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), plist(bin, home, log));
        assert_eq!(ctl.calls(), vec![format!("print gui/501/{LABEL}"), format!("bootstrap gui/501 {}", file.display())]);

        let ctl = Fake::new(&[0], 0);
        assert_eq!(ensure(&dir, 501, bin, home, log, &ctl), Ok(Outcome::Unchanged));
        assert_eq!(ctl.calls(), vec![format!("print gui/501/{LABEL}")]);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn ensure_updates_a_moved_bundle() {
        let dir = temp();
        let (home, log) = (Path::new("/h"), Path::new("/h/rlyehd.log"));
        ensure(&dir, 501, Path::new(BIN), home, log, &Fake::new(&[113], 0)).unwrap();
        let moved = Path::new("/Users/me/Applications/cthux.app/Contents/MacOS/rlyehd");
        let ctl = Fake::new(&[0], 0);
        assert_eq!(ensure(&dir, 501, moved, home, log, &ctl), Ok(Outcome::Updated));
        let file = dir.join(format!("{LABEL}.plist"));
        assert_eq!(
            ctl.calls(),
            vec![format!("print gui/501/{LABEL}"), format!("bootout gui/501/{LABEL}"), format!("bootstrap gui/501 {}", file.display())]
        );
        assert!(std::fs::read_to_string(&file).unwrap().contains("/Users/me/Applications/cthux.app"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_reports_a_failed_bootstrap() {
        let dir = temp();
        let err = ensure(&dir, 501, Path::new(BIN), Path::new("/h"), Path::new("/h/l"), &Fake::new(&[113], 5)).unwrap_err();
        assert!(err.contains("status 5"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_has_to_be_in_applications() {
        let home = Path::new("/Users/me");
        let must = |app: &str, cthux_home: Option<&str>| must_move(Path::new(app), home, cthux_home.map(OsStr::new), false);
        for elsewhere in [
            "/Volumes/cthux/cthux.app/Contents/MacOS/cthux-app",
            "/Users/me/Downloads/cthux.app/Contents/MacOS/cthux-app",
            "/private/var/folders/xy/abc123/T/AppTranslocation/0A1B2C3D/d/cthux.app/Contents/MacOS/cthux-app",
            "/Volumes/Applications/cthux.app/Contents/MacOS/cthux-app",
        ] {
            assert!(must(elsewhere, None), "{elsewhere}");
            assert!(must(elsewhere, Some("")), "{elsewhere}");
            // Its service is its own then.
            assert!(!must(elsewhere, Some("/tmp/x")), "{elsewhere}");
            assert!(!must_move(Path::new(elsewhere), home, None, true), "a debug build: {elsewhere}");
        }
        for installed in [
            "/Applications/cthux.app/Contents/MacOS/cthux-app",
            "/Users/me/Applications/cthux.app/Contents/MacOS/cthux-app",
            // Sorted into a folder there: as good a place to stay.
            "/Applications/Tools/cthux.app/Contents/MacOS/cthux-app",
        ] {
            assert!(!must(installed, None), "{installed}");
        }
    }

    #[test]
    fn wanted_only_for_the_installed_app() {
        let home = temp();
        std::fs::create_dir_all(&home).unwrap();
        let w = |bin: &Path, cthux_home: Option<&str>, opt_out: Option<&str>| {
            wanted(bin, &home, cthux_home.map(OsStr::new), opt_out.map(OsStr::new))
        };
        let bin = Path::new(BIN);
        assert!(w(bin, None, None));
        assert!(w(bin, Some(""), None));
        assert!(!w(bin, Some("/tmp/x"), None));
        assert!(!w(bin, None, Some("1")));
        assert!(!w(Path::new("/r/target/debug/rlyehd"), None, None));
        // Only a bundle directly in /Applications or ~/Applications.
        assert!(w(&home.join("Applications/cthux.app/Contents/MacOS/rlyehd"), None, None));
        for elsewhere in [
            "/r/target-handover/release/bundle/macos/cthux.app/Contents/MacOS/rlyehd",
            "/private/var/folders/xy/abc123/T/AppTranslocation/0A1B2C3D/d/cthux.app/Contents/MacOS/rlyehd",
            "/Applications/Tools/cthux.app/Contents/MacOS/rlyehd",
            "/Users/someone-else/Applications/cthux.app/Contents/MacOS/rlyehd",
            "/Applications/cthux.app/Contents/Resources/rlyehd",
        ] {
            assert!(!w(Path::new(elsewhere), None, None), "{elsewhere}");
        }
        // A lasting opt-out: `no-launch-agent` in the default state folder.
        let file = home.join(".local/state/cthux/no-launch-agent");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"").unwrap();
        assert!(!w(bin, None, None));
        std::fs::remove_file(&file).unwrap();
        assert!(w(bin, None, None));
        let _ = std::fs::remove_dir_all(&home);
    }
}
