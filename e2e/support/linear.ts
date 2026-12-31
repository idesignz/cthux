// The organisation Example in Linear with its team WEB, as the stand-in for
// Linear (stubs/linear) knows it.
import { mkdir, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import type { Cthux } from "./test.ts";

export const KEY = "lin_api_example";
export const WEB = { id: "team-web", key: "WEB", name: "Website" };
const APP = { id: "team-app", key: "APP", name: "App" };

export interface LinearIssue {
  n: number;
  title: string;
  mine?: boolean;
  status?: string;
  parent?: number;
  /** How many of its sub-issues are done, and how many there are. */
  subs?: [done: number, all: number];
}

export class Linear {
  private readonly cthux: Cthux;
  constructor(cthux: Cthux) {
    this.cthux = cthux;
  }

  /** Linear answers, and the team WEB has these open issues. */
  static async with(cthux: Cthux, issues: LinearIssue[]): Promise<Linear> {
    const linear = new Linear(cthux);
    await linear.answer("Viewer", { viewer: { name: "Robin Example", organization: { name: "Example" } } });
    await linear.answer("Teams", { teams: page([WEB, APP]) });
    const all = issues.map(({ n, title, mine, parent, status = "Todo" }) => ({
      identifier: `WEB-${n}`,
      title,
      url: `https://linear.app/example/issue/WEB-${n}`,
      updatedAt: "2026-01-01T00:00:00.000Z",
      assignee: mine === undefined ? null : { isMe: mine },
      parent: parent === undefined ? null : { identifier: `WEB-${parent}` },
      state: { type: "unstarted", name: status },
    }));
    await linear.answer("Issues", { teams: { nodes: [{ id: WEB.id }] }, own: page(all.filter((i) => i.assignee?.isMe)), all: page(all) });
    const subs = issues.flatMap(({ n, subs: [done, of] = [0, 0] }) =>
      Array.from({ length: of }, (_, i) => ({ state: { type: i < done ? "completed" : "started" }, parent: { identifier: `WEB-${n}` } })),
    );
    const parents = issues.filter((i) => i.subs).map((i) => i.n);
    const open = all.filter((i) => parents.some((n) => i.parent?.identifier === `WEB-${n}`)).map((i) => ({ ...i, description: "", team: { id: WEB.id } }));
    const elsewhere = { ...all[0], identifier: "APP-3", description: "", team: { id: APP.id } };
    await linear.answer("OpenSubs", { subs: page([...open, elsewhere]), below: page([]) });
    await linear.answer("Subs", { issues: page(subs) });
    for (const issue of all) {
      const read = { ...issue, description: "", archivedAt: null, children: { nodes: [] } };
      await linear.answer(`Issue-${issue.identifier.slice(4)}`, { issues: page([read]) });
    }
    return linear;
  }

  /** cthux has the key, and the workspace shows the team's issues. */
  async use(workspace: string) {
    await this.cthux.invoke("connect_linear", { key: KEY });
    await this.cthux.invoke("set_issue_source", { workspace, source: { tracker: "linear", team: WEB } });
  }

  /** As if the key had been deleted in Linear; false: not any more. */
  async refuses(on: boolean) {
    const file = path.join(this.cthux.state, "linear/status");
    if (on) await writeFile(file, "401");
    else await rm(file, { force: true });
  }

  async teamGone() {
    await this.answer("Issues", { teams: { nodes: [] }, own: page([]), all: page([]) });
  }

  private async answer(name: string, data: object) {
    const file = path.join(this.cthux.state, "linear", `${name}.json`);
    await mkdir(path.dirname(file), { recursive: true });
    await writeFile(`${file}.new`, JSON.stringify({ data }));
    await rename(`${file}.new`, file);
  }
}

const page = (nodes: object[]) => ({ nodes, pageInfo: { hasNextPage: false, endCursor: null } });
