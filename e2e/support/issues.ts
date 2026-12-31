// What a test on issues needs: a project on GitHub as the stand-ins `gh` and
// `claude` (stubs/) know it.
import { execFile } from "node:child_process";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { expect, type ClaudePlayer, type Cthux } from "./test.ts";

const REPO = "https://github.com/example/website";

export interface Issue {
  n: number;
  title: string;
  body?: string;
  parent?: number;
  /** How many of its sub-issues are closed, and how many there are. */
  subs?: [closed: number, all: number];
  /** `owner/name`, if it is in another repository. */
  repository?: string;
}

export interface Pull {
  n: number;
  title: string;
  state?: "OPEN" | "MERGED" | "CLOSED";
  draft?: boolean;
}

export const issueUrl = (n: number) => `${REPO}/issues/${n}`;
export const pullUrl = (n: number) => `${REPO}/pull/${n}`;

/** The workspace Website with its folder ~/website, a repository of the project. */
export class Project {
  private readonly cthux: Cthux;
  readonly workspace: string;
  readonly folder: string;

  private constructor(cthux: Cthux, workspace: string, folder: string) {
    this.cthux = cthux;
    this.workspace = workspace;
    this.folder = folder;
  }

  /** Also shows the workspace, once GitHub has these issues. */
  static async open(cthux: Cthux, issues: Issue[]): Promise<Project> {
    const folder = await cthux.folder("website");
    // Not the user's own settings of git.
    const git = (...args: string[]) => promisify(execFile)("/usr/bin/git", ["-C", folder, ...args], { env: { HOME: cthux.home, GIT_CONFIG_NOSYSTEM: "1" } });
    await git("init", "-q");
    await git("symbolic-ref", "HEAD", "refs/heads/main");
    await git("remote", "add", "origin", `${REPO}.git`);
    const { id } = await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~/website" });
    const project = new Project(cthux, id, folder);
    await project.put("play/listen", "");
    await project.issues(issues);
    await cthux.workspace("Website").click();
    await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
    return project;
  }

  /** As if the folder was on this branch. */
  async branch(name: string) {
    await writeFile(path.join(this.folder, ".git/HEAD"), `ref: refs/heads/${name}\n`);
  }

  /** The open issues on GitHub from now on. */
  async issues(issues: Issue[]) {
    const node = ({ n, title, body = "", parent, subs = [0, 0], repository = "example/website" }: Issue) => ({
      number: n,
      title,
      url: issueUrl(n),
      state: "OPEN",
      body,
      updatedAt: "2026-01-01T00:00:00Z",
      parent: parent === undefined ? null : { number: parent },
      subIssuesSummary: { completed: subs[0], total: subs[1] },
      repository: { nameWithOwner: repository },
    });
    for (const { n } of issues.filter((i) => i.subs)) {
      await this.answer(`subs-${n}`, { issue: { repository: { nameWithOwner: "example/website" }, subIssues: { nodes: issues.filter((i) => i.parent === n).map(node) } } });
    }
    for (const issue of issues) await this.answer(String(issue.n), { issue: node(issue) });
    await this.answer("list", { issues: { pageInfo: { hasNextPage: false, endCursor: null }, nodes: issues.filter((i) => !i.repository).map(node) } });
  }

  /** The pull requests on GitHub from now on; `ofBranch`: the one of the branch that is asked for. */
  async pulls(pulls: Pull[], ofBranch?: Pull) {
    const node = ({ n, title, state = "OPEN", draft = false }: Pull) => ({ number: n, title, url: pullUrl(n), state, isDraft: draft, isCrossRepository: false });
    await this.answer("pulls", {
      defaultBranchRef: { name: "main" },
      b0: { nodes: ofBranch ? [node(ofBranch)] : [] },
      ...Object.fromEntries(pulls.map((p) => [`p${p.n}`, node(p)])),
    });
  }

  /** `gh` fails with this code; null: not any more. */
  async ghFails(code: number | null) {
    if (code === null) await rm(path.join(this.cthux.state, "gh/exit"));
    else await this.put("gh/exit", String(code));
  }

  /** `gh` can't read this issue any more. */
  async unreadable(n: number) {
    await rm(path.join(this.cthux.state, `gh/${n}.json`));
  }

  /** What Claude answers when cthux has it write a brief; `title`: only for this issue. */
  async written(part: "about" | "done", answer: object, title?: string) {
    await this.put(`brief/${title === undefined ? part : `${part}-${title}`}.json`, JSON.stringify({ structured_output: answer }));
  }

  async session(name: string, more: object = {}): Promise<string> {
    const { id } = await this.cthux.invoke<{ id: string }>("create_session", { name, agent: "claude", cwd: "~/website", workspace: this.workspace, ...more });
    await expect(this.cthux.row(name, "idle")).toBeVisible();
    return id;
  }

  /** The lines that were typed into Claude and sent. */
  typed = (session: string) => this.played(session, "typed");
  /** What Claude was started with. */
  prompt = (session: string) => this.played(session, "prompt");

  /** Claude gets `text`, typed by cthux, and starts. */
  async takes(session: string, claude: ClaudePlayer, text: string) {
    await expect.poll(() => this.typed(session)).toBe(`${text}\n`);
    await claude.works(text);
  }

  private played(session: string, what: string) {
    return readFile(path.join(this.cthux.state, "play", session, what), "utf8").catch(() => "");
  }

  private answer(name: string, repository: object) {
    return this.put(`gh/${name}.json`, JSON.stringify({ data: { repository } }));
  }

  /** In place at once: who reads it gets the old or the new one. */
  private async put(name: string, content: string) {
    const file = path.join(this.cthux.state, name);
    await mkdir(path.dirname(file), { recursive: true });
    await writeFile(`${file}.new`, content);
    await rename(`${file}.new`, file);
  }
}

/** The times in a brief are the service's, and differ in each run. */
export async function fixTimes(cthux: Cthux) {
  await cthux.page.locator(".brief-panel").evaluate((panel) => {
    const texts = document.createTreeWalker(panel, NodeFilter.SHOW_TEXT);
    while (texts.nextNode()) texts.currentNode.nodeValue = texts.currentNode.nodeValue!.replace(/\b\d\d:\d\d\b/, "14:03");
  });
}
