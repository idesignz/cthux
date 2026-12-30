//! What Linear's answers say.

use super::ask::failed;
use crate::agent::text::clean_text;
use crate::issues::{IssueDetails, IssueInfo, IssueProblem, IssueRef, LinearTeam};
use cthux_proto::SubIssues;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// As many as GitHub's list has.
pub(super) const MOST: usize = 500;
const FIELDS: &str = "identifier title url updatedAt assignee{isMe} parent{identifier} state{type name}";
const PAGE: &str = "pageInfo{hasNextPage endCursor}";
const OPEN: &str = "state:{type:{nin:[\"completed\",\"canceled\",\"duplicate\"]}}";

/// The user's own, and the first page of all. No `children` in a list: Linear
/// counts them for each issue, and refuses the query or, over time, the key.
pub(super) fn first_query() -> String {
    format!(
        "query Issues($team:ID!){{teams(first:1,filter:{{id:{{eq:$team}}}}){{nodes{{id}}}} \
         own:issues(first:250,orderBy:updatedAt,filter:{{team:{{id:{{eq:$team}}}},{OPEN},assignee:{{isMe:{{eq:true}}}}}}){{nodes{{{FIELDS}}} {PAGE}}} \
         all:issues(first:250,orderBy:updatedAt,filter:{{team:{{id:{{eq:$team}}}},{OPEN}}}){{nodes{{{FIELDS}}} {PAGE}}}}}"
    )
}

pub(super) fn next_query() -> String {
    format!("query More($team:ID!,$after:String){{all:issues(first:250,after:$after,orderBy:updatedAt,filter:{{team:{{id:{{eq:$team}}}},{OPEN}}}){{nodes{{{FIELDS}}} {PAGE}}}}}")
}

/// The sub-issues, open or not, of the team's open issues.
pub(super) fn subs_query() -> String {
    format!("query Subs($team:ID!,$after:String){{issues(first:250,after:$after,filter:{{parent:{{team:{{id:{{eq:$team}}}},{OPEN}}}}}){{nodes{{state{{type}} parent{{identifier}}}} {PAGE}}}}}")
}

/// By number, not `issue(id:)`, whose error for a missing one isn't documented.
pub(super) fn issue_query() -> String {
    format!(
        "query Issue($team:ID!,$number:Float!){{issues(first:1,includeArchived:true,filter:{{team:{{id:{{eq:$team}}}},number:{{eq:$number}}}})\
         {{nodes{{{FIELDS} description archivedAt children(first:250){{nodes{{state{{type}}}}}}}}}}}}"
    )
}

/// The nodes of a page, and where the next one begins if there is one.
pub(super) fn page<'a>(data: &'a Value, name: &str) -> Result<(&'a Vec<Value>, Option<String>), IssueProblem> {
    let page = &data[name];
    let nodes = page["nodes"].as_array().ok_or_else(|| failed("no list in the answer"))?;
    let more = page.pointer("/pageInfo/hasNextPage").and_then(Value::as_bool) == Some(true);
    let cursor = page.pointer("/pageInfo/endCursor").and_then(Value::as_str).filter(|_| more);
    Ok((nodes, cursor.map(str::to_owned)))
}

/// The user's own and the newest others, newest change first; `more`: there
/// are more than those read. True: some are left out.
pub(super) fn merge(own: Vec<IssueInfo>, all: Vec<IssueInfo>, more: bool) -> (Vec<IssueInfo>, bool) {
    let mut seen = HashSet::new();
    let mut issues: Vec<IssueInfo> = own.into_iter().chain(all).filter(|i| seen.insert(i.key.clone())).collect();
    let more = more || issues.len() > MOST;
    issues.truncate(MOST);
    issues.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    (issues, more)
}

/// Counts the sub-issues of each issue by its key.
#[derive(Default)]
pub(super) struct Subs(HashMap<String, SubIssues>);

impl Subs {
    pub fn add(&mut self, nodes: &[Value]) {
        for n in nodes {
            if let Some(parent) = parent(n) {
                let subs = self.0.entry(parent).or_insert(SubIssues { done: 0, total: 0 });
                subs.total += 1;
                subs.done += u32::from(!is_open(n));
            }
        }
    }

    pub fn put_into(&self, issues: &mut [IssueInfo]) {
        for i in issues {
            i.subs = self.0.get(&i.key).cloned();
        }
    }
}

pub(super) fn info(n: &Value) -> Option<IssueInfo> {
    Some(IssueInfo {
        key: key(n)?,
        title: title(n),
        url: n["url"].as_str()?.to_owned(),
        parent: parent(n),
        subs: None,
        updated_at: n["updatedAt"].as_str().unwrap_or_default().to_owned(),
        mine: n.pointer("/assignee/isMe").and_then(Value::as_bool) == Some(true),
        status: n.pointer("/state/name").and_then(Value::as_str).map(line).filter(|s| !s.is_empty()),
    })
}

