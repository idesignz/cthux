//! Issues of one Linear team, read with the user's key.

mod ask;
mod key;
mod read;
mod texts;

use super::{phrases, Fut, IssueDetails, IssueInfo, IssueProblem, IssueRef, LinearTeam, Mention, OpenSubs, Project, Tracker};
use cthux_proto::Secret;
use serde_json::json;
use std::path::Path;

pub use ask::Access;
pub use key::clean_key;

/// So many pages of 250 sub-issues are counted.
const SUB_PAGES: usize = 2;

pub(super) struct Linear {
    pub team: LinearTeam,
}

impl Tracker for Linear {
    fn detect<'a>(&'a self, _: &'a Access, _: &'a Path) -> Fut<'a, Result<Project, IssueProblem>> {
        Box::pin(async move { Ok(Project::Linear(self.team.clone())) })
    }

    fn list<'a>(&'a self, access: &'a Access, _: &'a Project) -> Fut<'a, Result<(Vec<IssueInfo>, bool), IssueProblem>> {
        Box::pin(async move {
            let (listed, subs) = tokio::join!(self.listed(access), self.subs(access));
            let (mut issues, more) = listed?;
            if let Some(subs) = subs? {
                subs.put_into(&mut issues);
            }
            Ok((issues, more))
        })
    }

    fn read<'a>(&'a self, access: &'a Access, _: &'a Project, key: &'a str) -> Fut<'a, Result<Option<IssueDetails>, IssueProblem>> {
        Box::pin(async move {
            let Some(number) = texts::number_of(&self.team.key, key) else { return Ok(None) };
            let data = access.ask(&read::issue_query(), json!({ "team": self.team.id, "number": number })).await?;
            read::page(&data, "issues")?.0.first().map(read::details).transpose()
        })
    }

    fn open_subs<'a>(&'a self, access: &'a Access, _: &'a Project, key: &'a str) -> Fut<'a, Result<Option<OpenSubs>, IssueProblem>> {
        Box::pin(async move {
            let Some(number) = texts::number_of(&self.team.key, key) else { return Ok(None) };
            let data = access.ask(&read::open_subs_query(), json!({ "team": self.team.id, "number": number })).await?;
            read::open_subs(&data, &self.team.id).map(Some)
        })
    }

    fn short_key(&self, _: &Project, key: &str) -> Option<String> {
        texts::number_of(&self.team.key, key).map(|n| format!("{}-{n}", self.team.key))
    }

    fn advice(&self, problem: IssueProblem) -> &'static str {
        match problem {
            IssueProblem::SignedOut => "Connect Linear in Settings first.",
            IssueProblem::KeyRefused => "Linear doesn't accept the key any more. Enter a new one in Settings.",
            IssueProblem::KeyDenied => "macOS didn't give cthux the Linear key.",
            IssueProblem::TeamGone => "Linear doesn't show this team to you. Choose another one.",
            IssueProblem::Failed | IssueProblem::NoTool | IssueProblem::NoProject => "Linear didn't answer. Try again in a moment.",
        }
    }

    fn phrase(&self, issue: &IssueRef) -> String {
        phrases::phrase(texts::WORD, issue)
    }

    fn lead_phrase(&self, issue: &IssueRef, subs: &[String]) -> String {
        phrases::lead_phrase(texts::WORD, issue, subs)
    }

    fn mentions(&self, text: &str) -> Vec<Mention> {
        texts::mentions(&self.team.key, text)
    }

    fn from_folder(&self, cwd: &Path, workspace: &Path) -> Option<String> {
        texts::from_folder(&self.team.key, cwd, workspace)
    }
}

impl Linear {
    async fn listed(&self, access: &Access) -> Result<(Vec<IssueInfo>, bool), IssueProblem> {
        let data = access.ask(&read::first_query(), json!({ "team": self.team.id })).await?;
        if read::page(&data, "teams")?.0.is_empty() {
            return Err(IssueProblem::TeamGone);
        }
        let (own, more_own) = read::page(&data, "own")?;
        let (all, mut next) = read::page(&data, "all")?;
        let mut all: Vec<IssueInfo> = all.iter().filter_map(read::info).collect();
        while let Some(after) = next.take_if(|_| all.len() < read::MOST) {
            let data = access.ask(&read::next_query(), json!({ "team": self.team.id, "after": after })).await?;
            let (nodes, then) = read::page(&data, "all")?;
            all.extend(nodes.iter().filter_map(read::info));
            // Without this, an answer that makes no progress would never end.
            next = then.filter(|_| !nodes.is_empty());
        }
        Ok(read::merge(own.iter().filter_map(read::info).collect(), all, more_own.is_some() || next.is_some()))
    }

    /// None: there are too many to count, and a wrong count is worse than none.
    async fn subs(&self, access: &Access) -> Result<Option<read::Subs>, IssueProblem> {
        let mut subs = read::Subs::default();
        let mut after = None;
        for _ in 0..SUB_PAGES {
            let data = access.ask(&read::subs_query(), json!({ "team": self.team.id, "after": after })).await?;
            let (nodes, next) = read::page(&data, "issues")?;
            subs.add(nodes);
            match next {
                Some(_) => after = next,
                None => return Ok(Some(subs)),
            }
        }
        Ok(None)
    }
}

/// Whose key it is: their name and their organisation's. `key`: one that
/// isn't stored yet, instead of the stored one.
pub async fn who(access: &Access, key: Option<&Secret>) -> Result<(String, String), IssueProblem> {
    const QUERY: &str = "query Viewer {viewer{name organization{name}}}";
    let data = match key {
        Some(key) => access.ask_with(key, QUERY, json!({})).await?,
        None => access.ask(QUERY, json!({})).await?,
    };
    let name = |at: &str| data.pointer(at).and_then(|n| n.as_str()).map(read::line).ok_or(IssueProblem::Failed);
    Ok((name("/viewer/name")?, name("/viewer/organization/name")?))
}

/// The teams that the key shows, by name.
pub async fn teams(access: &Access) -> Result<Vec<LinearTeam>, IssueProblem> {
    /// More than any organisation has.
    const PAGES: usize = 20;
    let mut teams = Vec::new();
    let mut after = None;
    for _ in 0..PAGES {
        let query = "query Teams($after:String){teams(first:250,after:$after){nodes{id key name} pageInfo{hasNextPage endCursor}}}";
        let data = access.ask(query, json!({ "after": after })).await?;
        let (nodes, next) = read::page(&data, "teams")?;
        teams.extend(nodes.iter().filter_map(read::team));
        after = next;
        if after.is_none() {
            break;
        }
    }
    teams.sort_by_key(|t| t.name.to_lowercase());
    Ok(teams)
}
