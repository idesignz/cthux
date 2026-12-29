//! Folder completion for the "start in" field: what a shell's tab key would
//! offer, directories only.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// At most this many completions are returned.
const MAX: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathCompletion {
    /// Full replacements for the input, each ending in `/`, sorted
    /// case-insensitively. Keeps the input's `~/` spelling.
    pub completions: Vec<String>,
    /// The longest prefix all matches share, also those past the cap, as
    /// spelled on disk (the input if there are none).
    pub common_prefix: String,
}

/// Completes `input` as a directory path. `~` and `~/…` expand against
/// `home`; a relative input resolves against `base`. The last part matches
/// ignoring case, as macOS volumes do; completions keep the names as they
/// are on disk. Unreadable or missing paths give no completions.
pub fn complete_dir(input: &str, base: &Path, home: &Path) -> PathCompletion {
    let mut completions = list(input, base, home);
    // Of every match, not just those shown.
    let common_prefix = common_prefix(&completions).unwrap_or_else(|| input.to_string());
    completions.truncate(MAX);
    PathCompletion { completions, common_prefix }
}

fn list(input: &str, base: &Path, home: &Path) -> Vec<String> {
    // The typed text up to and including the last `/`, and what follows it.
    let (typed_dir, partial) = if input == "~" {
        ("~/", "")
    } else {
        match input.rfind('/') {
            Some(i) => input.split_at(i + 1),
            None => ("", input),
        }
    };
    let dir: PathBuf = if let Some(rest) = typed_dir.strip_prefix("~/") {
        home.join(rest)
    } else if typed_dir.starts_with('/') {
        PathBuf::from(typed_dir)
    } else {
        base.join(typed_dir)
    };
    let Ok(rd) = std::fs::read_dir(&dir) else { return vec![] };
    let show_hidden = partial.starts_with('.');
    let partial = partial.to_lowercase();
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok().map(|n| (n, e.path())))
        .filter(|(n, _)| n.to_lowercase().starts_with(&partial) && (show_hidden || !n.starts_with('.')))
        // `metadata` follows symlinks; a loop or dangling link errors out.
        .filter(|(_, p)| std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false))
        .map(|(n, _)| n)
        .collect();
    names.sort_by_cached_key(|n| (n.to_lowercase(), n.clone()));
    names.into_iter().map(|n| format!("{typed_dir}{n}/")).collect()
}

