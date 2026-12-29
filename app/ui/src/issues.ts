import type { Briefs } from "./briefs";
import { hhmm } from "./messages";
import type { IssueInfo, IssueProblem, IssueSource, SessionInfo, WorkspaceInfo } from "./protocol";

const GITHUB: IssueSource = { tracker: "github" };
export const sourceOf = (w: WorkspaceInfo): IssueSource => w.issues ?? GITHUB;
/** Tells two sources apart. */
export const sourceId = (s: IssueSource) => (s.tracker === "linear" ? `linear.${s.team.id}` : "github");

/** One line of the issue list. */
export type IssueRow = {
  issue: IssueInfo;
  /** Shown under its parent. */
  sub: boolean;
  /** A parent: folded or not; null: no sub-issues are listed. */
  folded: boolean | null;
  /** The sessions working on it. */
  sessions: SessionInfo[];
};

/** Of `#12` and of `SHOP-12`. */
const numberOf = (key: string) => key.replace(/^.*[#-]/, "");

/**
 * The rows of the list, which `issues` has newest first: a parent takes the
 * place of the newest among itself and its listed sub-issues, and its
 * sub-issues follow it in list order. A sub-issue whose parent isn't listed
 * stands alone. Parents are folded unless in `open`. A search shows matching
 * sub-issues under their parent, unfolded, and only them; a parent that matches
 * without one keeps its folding. Yours come first, with their parent.
 */
export function issueRows(list: IssueInfo[], open: ReadonlySet<string>, search: string, briefs: Briefs, sessions: SessionInfo[]): IssueRow[] {
  const at = new Map(list.map((issue, i) => [issue.key, i]));
  // The listed ancestor at the top (a sub-issue of a sub-issue joins it).
  const rootOf = (issue: IssueInfo): string | null => {
    const seen = new Set([issue.key]);
    let top: string | null = null;
    for (let p = issue.parent; p && at.has(p); p = list[at.get(p)!]!.parent) {
      // A loop of parents: nobody is under anybody.
      if (seen.has(p)) return null;
      seen.add(p);
      top = p;
    }
    return top;
  };
  const groups = new Map<string, IssueInfo[]>();
  const slot = new Map<string, number>();
  const tops: IssueInfo[] = [];
  list.forEach((issue, i) => {
    const root = rootOf(issue);
    if (root === null) {
      tops.push(issue);
      slot.set(issue.key, Math.min(slot.get(issue.key) ?? i, i));
    } else {
      groups.set(root, [...(groups.get(root) ?? []), issue]);
      slot.set(root, Math.min(slot.get(root) ?? at.get(root)!, i));
    }
  });
  const yours = (top: IssueInfo) => Number(top.mine || (groups.get(top.key) ?? []).some((i) => i.mine));
  tops.sort((a, b) => yours(b) - yours(a) || slot.get(a.key)! - slot.get(b.key)!);

  const term = search.normalize("NFC").trim().replace(/^#/, "").trim().toLowerCase();
  const matches = (i: IssueInfo) => numberOf(i.key).startsWith(term) || i.key.toLowerCase().startsWith(term) || i.title.normalize("NFC").toLowerCase().includes(term);
  const working = (issue: IssueInfo) =>
    sessions.filter((s) => briefs.get(s.id)?.issue?.key === issue.key);
  const row = (issue: IssueInfo, sub: boolean, folded: boolean | null): IssueRow => ({ issue, sub, folded, sessions: working(issue) });

  const rows: IssueRow[] = [];
  for (const top of tops) {
    const subs = groups.get(top.key) ?? [];
    if (term === "") {
      const folded = subs.length === 0 ? null : !open.has(top.key);
      rows.push(row(top, false, folded));
      if (folded === false) rows.push(...subs.map((s) => row(s, true, null)));
      continue;
    }
    // A matching sub-issue shows under its parent, unfolded. A parent that
    // matches by itself keeps its folding.
    const hits = subs.filter(matches);
    if (hits.length > 0) rows.push(row(top, false, false), ...hits.map((s) => row(s, true, null)));
    else if (matches(top)) {
      const folded = subs.length === 0 ? null : !open.has(top.key);
      rows.push(row(top, false, folded));
      if (folded === false) rows.push(...subs.map((s) => row(s, true, null)));
    }
  }
  return rows;
}

/** The line that says why there is no (new) list; `loadedAt`: when the list that is shown was loaded. */
export function problemText(p: IssueProblem, loadedAt: number | null, source: IssueSource = GITHUB): string {
  if (source.tracker === "linear") {
    switch (p) {
      case "signed_out":
        return "Connect Linear in Settings to see issues.";
      case "key_refused":
        return "Linear doesn't accept the key any more. Enter a new one in Settings.";
      case "key_denied":
        return "macOS didn't give cthux the Linear key. Refresh to try again.";
      case "team_gone":
        return "Linear doesn't show this team to you. Choose another one.";
    }
  }
  switch (p) {
    case "no_project":
      return "No GitHub repository in this folder.";
    case "no_tool":
      return "Install the GitHub CLI (gh) to see issues and pull requests.";
    case "signed_out":
      return "Run gh auth login in a terminal, then refresh.";
    default:
      return loadedAt === null ? "Couldn't load issues." : `Couldn't load issues. Showing the list from ${hhmm(loadedAt)}.`;
  }
}
