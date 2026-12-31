//! Issues in the sidebar and the briefs on cards.

use serde::{Deserialize, Serialize};

/// Sub-issues of an issue: how many are done out of how many.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubIssues {
    pub done: u32,
    pub total: u32,
}

/// An issue as a session links to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRef {
    /// `#799` on GitHub, `SHOP-754` in Linear.
    pub key: String,
    pub title: String,
    pub url: String,
    pub open: bool,
    #[serde(default)]
    pub subs: Option<SubIssues>,
}

/// An issue in the sidebar list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueInfo {
    pub key: String,
    pub title: String,
    pub url: String,
    /// The key of the parent issue, if it is a sub-issue.
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub subs: Option<SubIssues>,
    /// RFC 3339, UTC.
    pub updated_at: String,
    /// Assigned to the user. Only Linear says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mine: bool,
    /// Where it is in the team's workflow, in the team's words. Only Linear says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// Where a workspace's issues come from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tracker", rename_all = "snake_case")]
pub enum IssueSource {
    /// The repository that the workspace's folder is in.
    #[default]
    Github,
    Linear { team: LinearTeam },
}

impl IssueSource {
    pub fn is_default(&self) -> bool {
        *self == IssueSource::Github
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearTeam {
    /// Stays, whatever happens to `key` and `name`.
    pub id: String,
    /// What the keys of its issues begin with, like `SHOP`.
    pub key: String,
    pub name: String,
}

/// Whether cthux can read from Linear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LinearStatus {
    NotConnected,
    Connected { name: String, organisation: String },
    KeyRefused,
    KeyDenied,
    Failed,
}

/// What must not show up in a log or an error: `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(s.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// Why a workspace has no issue list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueProblem {
    /// The workspace's folder has no GitHub project.
    NoProject,
    /// The tool that reads issues is not installed.
    NoTool,
    /// For Linear: there is no key.
    SignedOut,
    Failed,
    /// Linear doesn't accept the key.
    KeyRefused,
    /// macOS doesn't give the key out.
    KeyDenied,
    /// The key works, but doesn't show the workspace's team.
    TeamGone,
}

/// A workspace's open issues, newest change first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueList {
    pub workspace: String,
    #[serde(default)]
    pub issues: Vec<IssueInfo>,
    /// There are more open issues than `issues` holds.
    #[serde(default)]
    pub more: bool,
    #[serde(default)]
    pub problem: Option<IssueProblem>,
}

/// An open sub-issue to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubIssueInfo {
    pub issue: IssueInfo,
    /// The first sentence of its text, for as long as there is no brief.
    #[serde(default)]
    pub start: Option<String>,
    /// What it is about, as in a session's brief.
    #[serde(default)]
    pub about: Option<String>,
    /// That is on its way: an `Event::SubBrief` follows.
    #[serde(default)]
    pub writing: bool,
}

/// The open sub-issues of an issue, in the tracker's order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubIssueList {
    #[serde(default)]
    pub issues: Vec<SubIssueInfo>,
    /// How many more are in another repository or team.
    #[serde(default)]
    pub elsewhere: u32,
}

/// An open question the agent put to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub text: String,
    #[serde(default)]
    pub choices: Vec<String>,
}

/// The agent's last message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub text: String,
    /// Milliseconds since the Unix epoch.
    pub at: u64,
}

/// An issue cthux thinks the session works on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub issue: IssueRef,
    /// It would replace an open linked issue.
    pub switch: bool,
}

/// Which model writes the briefs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BriefWriter {
    #[default]
    Apple,
    Claude,
}

/// What a card shows about its session. Everything but `session` is
/// optional: a brief starts empty and fills as it is written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefInfo {
    pub session: String,
    #[serde(default)]
    pub issue: Option<IssueRef>,
    #[serde(default)]
    pub suggestion: Option<Suggestion>,
    /// The short name (at most 40 characters).
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub about: Option<String>,
    /// `done` and `next` come from Claude only.
    #[serde(default)]
    pub done: Vec<String>,
    #[serde(default)]
    pub next: Vec<String>,
    #[serde(default)]
    pub report: Option<Report>,
    /// Headlines of what the agent reported so far, newest first, at most 6.
    #[serde(default)]
    pub so_far: Vec<Report>,
    #[serde(default)]
    pub questions: Vec<Question>,
    /// A summary is wanted, and waits for its writer or is being written.
    /// False while that writer is known to be unavailable.
    #[serde(default)]
    pub writing: bool,
    /// The last attempt to write one failed.
    #[serde(default)]
    pub failed: bool,
    /// A prompt sent to the agent got no reaction for 10 seconds.
    #[serde(default)]
    pub not_picked_up: bool,
    /// Milliseconds since the Unix epoch.
    #[serde(default)]
    pub written_at: Option<u64>,
    #[serde(default)]
    pub written_by: Option<BriefWriter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefSettings {
    pub writer: BriefWriter,
    /// Why Apple's model can't be used; None: it can.
    #[serde(default)]
    pub apple_problem: Option<String>,
}

/// Why an issue isn't started in a session, or in a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Blocked {
    HasIssue { issue: IssueRef },
    NoAgent,
    NeedsYou,
    Starting,
    /// In the middle of a turn, where it may ask for a permission any moment.
    Working,
    /// The agent's prompt holds text the user has not sent.
    UnsentText,
    /// The issue is closed.
    NotOpen,
    /// The orchestrator it is for decides for session `session`, called
    /// `name`, which has the issue open already.
    AlreadyOn { session: String, name: String, issue: IssueRef },
}
