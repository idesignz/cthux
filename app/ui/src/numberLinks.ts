// Turns the numbers of issues, pull requests and merge requests in Claude's text into links.
import type { Link, Nodes, PhrasingContent } from "mdast";

/** `#196`, `owner/repo#196`, `!12`, `group/repo!12`, also the second of `#12/#13`. */
const NUMBER = /(?:(?<![\w/#!&.-])|(?<=[#!]\d+[/-]))(\w[\w-]*(?:\/\w[\w.-]*)+)?([#!])([1-9]\d{0,8})(?!\w)/g;

/** `repo`: the address of the repository that numbers without one are in. */
function addressOf(repo: URL, path: string | undefined, sign: string, number: string): string | null {
  const base = path ? `${repo.origin}/${path}` : repo.href;
  if (!repo.host.includes("github")) return `${base}/-/${sign === "!" ? "merge_requests" : "issues"}/${number}`;
  // GitHub sends the address of an issue on to the pull request with that number.
  return sign === "#" && (!path || path.split("/").length === 2) ? `${base}/issues/${number}` : null;
}

function pieces(text: string, repo: URL): PhrasingContent[] {
  const out: PhrasingContent[] = [];
  let done = 0;
  for (const m of text.matchAll(NUMBER)) {
    const url = addressOf(repo, m[1], m[2]!, m[3]!);
    if (url === null) continue;
    if (m.index > done) out.push({ type: "text", value: text.slice(done, m.index) });
    out.push({ type: "link", url, children: [{ type: "text", value: m[0] }] } satisfies Link);
    done = m.index + m[0].length;
  }
  if (done < text.length) out.push({ type: "text", value: text.slice(done) });
  return out;
}

/** A remark plugin. */
export function numberLinks(repo: string) {
  const url = new URL(repo);
  const walk = (node: Nodes) => {
    if (!("children" in node) || node.type === "link" || node.type === "linkReference") return;
    node.children.forEach(walk);
    const parent = node as { children: Nodes[] };
    parent.children = parent.children.flatMap((c): Nodes[] => (c.type === "text" ? pieces(c.value, url) : [c]));
  };
  return walk;
}
