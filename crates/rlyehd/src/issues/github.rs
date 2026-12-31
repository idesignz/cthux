//! GitHub issues, read through the user's `gh`.

use super::address::{split_remote, Remote};
use super::{origin, phrases, Access, Fut, GIT_LIMIT, IssueDetails, Mention, OpenSubs, Project, PullId, Pulls, Repo, SubIssue, Tracker};
use crate::agent::text::clean_text;
use crate::tools::{RunError, Tools};
use cthux_proto::{IssueInfo, IssueProblem, IssueRef, PullRequest, PullState, SubIssues};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const GH_LIMIT: Duration = Duration::from_secs(20);
const PAGE: usize = 100;
const PAGES: usize = 5;
const SUBS: &str = "subIssuesSummary{completed total}";
/// What the typed text calls an issue: `gh issue #12`.
const WORD: &str = "gh";
/// What may stand between "work on" and the number.
const FILLERS: &[&str] = &["gh", "github", "issue", "the"];

pub(super) struct GitHub;

/// The folders whose branch is being read: one whose disk hangs keeps a
/// thread, and only one.
static READING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Tracker for GitHub {
    fn detect<'a>(&'a self, access: &'a Access, folder: &'a Path) -> Fut<'a, Result<Project, IssueProblem>> {
        Box::pin(async move { Ok(Project::Github(repo_of(&access.tools, folder).await?)) })
    }

    fn list<'a>(&'a self, access: &'a Access, p: &'a Project) -> Fut<'a, Result<(Vec<IssueInfo>, bool), IssueProblem>> {
        Box::pin(async move {
            let p = repo_in(p)?;
            let query = format!(
                "query($owner:String!,$repo:String!,$after:String){{repository(owner:$owner,name:$repo){{\
                 issues(first:{PAGE},after:$after,states:OPEN,orderBy:{{field:UPDATED_AT,direction:DESC}}){{\
                 pageInfo{{hasNextPage endCursor}} nodes{{number title url updatedAt parent{{number}} {SUBS}}}}}}}}}"
            );
            let mut issues = Vec::new();
            let mut after: Option<String> = None;
            let mut more = false;
            for _ in 0..PAGES {
                let (q, o, r) = (format!("query={query}"), format!("owner={}", p.owner), format!("repo={}", p.repo));
                let mut args = vec!["api", "graphql", "-f", &q, "-f", &o, "-f", &r];
                let a = after.as_ref().map(|c| format!("after={c}"));
                if let Some(a) = &a {
                    args.extend(["-f", a]);
                }
                let out = gh(&access.tools, &args).await.map_err(|e| problem(&e))?;
                let v: Value = serde_json::from_slice(&out).map_err(|_| failed("unreadable answer"))?;
                let page = v.pointer("/data/repository/issues").ok_or_else(|| failed("no issues in the answer"))?;
                for n in page["nodes"].as_array().ok_or_else(|| failed("no nodes"))? {
                    if let Some(i) = info(n) {
                        issues.push(i);
                    }
                }
                more = page.pointer("/pageInfo/hasNextPage").and_then(Value::as_bool).unwrap_or(false);
                after = page.pointer("/pageInfo/endCursor").and_then(Value::as_str).map(str::to_owned);
                if !more || after.is_none() {
                    more = false;
                    break;
                }
            }
            Ok((issues, more))
        })
    }

    fn read<'a>(&'a self, access: &'a Access, p: &'a Project, key: &'a str) -> Fut<'a, Result<Option<IssueDetails>, IssueProblem>> {
        Box::pin(async move {
            let Some(key) = self.short_key(p, key) else { return Ok(None) };
            let fields = format!("number title url state body parent{{number}} {SUBS}");
            let Some(n) = issue(access, repo_in(p)?, &key[1..], &fields).await? else { return Ok(None) };
            let n = &n;
            let number = n["number"].as_u64().ok_or_else(|| failed("no number"))?;
            Ok(Some(IssueDetails {
                issue: IssueRef {
                    key: format!("#{number}"),
                    title: title(n),
                    url: n["url"].as_str().unwrap_or_default().to_owned(),
                    open: n["state"].as_str() == Some("OPEN"),
                    subs: subs(n),
                },
                body: clean_text(n["body"].as_str().unwrap_or_default()),
                parent: parent(n),
            }))
        })
    }

    fn open_subs<'a>(&'a self, access: &'a Access, p: &'a Project, key: &'a str) -> Fut<'a, Result<Option<OpenSubs>, IssueProblem>> {
        Box::pin(async move {
            let Some(key) = self.short_key(p, key) else { return Ok(None) };
            // An issue has at most 100.
            let fields = format!(
                "repository{{nameWithOwner}} subIssues(first:{PAGE}){{nodes{{number title url state body updatedAt parent{{number}} repository{{nameWithOwner}} {SUBS}}}}}"
            );
            let Some(n) = issue(access, repo_in(p)?, &key[1..], &fields).await? else { return Ok(None) };
            let nodes = n.pointer("/subIssues/nodes").and_then(Value::as_array).ok_or_else(|| failed("no sub-issues in the answer"))?;
            // Not `p`: a remote may have the name from before a move.
            let repo = |n: &Value| n.pointer("/repository/nameWithOwner").cloned();
            let here = repo(&n);
            let mut subs = OpenSubs::default();
            for n in nodes.iter().filter(|n| n["state"].as_str() == Some("OPEN")) {
                if repo(n) != here {
                    subs.elsewhere += 1;
                } else if let Some(info) = info(n) {
                    subs.open.push(SubIssue { info, body: clean_text(n["body"].as_str().unwrap_or_default()) });
                }
            }
            Ok(Some(subs))
        })
    }

    fn short_key(&self, p: &Project, key: &str) -> Option<String> {
        let p = repo_in(p).ok()?;
        // `#12`, or `owner/repo#12` (an address in a text): only our own repository counts.
        let (repo, number) = key.rsplit_once('#')?;
        let ours = repo.is_empty()
            || repo.split_once('/').is_some_and(|(o, r)| o.eq_ignore_ascii_case(&p.owner) && r.eq_ignore_ascii_case(&p.repo));
        let ok = ours && (1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
        ok.then(|| format!("#{number}"))
    }

    fn advice(&self, problem: IssueProblem) -> &'static str {
        match problem {
            IssueProblem::SignedOut => "Run gh auth login in a terminal, then try again.",
            IssueProblem::NoTool => "Install the GitHub CLI (gh) first.",
            // The other three are Linear's.
            IssueProblem::Failed | IssueProblem::KeyRefused | IssueProblem::KeyDenied | IssueProblem::TeamGone => {
                "Git or GitHub didn't answer. Try again in a moment."
            }
            IssueProblem::NoProject => "This workspace has no GitHub repository.",
        }
    }

    fn phrase(&self, issue: &IssueRef) -> String {
        phrases::phrase(WORD, issue)
    }

    fn lead_phrase(&self, issue: &IssueRef, subs: &[String]) -> String {
        phrases::lead_phrase(WORD, issue, subs)
    }

    fn mentions(&self, text: &str) -> Vec<Mention> {
        let mut found: Vec<Mention> = Vec::new();
        let mut add = |key: String, phrase: bool| match found.iter_mut().find(|m| m.key == key) {
            Some(m) => m.phrase |= phrase,
            None => found.push(Mention { key, phrase }),
        };
        let parent = phrases::parent_key_at(WORD, text, |s| number_at(s.strip_prefix('#')?).map(|n| 1 + n.len()));
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if !text.is_char_boundary(i) {
                i += 1;
                continue;
            }
            let rest = &text[i..];
            // Both patterns start with an ASCII byte, so `i` stays on a boundary.
            if bytes[i] == b'#' {
                let prev = text[..i].chars().next_back();
                if !prev.is_some_and(|c| c.is_alphanumeric() || "_-/&=?".contains(c)) {
                    if let Some(n) = number_at(&rest[1..]) {
                        add(format!("#{n}"), phrases::after_work_on(&text[..i], FILLERS) || parent == Some(i));
                        i += 1 + n.len();
                        continue;
                    }
                }
            } else if rest.starts_with("https://github.com/") {
                if let Some((o, r, n, len)) = issue_url(rest) {
                    add(format!("{o}/{r}#{n}"), phrases::after_work_on(&text[..i], FILLERS));
                    i += len;
                    continue;
                }
            }
            i += 1;
        }
        found
    }

    fn from_folder(&self, cwd: &Path, workspace: &Path) -> Option<String> {
        let below = cwd.strip_prefix(workspace).ok()?;
        below.components().rev().find_map(|c| {
            let n = c.as_os_str().to_str()?.strip_prefix("gh-")?;
            let digits = n.bytes().take_while(u8::is_ascii_digit).count();
            let ok = digits > 0 && (digits == n.len() || n.as_bytes()[digits] == b'-');
            ok.then(|| format!("#{}", &n[..digits]))
        })
    }
}