pub(super) fn details(n: &Value) -> Result<IssueDetails, IssueProblem> {
    let children = n.pointer("/children/nodes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let done = children.iter().filter(|c| !is_open(c)).count() as u32;
    Ok(IssueDetails {
        issue: IssueRef {
            key: key(n).ok_or_else(|| failed("no key"))?,
            title: title(n),
            url: n["url"].as_str().unwrap_or_default().to_owned(),
            open: is_open(n) && n["archivedAt"].is_null(),
            subs: (!children.is_empty()).then_some(SubIssues { done, total: children.len() as u32 }),
        },
        body: clean_text(n["description"].as_str().unwrap_or_default()),
        parent: parent(n),
    })
}

pub(super) fn team(n: &Value) -> Option<LinearTeam> {
    Some(LinearTeam { id: n["id"].as_str()?.to_owned(), key: n["key"].as_str()?.to_owned(), name: line(n["name"].as_str()?) })
}

/// As one line without anything that isn't text.
pub(super) fn line(s: &str) -> String {
    clean_text(s).replace('\n', " ").trim().to_owned()
}

fn title(n: &Value) -> String {
    line(n["title"].as_str().unwrap_or_default())
}

fn key(n: &Value) -> Option<String> {
    n["identifier"].as_str().map(str::to_owned)
}

fn parent(n: &Value) -> Option<String> {
    n.pointer("/parent/identifier").and_then(Value::as_str).map(str::to_owned)
}

fn is_open(n: &Value) -> bool {
    !matches!(n.pointer("/state/type").and_then(Value::as_str), Some("completed" | "canceled" | "duplicate"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(n: usize, day: usize, more: Value) -> Value {
        let mut v = json!({
            "identifier": format!("SHOP-{n}"), "title": "A\u{1b}[1m title\n", "url": "u", "updatedAt": format!("2026-01-{day:05}"),
            "assignee": null, "parent": null, "state": { "type": "backlog" },
        });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    }

    #[test]
    fn own_issues_are_marked_and_never_missing() {
        let mine = node(9000, 0, json!({ "assignee": { "isMe": true } }));
        let own = vec![info(&mine).unwrap()];
        let all: Vec<IssueInfo> = (1..=600).map(|n| info(&node(n, 1000 - n, json!({ "assignee": { "isMe": false } }))).unwrap()).collect();
        let (issues, more) = merge(own.clone(), all[..3].to_vec(), false);
        assert_eq!(issues.iter().map(|i| (i.key.as_str(), i.mine)).collect::<Vec<_>>(), [("SHOP-1", false), ("SHOP-2", false), ("SHOP-3", false), ("SHOP-9000", true)]);
        assert!(!more);
        let (issues, more) = merge(own.clone(), all, false);
        assert_eq!((issues.len(), issues.last().unwrap().key.as_str(), more), (MOST, "SHOP-9000", true));
        assert_eq!(merge(own.clone(), own, false).0.len(), 1, "each once");
    }

    #[test]
    fn titles_are_one_clean_line() {
        assert_eq!(info(&node(1, 1, json!({}))).unwrap().title, "A title");
    }

    #[test]
    fn the_status_has_the_teams_name_for_it() {
        let status = |state: Value| info(&node(1, 1, json!({ "state": state }))).unwrap().status;
        assert_eq!(status(json!({ "type": "started", "name": "In\u{1b}[1m Review\n" })).as_deref(), Some("In Review"));
        assert_eq!(status(json!({ "type": "started", "name": " " })), None);
        assert_eq!(status(json!({ "type": "started" })), None);
        for q in [first_query(), next_query()] {
            assert!(q.contains("state{type name}"), "{q}");
        }
    }

    #[test]
    fn sub_issues_are_counted() {
        let sub = |state: &str| json!({ "state": { "type": state }, "parent": { "identifier": "SHOP-1" } });
        let mut subs = Subs::default();
        subs.add(&[sub("completed"), sub("started")]);
        subs.add(&[sub("canceled")]);
        let mut issues = [info(&node(1, 1, json!({}))).unwrap(), info(&node(2, 1, json!({}))).unwrap()];
        subs.put_into(&mut issues);
        assert_eq!((issues[0].subs.clone(), issues[1].subs.clone()), (Some(SubIssues { done: 2, total: 3 }), None));
    }

    #[test]
    fn one_issue_is_read_in_full() {
        let children = json!({ "nodes": [{ "state": { "type": "completed" } }, { "state": { "type": "triage" } }] });
        let more = json!({ "description": "Do it.", "archivedAt": null, "children": children, "parent": { "identifier": "SHOP-1" } });
        let d = details(&node(2, 1, more)).unwrap();
        assert_eq!((d.issue.key.as_str(), d.issue.open, d.body.as_str(), d.parent.as_deref()), ("SHOP-2", true, "Do it.", Some("SHOP-1")));
        assert_eq!(d.issue.subs, Some(SubIssues { done: 1, total: 2 }));
        for closed in [json!({ "state": { "type": "duplicate" } }), json!({ "archivedAt": "2026-01-01" })] {
            assert!(!details(&node(2, 1, closed)).unwrap().issue.open);
        }
    }

    #[test]
    fn an_error_is_no_empty_list() {
        assert_eq!(page(&json!({ "all": null }), "all"), Err(IssueProblem::Failed));
        assert_eq!(page(&json!({ "all": { "nodes": [], "pageInfo": { "hasNextPage": true, "endCursor": "c" } } }), "all"), Ok((&vec![], Some("c".into()))));
    }

    #[test]
    fn no_list_query_asks_for_children() {
        for q in [first_query(), next_query(), subs_query()] {
            assert!(!q.contains("children"), "{q}");
            assert_eq!(q.matches('{').count(), q.matches('}').count(), "{q}");
        }
        assert_eq!(issue_query().matches('{').count(), issue_query().matches('}').count());
    }
}