/// Compared as spelled: where candidates differ only in case, it ends.
fn common_prefix(items: &[String]) -> Option<String> {
    let first = items.first()?;
    let mut end = first.len();
    for s in &items[1..] {
        end = end.min(first.chars().zip(s.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum());
    }
    Some(first[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("cthux-pc-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn dirs(root: &Path, names: &[&str]) {
        for n in names {
            std::fs::create_dir_all(root.join(n)).unwrap();
        }
    }

    fn c(input: &str, base: &Path, home: &Path) -> PathCompletion {
        complete_dir(input, base, home)
    }

    #[test]
    fn complete_dir_basic() {
        let t = tmp();
        dirs(&t, &["a", "ab", ".hid"]);
        std::fs::write(t.join("b.txt"), "x").unwrap();
        let r = c("a", &t, &t);
        assert_eq!(r.completions, ["a/", "ab/"]);
        assert_eq!(r.common_prefix, "a");
        let r = c("ab", &t, &t);
        assert_eq!(r.completions, ["ab/"]);
        assert_eq!(r.common_prefix, "ab/");
        assert!(c(".", &t, &t).completions.contains(&".hid/".to_string()));
        // Hidden dirs stay out unless asked for.
        assert!(!c("", &t, &t).completions.iter().any(|s| s.starts_with('.')));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn complete_dir_edge_cases() {
        let t = tmp();
        let home = t.join("home");
        dirs(&home, &["Projects", "pets", "my dir/inner"]);
        // ~ spellings are kept; sorted case-insensitively.
        assert_eq!(c("~", &t, &home).completions, ["~/my dir/", "~/pets/", "~/Projects/"]);
        assert_eq!(c("~/", &t, &home).completions, ["~/my dir/", "~/pets/", "~/Projects/"]);
        assert_eq!(c("~/Pr", &t, &home).completions, ["~/Projects/"]);
        // Spaces.
        let r = c("~/my d", &t, &home);
        assert_eq!(r.completions, ["~/my dir/"]);
        assert_eq!(c("~/my dir/", &t, &home).completions, ["~/my dir/inner/"]);
        // Relative to base, absolute.
        assert_eq!(c("home/pe", &t, &t).completions, ["home/pets/"]);
        assert_eq!(c(&format!("{}/home/Pr", t.display()), &t, &t).completions, [format!("{}/home/Projects/", t.display())]);
        // Nothing there: input comes back as the prefix.
        let r = c("/nope/x", &t, &t);
        assert!(r.completions.is_empty());
        assert_eq!(r.common_prefix, "/nope/x");
        // Files are not folders.
        std::fs::write(t.join("b.txt"), "x").unwrap();
        assert!(c("b.txt", &t, &t).completions.is_empty());
        // Unreadable.
        dirs(&t, &["locked/sub"]);
        std::fs::set_permissions(t.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(c("locked/", &t, &t).completions.is_empty());
        std::fs::set_permissions(t.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // A symlink loop is no folder; a link to a folder is.
        std::os::unix::fs::symlink("l", t.join("l")).unwrap();
        std::os::unix::fs::symlink(home.join("pets"), t.join("lnk")).unwrap();
        let r = c("l", &t, &t);
        assert_eq!(r.completions, ["lnk/", "locked/"]);
        // Capped.
        let many = t.join("many");
        for i in 0..60 {
            std::fs::create_dir_all(many.join(format!("d{i:02}"))).unwrap();
        }
        let r = c("many/", &t, &t);
        assert_eq!(r.completions.len(), 50);
        assert_eq!(r.common_prefix, "many/d");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn prefix_matches_ignoring_case_and_keeps_the_disk_spelling() {
        let t = tmp();
        let home = t.join("home");
        dirs(&home, &["IdeaProjects", "Documents", "docs-old", "DocSet", "Music"]);
        // macOS volumes ignore case: "idea" is IdeaProjects.
        let r = c("~/idea", &t, &home);
        assert_eq!(r.completions, ["~/IdeaProjects/"]);
        assert_eq!(r.common_prefix, "~/IdeaProjects/");
        assert_eq!(c("~/IDEAP", &t, &home).completions, ["~/IdeaProjects/"]);
        assert_eq!(c(&format!("{}/home/mu", t.display()), &t, &t).completions, [format!("{}/home/Music/", t.display())]);
        // Candidates that differ in case: the prefix stops where they do.
        let r = c("~/doc", &t, &home);
        assert_eq!(r.completions, ["~/docs-old/", "~/DocSet/", "~/Documents/"]);
        assert_eq!(r.common_prefix, "~/");
        let r = c("~/docs", &t, &home);
        assert_eq!(r.completions, ["~/docs-old/", "~/DocSet/"]);
        assert_eq!(r.common_prefix, "~/");
        // Same case where they agree: their spelling, not the input's.
        dirs(&home, &["Downloads", "Download-old"]);
        assert_eq!(c("~/dow", &t, &home).common_prefix, "~/Download");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn common_prefix_counts_matches_past_the_cap() {
        let t = tmp();
        for i in 0..50 {
            std::fs::create_dir_all(t.join(format!("aa{i:02}"))).unwrap();
        }
        dirs(&t, &["ab"]);
        let r = c("a", &t, &t);
        assert_eq!(r.completions.len(), 50);
        assert!(!r.completions.contains(&"ab/".to_string()), "sorted after the first 50");
        assert_eq!(r.common_prefix, "a", "ab/ is a match too");
        let _ = std::fs::remove_dir_all(&t);
    }
}
