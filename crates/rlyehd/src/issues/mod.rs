//! Issue trackers. Only GitHub, through the user's `gh`, for now; nothing
//! outside this module knows which.

mod address;
mod github;

use crate::tools::{RunError, Tools};
use cthux_proto::PullRequest;
pub use address::repo_address;
pub use cthux_proto::{IssueInfo, IssueProblem, IssueRef};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

const GIT_LIMIT: Duration = Duration::from_secs(5);

/// The git remote `origin` of the repository `folder` is in; `Ok(None)`: it is
/// in none, or that has no `origin`. An error if git doesn't say.
async fn origin(tools: &Tools, folder: &Path) -> Result<Option<String>, IssueProblem> {
    match tools.run("git", &["-C", &folder.to_string_lossy(), "remote", "get-url", "origin"], folder, b"", GIT_LIMIT).await {
        Ok(out) => Ok(Some(String::from_utf8_lossy(&out).trim().to_owned())),
        // No such remote, and no repository.
        Err(RunError::Failed { code: Some(2 | 128), .. }) => Ok(None),
        Err(e) => {
            eprintln!("rlyehd: git remote of {}: {e:?}", folder.display());
            Err(IssueProblem::Failed)
        }
    }
}

/// The tracker project of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub owner: String,
    pub repo: String,
}

/// One issue, read in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueDetails {
    pub issue: IssueRef,
    pub body: String,
    /// The key of the parent issue, if it is a sub-issue.
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullId {
    pub project: Project,
    pub number: u64,
    pub url: String,
}

/// An issue a text points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub key: String,
    /// The text says to work on it, like "work on #803" or what
    /// `Tracker::phrase` gives.
    pub phrase: bool,
}

/// The newest of each branch asked for, in their order, and those asked for by number.
pub type Pulls = (Vec<Option<PullRequest>>, Vec<PullRequest>);

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Tracker: Send + Sync {
    /// The project `folder` belongs to; `NoProject` if it has none on this tracker.
    fn detect<'a>(&'a self, tools: &'a Tools, folder: &'a Path) -> Fut<'a, Result<Project, IssueProblem>>;
    /// Up to 500 open issues, newest change first; `true` when there are more.
    fn list<'a>(&'a self, tools: &'a Tools, p: &'a Project) -> Fut<'a, Result<(Vec<IssueInfo>, bool), IssueProblem>>;
    /// `key` is `#12` or `owner/repo#12`. `Ok(None)`: no such issue (or a pull
    /// request), or one of another project.
    fn read<'a>(&'a self, tools: &'a Tools, p: &'a Project, key: &'a str) -> Fut<'a, Result<Option<IssueDetails>, IssueProblem>>;
    /// The project of `folder` and the branch it is on, if work happens
    /// there: not on a main branch.
    fn branch<'a>(&'a self, tools: &'a Tools, folder: &'a Path) -> Fut<'a, Option<(Project, String)>>;
    fn pulls<'a>(&'a self, tools: &'a Tools, p: &'a Project, branches: &'a [String], numbers: &'a [u64]) -> Fut<'a, Result<Pulls, IssueProblem>>;
    /// The pull request that `command` created, by its `output`.
    fn created_pull(&self, command: &str, output: &str) -> Option<PullId>;
    /// `key` as the issues of `p` have it: `#12`, also for `owner/repo#12`.
    /// None: one of another project.
    fn short_key(&self, p: &Project, key: &str) -> Option<String>;
    /// What the user can do about `problem`.
    fn advice(&self, problem: IssueProblem) -> &'static str;
    /// What to type into a session to have it work on `issue`.
    fn phrase(&self, issue: &IssueRef) -> String;
    /// The issues `text` points to, in order, each key once.
    fn mentions(&self, text: &str) -> Vec<Mention>;
    /// The issue a worktree folder is named for: the innermost folder of
    /// `cwd` below `workspace` that names one.
    fn from_folder(&self, cwd: &Path, workspace: &Path) -> Option<String>;
}

/// The tracker in use.
pub fn tracker() -> &'static dyn Tracker {
    &github::GitHub
}