async fn repo_of(tools: &Tools, folder: &Path) -> Result<Repo, IssueProblem> {
    origin(tools, folder).await?.and_then(|r| parse_remote(&r)).ok_or(IssueProblem::NoProject)
}

/// A project of another tracker has no repository.
fn repo_in(p: &Project) -> Result<&Repo, IssueProblem> {
    match p {
        Project::Github(repo) => Ok(repo),
        Project::Linear(_) => Err(IssueProblem::NoProject),
    }
}

/// The repository of `folder` and the branch it is on, if work happens
/// there: not on a main branch.
pub async fn branch(tools: &Tools, folder: &Path) -> Option<(Repo, String)> {
    let at = folder.to_owned();
    // A folder on a disk that doesn't answer must not hold up the rest.
    if !lock(&READING).insert(at.clone()) {
        return None;
    }
    let read = tokio::task::spawn_blocking(move || {
        let branch = branch_of(&at);
        lock(&READING).remove(&at);
        branch
    });
    let branch = tokio::time::timeout(GIT_LIMIT, read).await.ok()?.ok()??;
    if matches!(branch.as_str(), "main" | "master") {
        return None;
    }
    Some((repo_of(tools, folder).await.ok()?, branch))
}

pub async fn pulls(tools: &Tools, p: &Repo, branches: &[String], numbers: &[u64]) -> Result<Pulls, IssueProblem> {
    const FIELDS: &str = "number title url state isDraft";
    let vars: String = (0..branches.len()).map(|i| format!(",$b{i}:String!")).collect();
    // Forks may have a branch of that name, too.
    let by_branch: String = (0..branches.len())
        .map(|i| format!(" b{i}:pullRequests(headRefName:$b{i},first:10,orderBy:{{field:CREATED_AT,direction:DESC}}){{nodes{{{FIELDS} isCrossRepository}}}}"))
        .collect();
    let by_number: String = numbers.iter().map(|n| format!(" p{n}:pullRequest(number:{n}){{{FIELDS}}}")).collect();
    let mut args = vec![
        "api".to_owned(),
        "graphql".to_owned(),
        "-f".to_owned(),
        format!("query=query($owner:String!,$repo:String!{vars}){{repository(owner:$owner,name:$repo){{defaultBranchRef{{name}}{by_branch}{by_number}}}}}"),
    ];
    let values = [("owner".to_owned(), &p.owner), ("repo".to_owned(), &p.repo)];
    for (name, value) in values.into_iter().chain(branches.iter().enumerate().map(|(i, b)| (format!("b{i}"), b))) {
        args.extend(["-f".to_owned(), format!("{name}={value}")]);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = match gh(tools, &args).await {
        // One that doesn't exist fails the call, but the others are in the answer.
        Err(RunError::Failed { code: Some(1), stdout, .. }) if !stdout.is_empty() => stdout,
        // Not logged here: it is asked every two minutes.
        answer => answer.map_err(|e| kind(&e))?,
    };
    let v: Value = serde_json::from_slice(&out).map_err(|_| IssueProblem::Failed)?;
    let r = v.pointer("/data/repository").filter(|r| r.is_object()).ok_or(IssueProblem::Failed)?;
    let main = r.pointer("/defaultBranchRef/name").and_then(Value::as_str);
    let newest = |(i, branch): (usize, &String)| {
        let nodes = r.get(format!("b{i}"))?.get("nodes")?.as_array()?;
        let own = nodes.iter().find(|n| n["isCrossRepository"].as_bool() == Some(false));
        own.filter(|_| main != Some(branch.as_str())).and_then(|n| pull(p, n))
    };
    let by_number = numbers.iter().filter_map(|n| pull(p, r.get(format!("p{n}"))?));
    Ok((branches.iter().enumerate().map(newest).collect(), by_number.collect()))
}

/// The pull request that `command` created, by its `output`.
pub fn created_pull(command: &str, output: &str) -> Option<PullId> {
    let words: Vec<&str> = command.split_whitespace().collect();
    if !words.windows(3).any(|w| w[0].ends_with("gh") && w[1..] == ["pr", "create"]) {
        return None;
    }
    output.lines().find_map(|line| {
        let url = line.trim();
        let mut parts = url.strip_prefix("https://github.com/")?.split('/');
        let (owner, repo, kind, number) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let at = parse_remote(&format!("https://github.com/{owner}/{repo}"))?;
        let ok = kind == "pull" && parts.next().is_none() && number.bytes().all(|b| b.is_ascii_digit());
        Some(PullId { repo: at, number: number.parse().ok().filter(|_| ok)?, url: url.to_owned() })
    })
}

/// The branch checked out in `folder`, from git's own files: most folders are
/// on a main branch or in no repository, and need no `git` for that.
fn branch_of(folder: &Path) -> Option<String> {
    let git = folder.ancestors().map(|f| f.join(".git")).find(|g| g.exists())?;
    // In a worktree, `.git` is a file that names its folder.
    let dir = match std::fs::read_to_string(&git) {
        Ok(file) => git.parent()?.join(file.trim().strip_prefix("gitdir:")?.trim()),
        Err(_) => git,
    };
    let head = std::fs::read_to_string(dir.join("HEAD")).ok()?;
    head.trim().strip_prefix("ref: refs/heads/").map(str::to_owned)
}

/// The `fields` of issue `number`; `Ok(None)` if there is none.
async fn issue(access: &Access, p: &Repo, number: &str, fields: &str) -> Result<Option<Value>, IssueProblem> {
    let query = format!("query($owner:String!,$repo:String!,$number:Int!){{repository(owner:$owner,name:$repo){{issue(number:$number){{{fields}}}}}}}");
    let (q, o, r, n) = (format!("query={query}"), format!("owner={}", p.owner), format!("repo={}", p.repo), format!("number={number}"));
    let out = match gh(&access.tools, &["api", "graphql", "-f", &q, "-f", &o, "-f", &r, "-F", &n]).await {
        Ok(o) => o,
        Err(RunError::Failed { code: Some(1), stdout, .. }) if contains(&stdout, b"\"type\":\"NOT_FOUND\"") => return Ok(None),
        Err(e) => return Err(problem(&e)),
    };
    let mut v: Value = serde_json::from_slice(&out).map_err(|_| failed("unreadable answer"))?;
    Ok(v.pointer_mut("/data/repository/issue").map(Value::take).filter(|n| !n.is_null()))
}

async fn gh(tools: &Tools, args: &[&str]) -> Result<Vec<u8>, RunError> {
    tools.run("gh", args, Path::new("/"), b"", GH_LIMIT).await
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Exit 4 is `gh`'s "not signed in".
fn kind(e: &RunError) -> IssueProblem {
    match e {
        RunError::NotFound => IssueProblem::NoTool,
        RunError::Failed { code: Some(4), .. } => IssueProblem::SignedOut,
        _ => IssueProblem::Failed,
    }
}

/// Logged without any issue text.
fn problem(e: &RunError) -> IssueProblem {
    match e {
        RunError::NotFound | RunError::Failed { code: Some(4), .. } => kind(e),
        RunError::Failed { code, .. } => failed(&format!("gh exited with {code:?}")),
        RunError::TimedOut => failed("gh timed out"),
        RunError::Io(e) => failed(&format!("gh: {e}")),
    }
}

fn failed(why: &str) -> IssueProblem {
    eprintln!("rlyehd: issues: {why}");
    IssueProblem::Failed
}

fn pull(p: &Repo, n: &Value) -> Option<PullRequest> {
    Some(PullRequest {
        repo: format!("{}/{}", p.owner, p.repo),
        number: n["number"].as_u64()?,
        url: n["url"].as_str()?.to_owned(),
        title: title(n),
        state: match n["state"].as_str()? {
            "MERGED" => PullState::Merged,
            "CLOSED" => PullState::Closed,
            _ if n["isDraft"].as_bool() == Some(true) => PullState::Draft,
            _ => PullState::Open,
        },
    })
}

fn title(n: &Value) -> String {
    clean_text(n["title"].as_str().unwrap_or_default()).replace('\n', " ").trim().to_owned()
}

fn subs(n: &Value) -> Option<SubIssues> {
    let s = n.get("subIssuesSummary")?;
    let total = s["total"].as_u64()? as u32;
    (total > 0).then(|| SubIssues { done: s["completed"].as_u64().unwrap_or(0) as u32, total })
}

fn parent(n: &Value) -> Option<String> {
    n.pointer("/parent/number").and_then(Value::as_u64).map(|p| format!("#{p}"))
}

fn info(n: &Value) -> Option<IssueInfo> {
    Some(IssueInfo {
        key: format!("#{}", n["number"].as_u64()?),
        title: title(n),
        url: n["url"].as_str()?.to_owned(),
        parent: parent(n),
        subs: subs(n),
        updated_at: n["updatedAt"].as_str().unwrap_or_default().to_owned(),
        mine: false,
        status: None,
    })
}

/// The project of a remote URL: `https://github.com/o/r(.git)`,
/// `git@github.com:o/r(.git)`, `ssh://git@github.com/o/r`, also with an SSH
/// host alias starting `github.com-`.
fn parse_remote(url: &str) -> Option<Repo> {
    let Remote { scheme, host, path } = split_remote(url)?;
    if scheme == "http" || (host != "github.com" && !host.starts_with("github.com-")) {
        return None;
    }
    let (owner, repo) = path.split_once('/')?;
    let name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (name(owner) && name(repo)).then(|| Repo { owner: owner.to_owned(), repo: repo.to_owned() })
}

/// The digits at the start of `s`, if a word ends after them.
fn number_at(s: &str) -> Option<&str> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    let ends = !s[n..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
    (n > 0 && n <= 9 && ends).then(|| &s[..n])
}

/// `https://github.com/<owner>/<repo>/issues/<n>`: owner, repo, the number, and the length of the URL.
fn issue_url(s: &str) -> Option<(&str, &str, &str, usize)> {
    let rest = s.strip_prefix("https://github.com/")?;
    let mut parts = rest.splitn(4, '/');
    let (owner, repo, kind, tail) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() || kind != "issues" {
        return None;
    }
    let n = number_at(tail)?;
    Some((owner, repo, n, s.len() - tail.len() + n.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = PathBuf::from(format!("/tmp/cxg{}{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn script(dir: &Path, name: &str, body: &str) {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn repo() -> Repo {
        Repo { owner: "o".into(), repo: "r".into() }
    }

    fn project() -> Project {
        Project::Github(repo())
    }

    fn node(n: u32, title: &str, parent: Option<u32>, subs: (u32, u32)) -> String {
        let parent = parent.map_or("null".into(), |p| format!("{{\"number\":{p}}}"));
        format!(
            "{{\"number\":{n},\"title\":{},\"url\":\"https://github.com/o/r/issues/{n}\",\"updatedAt\":\"2026-12-01T10:00:00Z\",\
             \"parent\":{parent},\"subIssuesSummary\":{{\"completed\":{},\"total\":{}}}}}",
            serde_json::to_string(title).unwrap(),
            subs.0,
            subs.1
        )
    }

    fn page(nodes: &[String], next: Option<&str>) -> String {
        let (has, cur) = next.map_or(("false", "null".to_owned()), |c| ("true", format!("{c:?}")));
        format!(
            "{{\"data\":{{\"repository\":{{\"issues\":{{\"pageInfo\":{{\"hasNextPage\":{has},\"endCursor\":{cur}}},\"nodes\":[{}]}}}}}}}}",
            nodes.join(",")
        )
    }

    #[test]
    fn remotes() {
        let p = |u| parse_remote(u).map(|p| format!("{}/{}", p.owner, p.repo));
        let some = Some("o/r".to_owned());
        assert_eq!(p("https://github.com/o/r"), some);
        assert_eq!(p("https://github.com/o/r.git"), some);
        assert_eq!(p("git@github.com:o/r.git"), some);
        assert_eq!(p("git@github.com:o/r"), some);
        assert_eq!(p("ssh://git@github.com/o/r"), some);
        assert_eq!(p("git@github.com-work:o/r.git"), some);
        assert_eq!(p("ssh://git@github.com-work/o/r"), some);
        assert_eq!(p("https://gitlab.com/o/r.git"), None);
        assert_eq!(p("git@gitlab.com:o/r.git"), None);
        assert_eq!(p("https://github.com/o"), None);
        assert_eq!(p(""), None);
    }

    #[tokio::test]
    async fn detect_reads_the_origin_and_no_repository_is_none() {
        let dir = tmp("d");
        script(&dir, "git", "case \"$2\" in /good) echo 'git@github.com:o/r.git';; *) exit 128;; esac");
        let t = Access::for_test(Tools::with_path(&dir));
        assert_eq!(tracker_for_test().detect(&t, Path::new("/")).await, Err(IssueProblem::NoProject));
        let good = dir.join("good");
        // The stub looks at its second argument, `-C <folder>`'s folder.
        script(&dir, "git", &format!("case \"$2\" in {}) echo 'git@github.com:o/r.git';; *) exit 128;; esac", good.display()));
        std::fs::create_dir(&good).unwrap();
        assert_eq!(tracker_for_test().detect(&t, &good).await, Ok(project()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tracker_for_test() -> &'static dyn Tracker {
        &GitHub
    }

    #[tokio::test]
    async fn list_pages_and_maps() {
        let dir = tmp("l");
        std::fs::write(
            dir.join("p1"),
            page(&[node(803, "Admin", Some(811), (0, 0)), node(811, "Epic", None, (8, 12))], Some("CUR1")),
        )
        .unwrap();
        std::fs::write(dir.join("p2"), page(&[node(5, "Old", None, (0, 0))], None)).unwrap();
        script(&dir, "gh", "d=$(dirname \"$0\")\ncase \"$*\" in *after=CUR1*) cat $d/p2;; *) cat $d/p1;; esac");
        let t = Access::for_test(Tools::with_path(&dir));
        let (issues, more) = tracker_for_test().list(&t, &project()).await.unwrap();
        assert!(!more);
        let keys: Vec<_> = issues.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["#803", "#811", "#5"]);
        assert_eq!(issues[0].parent.as_deref(), Some("#811"));
        assert_eq!(issues[0].subs, None);
        assert_eq!(issues[1].subs, Some(SubIssues { done: 8, total: 12 }));
        assert_eq!(issues[2].parent, None);
        assert_eq!(issues[0].url, "https://github.com/o/r/issues/803");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn open_sub_issues_are_read_with_their_texts() {
        let dir = tmp("subs");
        let sub = |n: u32, state: &str, repo: &str, body: &str, subs: (u32, u32)| {
            let mut v: Value = serde_json::from_str(&node(n, "Sub", Some(11), subs)).unwrap();
            v["state"] = state.into();
            v["body"] = body.into();
            v["repository"] = serde_json::json!({ "nameWithOwner": repo });
            v
        };
        // The remote may still have a name from before a move.
        let nodes = [
            sub(12, "OPEN", "new/r", "Fix\u{1b}[1m it", (0, 0)),
            sub(13, "CLOSED", "new/r", "", (0, 0)),
            sub(14, "OPEN", "new/r", "", (1, 3)),
            sub(12, "OPEN", "o/other", "", (0, 0)),
        ];
        let answer = serde_json::json!({ "data": { "repository": { "issue": { "repository": { "nameWithOwner": "new/r" }, "subIssues": { "nodes": nodes } } } } });
        std::fs::write(dir.join("a"), answer.to_string()).unwrap();
        script(&dir, "gh", "case \"$*\" in *'subIssues('*number=11*) cat \"$(dirname \"$0\")/a\";; *) echo '{\"errors\":[{\"type\":\"NOT_FOUND\"}]}'; exit 1;; esac");
        let t = Access::for_test(Tools::with_path(&dir));
        let got = tracker_for_test().open_subs(&t, &project(), "#11").await.unwrap().unwrap();
        assert_eq!(got.open.iter().map(|s| s.info.key.as_str()).collect::<Vec<_>>(), ["#12", "#14"]);
        assert_eq!(got.open[0].body, "Fix it");
        assert_eq!(got.open[1].info.subs, Some(SubIssues { done: 1, total: 3 }));
        assert_eq!(got.elsewhere, 1);
        assert_eq!(tracker_for_test().open_subs(&t, &project(), "#99").await, Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn list_stops_after_five_pages_and_says_more() {
        let dir = tmp("m");
        std::fs::write(dir.join("p"), page(&[node(1, "x", None, (0, 0))], Some("C"))).unwrap();
        script(&dir, "gh", "echo x >> \"$(dirname \"$0\")/calls\"\ncat \"$(dirname \"$0\")/p\"");
        let t = Access::for_test(Tools::with_path(&dir));
        let (issues, more) = tracker_for_test().list(&t, &project()).await.unwrap();
        assert!(more);
        assert_eq!(issues.len(), 5);
        assert_eq!(std::fs::read_to_string(dir.join("calls")).unwrap().lines().count(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn each_branch_gets_its_own_and_an_unknown_number_nothing() {
        let dir = tmp("pulls");
        let tools = Tools::with_path(&dir);
        let p = |n: u32, state: &str| format!(r#"{{"number":{n},"title":"T{n}","url":"u{n}","state":"{state}","isDraft":false,"isCrossRepository":false}}"#);
        let answer = format!(
            r#"{{"data":{{"repository":{{"defaultBranchRef":{{"name":"trunk"}},"b0":{{"nodes":[{}]}},"b1":{{"nodes":[]}},"b2":{{"nodes":[{}]}},"p7":{},"p8":null}}}},"errors":[{{"type":"NOT_FOUND"}}]}}"#,
            p(1, "OPEN"), p(3, "CLOSED"), p(7, "MERGED"),
        );
        std::fs::write(dir.join("a"), answer).unwrap();
        script(&dir, "gh", "cat \"$(dirname \"$0\")/a\"; exit 1");
        let branches = ["x", "y", "z"].map(String::from);
        let (by_branch, by_number) = pulls(&tools, &repo(), &branches, &[7, 8]).await.unwrap();
        let brief = |p: &PullRequest| (p.number, p.state);
        assert_eq!(by_branch.iter().map(|p| p.as_ref().map(brief)).collect::<Vec<_>>(), [Some((1, PullState::Open)), None, Some((3, PullState::Closed))]);
        assert_eq!(by_number.iter().map(brief).collect::<Vec<_>>(), [(7, PullState::Merged)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_branch_of_a_folder() {
        let dir = std::env::temp_dir().join(format!("cthux-branch-{}", std::process::id()));
        let write = |file: &str, text: &str| {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        let branch = |folder: &str| branch_of(&dir.join(folder));
        write("repo/.git/HEAD", "ref: refs/heads/main\n");
        write("repo/.git/worktrees/w/HEAD", "ref: refs/heads/workspace/gh-1-x\n");
        write("repo/w/.git", "gitdir: ../.git/worktrees/w\n");
        write("repo/w/src/a", "");
        write("detached/.git/HEAD", "5054f914e12c28e68b4d4612ca140553d479b49f\n");
        write("none/a", "");
        assert_eq!(branch("repo").as_deref(), Some("main"));
        assert_eq!(branch("repo/w/src").as_deref(), Some("workspace/gh-1-x"));
        assert_eq!((branch("detached"), branch("none")), (None, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pull_request_that_a_command_created() {
        let made = |command: &str, output: &str| created_pull(command, output).map(|p| (p.repo.owner, p.repo.repo, p.number));
        let url = "https://github.com/o/r/pull/943";
        let it = Some(("o".to_string(), "r".to_string(), 943));
        assert_eq!(made("git push && gh pr  create --title x", &format!("remote: https://github.com/o/r/pull/new/b\n{url}\n{{\"number\":1}}")), it);
        assert_eq!(made("/opt/homebrew/bin/gh pr create --body \"$(cat x)\"", url), it);
        assert_eq!(made("gh pr view 943", url), None);
        assert_eq!(made("gh pr create", &format!("see {url}")), None);
        assert_eq!(made("gh pr create", "https://github.com/o/r/issues/943"), None);
        assert_eq!(made("gh pr create", "https://github.com/o/r/pull/943/files"), None);
    }

    #[tokio::test]
    async fn problems_from_gh() {
        let dir = tmp("p");
        let t = Access::for_test(Tools::with_path(&dir));
        assert_eq!(tracker_for_test().list(&t, &project()).await, Err(IssueProblem::NoTool));
        script(&dir, "gh", "echo 'not signed in' >&2; exit 4");
        assert_eq!(tracker_for_test().list(&t, &project()).await, Err(IssueProblem::SignedOut));
        script(&dir, "gh", "echo boom >&2; exit 1");
        assert_eq!(tracker_for_test().list(&t, &project()).await, Err(IssueProblem::Failed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_pull_request_is_no_issue() {
        let dir = tmp("r");
        let answer = r#"{"data":{"repository":{"issue":null}},"errors":[{"type":"NOT_FOUND","path":["repository","issue"],"message":"Could not resolve to an Issue with the number of 9."}]}"#;
        std::fs::write(dir.join("a"), answer).unwrap();
        script(&dir, "gh", "cat \"$(dirname \"$0\")/a\"; exit 1");
        let t = Access::for_test(Tools::with_path(&dir));
        assert_eq!(tracker_for_test().read(&t, &project(), "#9").await, Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn read_maps_an_issue() {
        let dir = tmp("i");
        let ans = r##"{"data":{"repository":{"issue":{"number":803,"title":"Admin","url":"https://github.com/o/r/issues/803","state":"OPEN","body":"Do it\r\nnow","parent":{"number":811},"subIssuesSummary":{"completed":1,"total":2}}}}}"##;
        std::fs::write(dir.join("a"), ans).unwrap();
        script(&dir, "gh", "cat \"$(dirname \"$0\")/a\"");
        let t = Access::for_test(Tools::with_path(&dir));
        let d = tracker_for_test().read(&t, &project(), "#803").await.unwrap().unwrap();
        assert_eq!(d.issue.key, "#803");
        assert!(d.issue.open);
        assert_eq!(d.issue.subs, Some(SubIssues { done: 1, total: 2 }));
        assert_eq!(d.body, "Do it\nnow");
        assert_eq!(d.parent.as_deref(), Some("#811"));
        assert_eq!(tracker_for_test().read(&t, &project(), "803; rm").await, Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn an_issue_of_another_repository_is_not_ours() {
        let dir = tmp("o");
        let ans = r##"{"data":{"repository":{"issue":{"number":12,"title":"T","url":"u","state":"OPEN","body":"","parent":null,"subIssuesSummary":{"completed":0,"total":0}}}}}"##;
        std::fs::write(dir.join("a"), ans).unwrap();
        script(&dir, "gh", "echo x >> \"$(dirname \"$0\")/calls\"\ncat \"$(dirname \"$0\")/a\"");
        let t = Access::for_test(Tools::with_path(&dir));
        let tr = tracker_for_test();
        assert_eq!(tr.read(&t, &project(), "other/repo#12").await, Ok(None));
        assert_eq!(tr.read(&t, &project(), "o/r#x").await, Ok(None));
        assert!(!dir.join("calls").exists(), "gh was started for a foreign key");
        let d = tr.read(&t, &project(), "O/R#12").await.unwrap().unwrap();
        assert_eq!(d.issue.key, "#12");
        assert_eq!(tr.read(&t, &project(), "#12").await.unwrap().unwrap().issue.key, "#12");
        assert_eq!(std::fs::read_to_string(dir.join("calls")).unwrap().lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn titles_are_cleaned() {
        let dir = tmp("t");
        std::fs::write(dir.join("p"), page(&[node(1, "\u{1b}[31mRed\u{202e} title", None, (0, 0))], None)).unwrap();
        script(&dir, "gh", "cat \"$(dirname \"$0\")/p\"");
        let t = Access::for_test(Tools::with_path(&dir));
        let (issues, _) = tracker_for_test().list(&t, &project()).await.unwrap();
        assert_eq!(issues[0].title, "Red title");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mentions_table() {
        let m = |t: &str| tracker_for_test().mentions(t).into_iter().map(|m| (m.key, m.phrase)).collect::<Vec<_>>();
        let k = |s: &str, p: bool| (s.to_owned(), p);
        assert_eq!(m("take #803, part of #811"), [k("#803", false), k("#811", false)]);
        assert_eq!(m("Work on GH issue #858"), [k("#858", true)]);
        assert_eq!(m("please work on the github issue #7."), [k("#7", true)]);
        assert_eq!(m("work now on #7"), [k("#7", false)]);
        assert_eq!(m("color #123abc"), []);
        assert_eq!(m("a#5"), []);
        assert_eq!(m("see https://example.com/x#12"), []);
        assert_eq!(m("see https://github.com/o/r/issues/123"), [k("o/r#123", false)]);
        assert_eq!(m("work on https://github.com/o/r/issues/123 and #5"), [k("o/r#123", true), k("#5", false)]);
        assert_eq!(m("https://github.com/o/r/pull/5"), []);
        assert_eq!(m("#4 and #4, (#4)"), [k("#4", false)]);
        assert_eq!(m("ünï #9 é"), [k("#9", false)]);
        // The text for a parent issue; only the one it is about.
        assert_eq!(m("\n read GH issue #811 and its open sub-issues, then #5"), [k("#811", true), k("#5", false)]);
        assert_eq!(m("Read gh issue #811 and its comments"), [k("#811", false)]);
        assert_eq!(m("Read gh issue #811x and its open sub-issues"), []);
        assert_eq!(m("Don't read gh issue #811 and its open sub-issues"), [k("#811", false)]);
        assert_eq!(m("Read gh issue ünï"), []);
    }

    #[test]
    fn phrases() {
        let mut i = IssueRef { key: "#858".into(), title: "t".into(), url: "u".into(), open: true, subs: None };
        let tr = tracker_for_test();
        assert_eq!(tr.phrase(&i), "work on gh issue #858");
        i.key = "#811".into();
        i.subs = Some(SubIssues { done: 8, total: 12 });
        assert_eq!(
            tr.phrase(&i),
            "Read gh issue #811 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so."
        );
        i.subs = Some(SubIssues { done: 12, total: 12 });
        assert_eq!(tr.phrase(&i), "work on gh issue #811");
    }

    #[test]
    fn every_phrase_is_recognised() {
        let tr = tracker_for_test();
        for subs in [None, Some(SubIssues { done: 8, total: 12 }), Some(SubIssues { done: 12, total: 12 })] {
            let i = IssueRef { key: "#811".into(), title: "t".into(), url: "u".into(), open: true, subs };
            assert_eq!(tr.mentions(&tr.phrase(&i)), [Mention { key: "#811".into(), phrase: true }], "{:?}", i.subs);
        }
    }

    #[test]
    fn folder_table() {
        let tr = tracker_for_test();
        let ws = Path::new("/w/proj");
        assert_eq!(tr.from_folder(Path::new("/w/proj/.claude/worktrees/gh-803-admin/backend"), ws), Some("#803".into()));
        assert_eq!(tr.from_folder(Path::new("/w/proj/gh-12"), ws), Some("#12".into()));
        assert_eq!(tr.from_folder(Path::new("/w/proj/gh-5/gh-6-x"), ws), Some("#6".into()));
        assert_eq!(tr.from_folder(Path::new("/w/proj/gh-pages"), ws), None);
        assert_eq!(tr.from_folder(Path::new("/w/proj/gh-12x"), ws), None);
        assert_eq!(tr.from_folder(Path::new("/elsewhere/gh-12-x"), ws), None);
        assert_eq!(tr.from_folder(ws, ws), None);
    }
}
