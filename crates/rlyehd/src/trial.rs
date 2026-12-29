//! Tries out whether the work in two worktrees of one repository would
//! conflict, uncommitted changes included. Everything git writes for it goes
//! to a folder of cthux's own, so nothing in the repository changes.

use crate::tools::{RunError, Tools};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);
/// Larger files that aren't committed are left out, as they would be read and
/// written anew each time.
const MAX_FILE: u64 = 5 * 1024 * 1024;

/// Together, and how many: beyond that, new files are left out.
const MAX_ALL: u64 = 50 * 1024 * 1024;
const MAX_FILES: usize = 5000;

/// Without what would run for the copied index or write into the repository:
/// hooks, the file system monitor, a shared index, and the store of git-lfs.
/// The rest only stops or warns.
const QUIET: [&str; 19] = [
    "--literal-pathspecs",
    "-c", "core.hooksPath=/dev/null",
    "-c", "core.fsmonitor=false",
    "-c", "core.splitIndex=false",
    "-c", "filter.lfs.clean=",
    "-c", "filter.lfs.process=",
    "-c", "filter.lfs.required=false",
    "-c", "core.safecrlf=false",
    "-c", "core.looseCompression=0",
    "-c", "advice.addEmbeddedRepo=false",
];

/// No lock on a submodule's own index, and nothing from the network in a
/// partial clone.
const ALONE: [&str; 2] = ["GIT_OPTIONAL_LOCKS=0", "GIT_NO_LAZY_FETCH=1"];

/// Always the same, so that the same state gives the same commit.
const WHO: [&str; 6] = [
    "GIT_AUTHOR_NAME=cthux",
    "GIT_AUTHOR_EMAIL=cthux@localhost",
    "GIT_AUTHOR_DATE=946684800 +0000",
    "GIT_COMMITTER_NAME=cthux",
    "GIT_COMMITTER_EMAIL=cthux@localhost",
    "GIT_COMMITTER_DATE=946684800 +0000",
];

/// A worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub top: PathBuf,
    /// The `.git` folder that all worktrees of the repository share.
    pub common: PathBuf,
    pub git_dir: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Place(Place),
    NoRepo,
    /// git didn't answer: there may be one.
    Failed,
}

/// The worktree that `folder` is in.
pub async fn place(tools: &Tools, folder: &Path) -> Found {
    let args = ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir", "--absolute-git-dir"];
    match tools.run("git", &args, folder, b"", LIMIT).await {
        Ok(out) => {
            let out = String::from_utf8_lossy(&out);
            let mut lines = out.lines().map(PathBuf::from);
            match (lines.next(), lines.next(), lines.next(), lines.next()) {
                (Some(top), Some(common), Some(git_dir), None) => Found::Place(Place { top, common, git_dir }),
                _ => Found::Failed,
            }
        }
        Err(RunError::Failed { code: Some(128), .. }) => Found::NoRepo,
        Err(_) if !folder.is_dir() => Found::NoRepo,
        Err(_) => Found::Failed,
    }
}

/// Where the trial merges of one repository put what they write. Goes when
/// it is dropped.
pub struct Bench {
    dir: PathBuf,
    env: [String; 2],
    /// Counts the indexes.
    last: AtomicU32,
}

