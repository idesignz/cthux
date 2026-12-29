// What the tests about orchestrators, questions, signoffs and conflicts share.
import { execFile } from "node:child_process";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { expect, type Cthux } from "./test.ts";

const run = promisify(execFile);

interface More {
  workspace?: string;
  parent?: string;
  orchestrator?: boolean;
  answers?: boolean;
  x?: number;
  y?: number;
}

/** Like `cthux.row`, also for an orchestrator, whose ◆ is read as "Orchestrator". */
export const row = (cthux: Cthux, name: string, state = "") =>
  cthux.page.getByRole("navigation", { name: "Workspaces and sessions" }).getByRole("button", { name: new RegExp(`^(Orchestrator )?${name} ${state}`) });

/** A Claude session that has started; its id. `cwd`: a folder below the home folder. */
export async function claudeSession(cthux: Cthux, name: string, more: More = {}, cwd = "~"): Promise<string> {
  const { id } = await cthux.invoke<{ id: string }>("create_session", { name, agent: "claude", cwd, ...more });
  await expect(row(cthux, name, "idle")).toBeVisible();
  return id;
}

/** `lead`, an orchestrator, with the child `fix-login`. */
export async function pair(cthux: Cthux, answers = false) {
  const lead = await claudeSession(cthux, "lead", { orchestrator: true, answers, x: 0, y: 0 });
  const child = await claudeSession(cthux, "fix-login", { parent: lead, x: 0, y: 240 });
  await expect(cthux.card("fix-login").locator(".led-by")).toHaveText("↑ lead");
  return { lead, child };
}

/** Runs the command `cthux` as the Claude in session `id` does; what it prints. */
export async function command(cthux: Cthux, id: string, ...args: string[]): Promise<string> {
  const { stdout } = await run(path.join(cthux.state, "bin/shim/cthux"), args, { env: { PATH: "/usr/bin:/bin", CTHUX_HOME: cthux.state, CTHUX_SESSION_ID: id } });
  return stdout;
}

/** What the Claude in session `id` is told at its start about who decides. */
export const toldText = (cthux: Cthux, id: string) => readFile(path.join(cthux.state, "sessions", id, "authority.txt"), "utf8");

/** What a session's open terminal shows, its wrapped lines in one piece. */
export const terminal = (cthux: Cthux, name: string) => cthux.card(name).locator(".xterm-rows");

/** The panel of a session. */
export const panelOf = (cthux: Cthux, name: string) => cthux.page.getByRole("complementary", { name: `Panel of ${name}` });

export async function git(cthux: Cthux, folder: string, ...args: string[]): Promise<string> {
  const { stdout } = await run("/usr/bin/git", ["-c", "user.name=Example", "-c", "user.email=me@example.com", ...args], {
    cwd: path.join(cthux.home, folder),
    env: { HOME: cthux.home, PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" },
  });
  return stdout;
}

export const PAGE = ["Welcome", "", "one", "two", "three", "four", "five", "", "Goodbye"];

/** Writes `page.txt` in a worktree, with some of its lines changed. */
export const writePage = (cthux: Cthux, folder: string, changed: Record<number, string> = {}) =>
  writeFile(path.join(cthux.home, folder, "page.txt"), PAGE.map((line, i) => changed[i] ?? line).join("\n") + "\n");

/** A repository `~/website` with the worktrees `~/login` and `~/docs`. */
export async function repository(cthux: Cthux) {
  await mkdir(path.join(cthux.home, "website"));
  await git(cthux, "website", "init", "-q", "-b", "main");
  await writePage(cthux, "website");
  await git(cthux, "website", "add", "page.txt");
  await git(cthux, "website", "commit", "-qm", "The page");
  for (const name of ["login", "docs"]) await git(cthux, "website", "worktree", "add", "-q", `../${name}`, "-b", name);
}
