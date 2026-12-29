//! Issues of one Linear team.

mod ask;
mod key;

use super::{Fut, IssueDetails, IssueInfo, IssueProblem, IssueRef, LinearTeam, Mention, Project, Tracker};
use std::path::Path;

pub use ask::Access;
pub use key::clean_key;

pub(super) struct Linear {
    pub team: LinearTeam,
}

impl Tracker for Linear {
    fn detect<'a>(&'a self, _: &'a Access, _: &'a Path) -> Fut<'a, Result<Project, IssueProblem>> {
        Box::pin(async move { Ok(Project::Linear(self.team.clone())) })
    }

    fn list<'a>(&'a self, _: &'a Access, _: &'a Project) -> Fut<'a, Result<(Vec<IssueInfo>, bool), IssueProblem>> {
        Box::pin(async { Err(IssueProblem::Failed) })
    }

    fn read<'a>(&'a self, _: &'a Access, _: &'a Project, _: &'a str) -> Fut<'a, Result<Option<IssueDetails>, IssueProblem>> {
        Box::pin(async { Err(IssueProblem::Failed) })
    }

    fn short_key(&self, _: &Project, _: &str) -> Option<String> {
        None
    }

    fn advice(&self, _: IssueProblem) -> &'static str {
        "Linear didn't answer. Try again in a moment."
    }

    fn phrase(&self, issue: &IssueRef) -> String {
        format!("work on linear issue {}", issue.key)
    }

    fn mentions(&self, _: &str) -> Vec<Mention> {
        vec![]
    }

    fn from_folder(&self, _: &Path, _: &Path) -> Option<String> {
        None
    }
}