impl Bench {
    pub fn new(dir: PathBuf, common: &Path) -> std::io::Result<Bench> {
        let objects = dir.join("objects");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&objects)?;
        // Quoted, as a `:` would separate two folders.
        let theirs = common.join("objects").to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        let env = [
            format!("GIT_OBJECT_DIRECTORY={}", objects.display()),
            format!("GIT_ALTERNATE_OBJECT_DIRECTORIES=\"{theirs}\""),
        ];
        Ok(Bench { dir, env, last: AtomicU32::new(0) })
    }

    async fn git(&self, tools: &Tools, p: &Place, index: &Path, args: &[&str], stdin: &[u8]) -> Result<Vec<u8>, RunError> {
        let index = format!("GIT_INDEX_FILE={}", index.display());
        let mut all = vec![index.as_str(), &self.env[0], &self.env[1]];
        all.extend(WHO);
        all.extend(ALONE);
        all.push("git");
        all.extend(QUIET);
        all.extend(args);
        tools.run("env", &all, &p.top, stdin, LIMIT).await
    }

    /// What isn't committed in the worktree, as `update-index` reads it:
    /// changed files, then new ones, without huge ones.
    async fn changed(&self, tools: &Tools, p: &Place, index: &Path) -> Option<Vec<u8>> {
        let mut names = vec![];
        let (mut size, mut count) = (0, 0);
        for which in [&["-m"][..], &["-o", "--exclude-standard"]] {
            let args = [&["ls-files", "-z"], which].concat();
            let out = self.git(tools, p, index, &args, b"").await.ok()?;
            // A folder is a repository of its own.
            for name in out.split(|&b| b == 0).filter(|n| !n.is_empty() && !n.ends_with(b"/")) {
                // One that is gone is a change, too.
                let len = std::fs::symlink_metadata(p.top.join(OsStr::from_bytes(name))).map_or(0, |m| m.len());
                if len > MAX_FILE || size + len > MAX_ALL || count == MAX_FILES {
                    continue;
                }
                size += len;
                count += 1;
                names.extend_from_slice(name);
                names.push(0);
            }
        }
        Some(names)
    }

    /// What is in the worktree now, new files included and ignored or huge
    /// ones not, as a commit on top of its last one. The same state gives the
    /// same id. `None`: git couldn't do it, or there is no commit yet.
    pub async fn snapshot(&self, tools: &Tools, p: &Place) -> Option<String> {
        // A new one each time: a git that was killed leaves its lock.
        let index = self.dir.join(format!("index-{}", self.last.fetch_add(1, Ordering::Relaxed)));
        match std::fs::copy(p.git_dir.join("index"), &index) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return None,
            _ => {}
        }
        let line = |out: Vec<u8>| String::from_utf8(out).ok().map(|s| s.trim().to_string());
        let head = line(self.git(tools, p, &index, &["rev-parse", "--verify", "HEAD^{commit}"], b"").await.ok()?)?;
        let changed = self.changed(tools, p, &index).await?;
        if !changed.is_empty() {
            // Unlike `add`, it doesn't mind a file that is gone by now.
            self.git(tools, p, &index, &["update-index", "--add", "--remove", "--replace", "-z", "--stdin"], &changed).await.ok()?;
        }
        let tree = line(self.git(tools, p, &index, &["write-tree"], b"").await.ok()?)?;
        line(self.git(tools, p, &index, &["commit-tree", &tree, "-p", &head, "-m", "cthux"], b"").await.ok()?)
    }

    /// The files in which snapshots `a` and `b` conflict, sorted; empty: they
    /// merge cleanly. `None`: it couldn't be tried.
    pub async fn conflicts(&self, tools: &Tools, p: &Place, a: &str, b: &str) -> Option<Vec<String>> {
        let args = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", a, b];
        match self.git(tools, p, &self.dir.join("index"), &args, b"").await {
            Ok(_) => Some(vec![]),
            Err(RunError::Failed { code: Some(1), stdout, .. }) => {
                // First the id of the merged tree.
                let names = stdout.split(|&b| b == 0).skip(1).filter(|n| !n.is_empty());
                let mut files: Vec<String> = names.map(|n| String::from_utf8_lossy(n).into_owned()).collect();
                files.sort();
                files.dedup();
                (!files.is_empty()).then_some(files)
            }
            Err(_) => None,
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

    /// A repository with a commit, and two worktrees of it.
    struct Lab {
        dir: PathBuf,
        tools: Tools,
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Lab {
        fn new(tag: &str) -> Lab {
            // A `:` would separate two object folders.
            let dir = std::env::temp_dir().join(format!("rlyehd-trial-{tag}-{}:x", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("r")).unwrap();
            let dir = dir.canonicalize().unwrap();
            let lab = Lab { tools: Tools::with_path(&dir), dir };
            lab.git("r", &["init", "-q", "-b", "main", "."]);
            lab.write("r/f", TEN);
            lab.write("r/.gitignore", "ignored\n");
            lab.git("r", &["add", "-A"]);
            lab.git("r", &["commit", "-qm", "base"]);
            lab.git("r", &["worktree", "add", "-q", "../a", "-b", "a"]);
            lab.git("r", &["worktree", "add", "-q", "../b", "-b", "b"]);
            lab
        }

        fn git(&self, at: &str, args: &[&str]) -> String {
            let out = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(args)
                .current_dir(self.dir.join(at))
                .env("HOME", &self.dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        }

        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.dir.join(file), text).unwrap();
        }

        async fn place(&self, at: &str) -> Place {
            match place(&self.tools, &self.dir.join(at)).await {
                Found::Place(p) => p,
                f => panic!("{at}: {f:?}"),
            }
        }

        async fn bench(&self) -> Bench {
            Bench::new(self.dir.join("bench"), &self.place("r").await.common).unwrap()
        }

        /// What `a` and `b` conflict in.
        async fn conflicts(&self) -> Vec<String> {
            let (bench, a, b) = (self.bench().await, self.place("a").await, self.place("b").await);
            assert_eq!(a.common, b.common);
            let (x, y) = (bench.snapshot(&self.tools, &a).await.unwrap(), bench.snapshot(&self.tools, &b).await.unwrap());
            bench.conflicts(&self.tools, &a, &x, &y).await.unwrap()
        }
    }

    #[tokio::test]
    async fn uncommitted_changes_of_one_line_conflict() {
        let lab = Lab::new("line");
        assert_eq!(lab.conflicts().await, [""; 0]);
        lab.write("a/f", &TEN.replace("5\n", "five\n"));
        assert_eq!(lab.conflicts().await, [""; 0]);
        lab.write("b/f", &TEN.replace("5\n", "FIVE\n"));
        assert_eq!(lab.conflicts().await, ["f"]);
        lab.git("a", &["commit", "-qam", "five"]);
        assert_eq!(lab.conflicts().await, ["f"], "one committed, one not");
        lab.write("b/f", TEN);
        assert_eq!(lab.conflicts().await, [""; 0]);
    }

    #[tokio::test]
    async fn different_places_of_a_file_do_not() {
        let lab = Lab::new("places");
        lab.write("a/f", &TEN.replace("1\n2", "one\n2"));
        lab.write("b/f", &TEN.replace("9\n", "nine\n"));
        assert_eq!(lab.conflicts().await, [""; 0]);
    }

    #[tokio::test]
    async fn new_files_count_and_ignored_ones_do_not() {
        let lab = Lab::new("new");
        for (at, text) in [("a", "A\n"), ("b", "B\n")] {
            lab.write(&format!("{at}/new"), text);
            lab.write(&format!("{at}/ignored"), text);
        }
        assert_eq!(lab.conflicts().await, ["new"]);
    }

    #[tokio::test]
    async fn odd_names_come_whole() {
        let lab = Lab::new("odd");
        for (at, text) in [("a", "A\n"), ("b", "B\n")] {
            lab.write(&format!("{at}/a b\nü"), text);
            lab.write(&format!("{at}/\"q\""), text);
        }
        assert_eq!(lab.conflicts().await, ["\"q\"", "a b\nü"]);
    }

    #[tokio::test]
    async fn nothing_in_the_repository_changes() {
        let lab = Lab::new("same");
        let hook = lab.dir.join("r/.git/hooks/post-index-change");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", lab.dir.join("hook-ran").display())).unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        lab.write("a/f", "A\n");
        lab.write("a/staged", "s\n");
        lab.git("a", &["add", "staged"]);
        lab.write("b/f", "B\n");
        lab.write("b/new", "n\n");
        let _ = std::fs::remove_file(lab.dir.join("hook-ran"));
        let index = |at: &str| std::fs::read(lab.dir.join(format!("r/.git/worktrees/{at}/index"))).unwrap();
        let seen = || (index("a"), index("b"), lab.git("r", &["count-objects", "-v"]), lab.git("r", &["for-each-ref"]));
        let before = seen();
        assert_eq!(lab.conflicts().await, ["f"]);
        assert_eq!(seen(), before);
        assert!(!lab.dir.join("bench").exists() && !lab.dir.join("hook-ran").exists());
        assert_eq!(lab.git("a", &["status", "--porcelain"]), " M f\nA  staged\n");
        assert_eq!(lab.git("b", &["status", "--porcelain"]), " M f\n?? new\n");
    }

    #[tokio::test]
    async fn the_same_state_has_the_same_snapshot() {
        let lab = Lab::new("id");
        let (bench, a) = (lab.bench().await, lab.place("a").await);
        lab.write("a/f", "A\n");
        let first = bench.snapshot(&lab.tools, &a).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1100)).await;
        assert_eq!(bench.snapshot(&lab.tools, &a).await.unwrap(), first);
        lab.write("a/f", "AA\n");
        assert_ne!(bench.snapshot(&lab.tools, &a).await.unwrap(), first);
    }

    #[tokio::test]
    async fn in_the_middle_of_a_merge() {
        let lab = Lab::new("merge");
        lab.write("a/f", &TEN.replace("5\n", "five\n"));
        lab.git("a", &["commit", "-qam", "five"]);
        lab.write("b/f", &TEN.replace("5\n", "FIVE\n"));
        lab.git("b", &["commit", "-qam", "FIVE"]);
        let merge = Command::new("git").args(["merge", "a"]).current_dir(lab.dir.join("b")).env("HOME", &lab.dir).output().unwrap();
        assert!(!merge.status.success());
        assert_eq!(lab.conflicts().await, ["f"]);
        assert_eq!(lab.git("b", &["status", "--porcelain"]), "UU f\n");
    }

    #[tokio::test]
    async fn a_branch_without_a_commit_has_no_snapshot() {
        let lab = Lab::new("unborn");
        lab.git("a", &["checkout", "-q", "--orphan", "fresh"]);
        assert_eq!(lab.bench().await.snapshot(&lab.tools, &lab.place("a").await).await, None);
    }

    /// The content and the time of every file below `dir`.
    fn all_files(dir: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
        let mut found = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let (path, meta) = (e.path(), e.metadata().unwrap());
            if meta.is_dir() {
                found.extend(all_files(&path));
            } else {
                // git touches an object that it would have written again, and
                // a shared index that it reads.
                let touched = path.components().any(|c| c.as_os_str() == "objects" || c.as_os_str().as_bytes().starts_with(b"sharedindex."));
                let time = if touched { std::time::SystemTime::UNIX_EPOCH } else { meta.modified().unwrap() };
                found.push((path.clone(), std::fs::read(&path).unwrap(), time));
            }
        }
        found.sort();
        found
    }

    #[tokio::test]
    async fn a_killed_git_leaves_the_next_worktree_alone() {
        let lab = Lab::new("lock");
        let (bench, a, b) = (lab.bench().await, lab.place("a").await, lab.place("b").await);
        lab.write("a/f", "A\n");
        lab.write("b/f", "B\n");
        // git writes here first, so every index file gets one.
        for name in ["index.lock", "index-0.lock", "index-1.lock"] {
            std::fs::write(bench.dir.join(name), "").unwrap();
        }
        let _ = bench.snapshot(&lab.tools, &a).await;
        let _ = bench.snapshot(&lab.tools, &b).await;
        assert!(bench.snapshot(&lab.tools, &a).await.is_some() && bench.snapshot(&lab.tools, &b).await.is_some());
    }

    #[tokio::test]
    async fn nothing_changes_with_a_submodule_or_a_split_index() {
        let lab = Lab::new("sub");
        std::fs::create_dir(lab.dir.join("s")).unwrap();
        lab.git("s", &["init", "-q", "."]);
        lab.write("s/x", "x\n");
        lab.git("s", &["add", "-A"]);
        lab.git("s", &["commit", "-qm", "x"]);
        lab.git("a", &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", "../s", "sub"]);
        lab.git("r", &["config", "core.splitIndex", "true"]);
        lab.git("a", &["status"]);
        // Its time no longer fits the submodule's index, which git then likes to rewrite.
        tokio::time::sleep(Duration::from_millis(1100)).await;
        lab.write("a/sub/x", "x\n");
        lab.write("a/f", "A\n");
        lab.write("b/f", "B\n");
        let before = all_files(&lab.dir.join("r/.git"));
        assert_eq!(lab.conflicts().await, ["f"]);
        let after = all_files(&lab.dir.join("r/.git"));
        let changed: Vec<_> = after.iter().filter(|f| !before.contains(f)).map(|f| &f.0).collect();
        assert!(changed.is_empty() && before.len() == after.len(), "{changed:?}");
    }

    #[tokio::test]
    async fn git_lfs_stores_nothing() {
        let lab = Lab::new("lfs");
        let ran = lab.dir.join("lfs-ran");
        lab.git("r", &["config", "filter.lfs.clean", &format!("sh -c 'touch \"{}\"; cat'", ran.display())]);
        lab.git("r", &["config", "filter.lfs.required", "true"]);
        for (at, text) in [("a", "A\n"), ("b", "B\n")] {
            lab.write(&format!("{at}/.gitattributes"), "*.bin filter=lfs\n");
            lab.write(&format!("{at}/x.bin"), text);
        }
        assert_eq!(lab.conflicts().await, ["x.bin"]);
        assert!(!ran.exists());
    }

    #[tokio::test]
    async fn a_huge_file_is_left_out() {
        let lab = Lab::new("huge");
        for (at, byte) in [("a", b'A'), ("b", b'B')] {
            std::fs::write(lab.dir.join(at).join("big"), vec![byte; MAX_FILE as usize + 1]).unwrap();
            lab.write(&format!("{at}/small"), at);
        }
        assert_eq!(lab.conflicts().await, ["small"]);
    }

    #[tokio::test]
    async fn a_file_outside_a_sparse_checkout() {
        let lab = Lab::new("sparse");
        std::fs::create_dir(lab.dir.join("b/in")).unwrap();
        lab.write("b/in/x", "x\n");
        lab.git("b", &["add", "-A"]);
        lab.git("b", &["commit", "-qm", "in"]);
        lab.git("b", &["sparse-checkout", "set", "--cone", "in"]);
        for (at, text) in [("a", "A\n"), ("b", "B\n")] {
            std::fs::create_dir_all(lab.dir.join(at).join("out")).unwrap();
            lab.write(&format!("{at}/out/new"), text);
        }
        assert_eq!(lab.conflicts().await, ["out/new"]);
    }

    #[tokio::test]
    async fn deleted_and_replaced_files() {
        let lab = Lab::new("gone");
        std::fs::remove_file(lab.dir.join("a/f")).unwrap();
        lab.write("b/f", "B\n");
        assert_eq!(lab.conflicts().await, ["f"]);
        std::fs::create_dir(lab.dir.join("a/f")).unwrap();
        lab.write("a/f/x", "x\n");
        assert!(!lab.conflicts().await.is_empty());
    }

    #[tokio::test]
    async fn no_repository() {
        let lab = Lab::new("none");
        std::fs::create_dir(lab.dir.join("plain")).unwrap();
        assert_eq!(place(&lab.tools, &lab.dir.join("plain")).await, Found::NoRepo);
        assert_eq!(place(&lab.tools, &lab.dir.join("gone")).await, Found::NoRepo);
        assert_eq!(lab.place("r").await.top, lab.dir.join("r"));
    }
}
