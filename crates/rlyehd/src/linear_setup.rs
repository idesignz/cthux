//! Connecting Linear, and where a workspace's issues come from.

use crate::issues::{clean_key, teams, who};
use crate::registry::Service;
use cthux_proto::*;
use std::sync::Arc;

fn status(who: Result<(String, String), IssueProblem>) -> LinearStatus {
    match who {
        Ok((name, organisation)) => LinearStatus::Connected { name, organisation },
        Err(IssueProblem::SignedOut) => LinearStatus::NotConnected,
        Err(IssueProblem::KeyRefused) => LinearStatus::KeyRefused,
        Err(IssueProblem::KeyDenied) => LinearStatus::KeyDenied,
        Err(_) => LinearStatus::Failed,
    }
}

impl Service {
    /// Keeps `key` if Linear accepts it. Err: it can't be kept.
    pub(crate) async fn connect_linear(&self, key: &Secret) -> Result<LinearStatus, String> {
        let Some(key) = clean_key(key.expose()) else { return Ok(LinearStatus::KeyRefused) };
        let access = &self.work.access;
        let status = status(who(access, Some(&key)).await);
        if matches!(status, LinearStatus::Connected { .. }) {
            access.keys.put(key).await?;
        }
        Ok(status)
    }

    pub(crate) async fn linear_status(&self) -> LinearStatus {
        status(who(&self.work.access, None).await)
    }

    pub(crate) async fn disconnect_linear(&self) -> Result<(), String> {
        self.work.access.keys.remove().await
    }

    pub(crate) async fn linear_teams(&self) -> Result<Vec<LinearTeam>, IssueProblem> {
        teams(&self.work.access).await
    }

    /// False if there is no such workspace. The issues of its sessions are
    /// forgotten: an open one that can't be read any more would block every
    /// new one.
    pub(crate) fn set_issue_source(self: &Arc<Self>, workspace: &str, source: IssueSource) -> bool {
        let actions = self.with(|reg| {
            let w = reg.workspaces.iter_mut().find(|w| w.id == workspace)?;
            if w.issues == source {
                return Some(vec![]);
            }
            w.issues = source;
            let changed = w.clone();
            let actions = self.forget_issues(reg, workspace);
            self.persist(reg);
            let _ = self.events.send(Event::WorkspaceUpdated { workspace: changed });
            Some(actions)
        });
        let known = actions.is_some();
        self.carry_out(actions.unwrap_or_default());
        known
    }
}
