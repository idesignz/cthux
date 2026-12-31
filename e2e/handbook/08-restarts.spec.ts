import { capture } from "../support/capture.ts";
import { panelOf } from "../support/orchestrators.ts";
import { expect, test, type ClaudePlayer, type Cthux } from "../support/test.ts";
import { download, holdDownload, known, restarted } from "../support/update.ts";

type Claudes = (name: string) => ClaudePlayer;

const create = async (cthux: Cthux, name: string, agent: "claude" | "shell", more: object = {}) =>
  (await cthux.invoke<{ id: string }>("create_session", { name, agent, cwd: "~", ...more })).id;

const question = (cthux: Cthux) => cthux.page.getByRole("dialog");

/** `lead`, idle after a first answer, and made an orchestrator since. */
async function toRestart(cthux: Cthux, claude: Claudes) {
  await create(cthux, "lead", "claude");
  await claude("lead").works("Plan the website");
  await claude("lead").stops("Planned.");
  await expect(cthux.row("lead", "idle")).toBeVisible();
  await cthux.card("lead").getByRole("button", { name: "Orchestrator" }).click();
  await cthux.page.getByRole("form", { name: "Orchestrator" }).getByRole("button", { name: "Make orchestrator" }).click();
  const line = cthux.card("lead").getByRole("button", { name: "Restart to become orchestrator" });
  await expect(line).toBeVisible();
  return line;
}

const badge = (cthux: Cthux) => cthux.page.getByRole("button", { name: "Update 0.2.0" });
const asks = "Update cthux to 0.2.0? You have 0.1.0.";

/** 0.2.0 is known, and the badge was clicked. */
async function asked(cthux: Cthux) {
  await known(cthux);
  await badge(cthux).click();
  await expect(question(cthux)).toContainText(asks);
}

const choose = (cthux: Cthux, name: string) => question(cthux).getByRole("button", { name, exact: true }).click();

test("a badge says there is a new version [update.badge, update.quiet]", async ({ cthux }) => {
  const settings = cthux.page.getByRole("button", { name: "Settings", exact: true });
  await expect(settings).toBeVisible();
  await expect(badge(cthux)).toHaveCount(0);
  const current = cthux.page.getByRole("button", { name: "Version 0.1.0" });
  await expect(current).toBeVisible();
  await known(cthux);
  await expect(badge(cthux)).toBeVisible();
  await expect(current).toHaveCount(0);
  await expect(question(cthux)).toHaveCount(0);
  const menu = (await cthux.page.locator("aside.sidebar").boundingBox())!;
  const beside = (await settings.boundingBox())!;
  let at = (await badge(cthux).boundingBox())!;
  expect(at.x).toBeGreaterThan(beside.x + beside.width);
  expect(at.x + at.width).toBeLessThanOrEqual(menu.x + menu.width);
  expect(at.y + at.height).toBeGreaterThan(menu.y + menu.height - 40);

  await cthux.page.keyboard.press("Meta+b");
  await expect(cthux.page.locator("aside.sidebar")).toBeHidden();
  await expect(badge(cthux)).toBeVisible();
  at = (await badge(cthux).boundingBox())!;
  expect(at.x).toBeLessThan(20);
  expect(at.y + at.height).toBeGreaterThan(cthux.page.viewportSize()!.height - 30);
});

test("the question, and Later [update.ask, update.later]", async ({ cthux }) => {
  await asked(cthux);
  await expect(question(cthux)).toContainText("cthux closes and opens again. Your sessions keep running.");
  await expect(question(cthux)).toContainText("What's new");
  await expect(question(cthux).getByRole("listitem")).toHaveText([
    "Each card shows the branch its session is on",
    "The left menu has a search for session names",
    "A link in a terminal opens with one click",
  ]);
  await capture(question(cthux), "update-question");
  await choose(cthux, "Later");
  await expect(question(cthux)).toHaveCount(0);
  await expect(badge(cthux)).toBeVisible();
  await badge(cthux).click();
  await expect(question(cthux)).toContainText(asks);
  await cthux.page.keyboard.press("Escape");
  await expect(question(cthux)).toHaveCount(0);
  await expect(badge(cthux)).toBeVisible();
  expect(await restarted(cthux)).toBe(false);
});

test("an update goes by itself [update.install, update.installing]", async ({ cthux }) => {
  await asked(cthux);
  await choose(cthux, "Update");
  await expect(question(cthux).getByRole("status")).toHaveText("Loading… 40%");
  expect(await restarted(cthux)).toBe(false);
  await download(cthux, "go");
  await expect(question(cthux).getByRole("status")).toHaveText("Installing…");
  await expect.poll(() => restarted(cthux)).toBe(true);
  // No way out.
  await expect(question(cthux).getByRole("button")).toHaveText(["Cancel"]);
  await expect(question(cthux).getByRole("button", { name: "Cancel" })).toHaveAttribute("aria-disabled", "true");
  await cthux.page.keyboard.press("Escape");
  await expect(question(cthux)).toBeVisible();
});

test("Cancel stops the download [update.cancel]", async ({ cthux }) => {
  await asked(cthux);
  await choose(cthux, "Update");
  await expect(question(cthux).getByRole("status")).toHaveText("Loading… 40%");
  // A click right after the load began counts as the rest of a double click on Update.
  await cthux.page.waitForTimeout(500);
  await choose(cthux, "Cancel");
  await expect(question(cthux)).toHaveCount(0);
  await download(cthux, "go");
  // The stand-in looks every 50 ms: a download that still ran would have ended.
  await cthux.page.waitForTimeout(500);
  expect(await restarted(cthux)).toBe(false);
  await badge(cthux).click();
  await expect(question(cthux)).toContainText(asks);
  await expect(question(cthux).getByRole("button")).toHaveText(["Later", "Update"]);
});

test("an unsent answer [update.unsent]", async ({ cthux, claude }) => {
  const lost = "What you wrote in the panel and didn't send is lost.";
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").stops("There are two pages.\n\nKeep the old one?");
  await asked(cthux);
  await expect(question(cthux)).not.toContainText(lost);
  await choose(cthux, "Later");
  await cthux.page.getByRole("button", { name: "Keep the old one?" }).first().click();
  await panelOf(cthux, "fix-login").getByLabel("Answer: Keep the old one?").fill("Remove it");
  await badge(cthux).click();
  await expect(question(cthux)).toContainText(lost);
});

test("an update that fails [update.failed]", async ({ cthux }) => {
  await create(cthux, "build", "shell");
  await asked(cthux);
  await choose(cthux, "Update");
  await download(cthux, "fail");
  await expect(question(cthux)).toContainText("The download broke off.");
  await expect(question(cthux).getByRole("button")).toHaveText(["Close", "Try again"]);
  await holdDownload(cthux);
  await choose(cthux, "Try again");
  await expect(question(cthux).getByRole("status")).toHaveText("Loading… 40%");
  await download(cthux, "fail");
  await choose(cthux, "Close");
  await expect(question(cthux)).toHaveCount(0);
  expect(await restarted(cthux)).toBe(false);
  // The version at hand goes on.
  await cthux.row("build").click();
  await cthux.typeInTerminal("echo still > ~/result\n");
  await expect.poll(() => cthux.read("result")).toBe("still\n");
});

test("a restart in place [restart.line, restart.ask, restart.in-place]", async ({ cthux, claude }) => {
  const line = await toRestart(cthux, claude);
  await line.click();
  await expect(question(cthux)).toContainText("Restart lead? Its conversation goes on. Commands it runs in the background end.");
  await capture(question(cthux), "restart-session");
  expect(await cthux.read("claude-starts")).toBe("lead startup\n");
  await question(cthux).getByRole("button", { name: "Restart" }).click();
  await expect(question(cthux)).toHaveCount(0);
  await expect.poll(() => cthux.read("claude-starts")).toBe("lead startup\nlead resume example-lead\n");
  await expect(line).toHaveCount(0);
  await expect(cthux.card("lead")).toHaveCount(1);
  await expect(cthux.page.locator(".sess")).toHaveCount(1);
  await claude("lead").works("Go on");
  await expect(cthux.page.getByRole("button", { name: "Orchestrator lead working" })).toBeVisible();
});

test("only an idle Claude restarts [restart.idle-only]", async ({ cthux, claude }) => {
  const line = await toRestart(cthux, claude);
  await expect(line).toHaveAttribute("aria-disabled", "false");
  await claude("lead").works("Go on");
  await expect(line).toHaveAttribute("aria-disabled", "true");
  await expect(line).toHaveAttribute("title", /Only while it's idle/);
  // `click` would wait for it to be enabled.
  await line.dispatchEvent("click");
  await expect(question(cthux)).toHaveCount(0);
  await claude("lead").stops("Done.");
  await expect(line).toHaveAttribute("aria-disabled", "false");
  await line.click();
  await expect(question(cthux)).toBeVisible();
});

test("text that wasn't sent [restart.unsent]", async ({ cthux, claude }) => {
  const lost = "The text you typed there and didn't send is lost.";
  const line = await toRestart(cthux, claude);
  await line.click();
  await expect(question(cthux)).toBeVisible();
  await expect(question(cthux)).not.toContainText(lost);
  await question(cthux).getByRole("button", { name: "Cancel" }).click();
  await cthux.card("lead").getByRole("button", { name: "Open terminal" }).click();
  await cthux.typeInTerminal("And the footer");
  await line.click();
  await expect(question(cthux)).toContainText(lost);
});

test("exit ends a shell [end.exit]", async ({ cthux }) => {
  await create(cthux, "build", "shell");
  await create(cthux, "notes", "shell");
  await expect(cthux.row("build", "idle")).toBeVisible();
  await cthux.row("build").click();
  await cthux.typeInTerminal("exit");
  await cthux.page.keyboard.press("Enter");
  await expect(cthux.row("build")).toHaveCount(0);
  await expect(cthux.card("build")).toHaveCount(0);
  await expect(cthux.card("notes")).toBeVisible();
});

test("a session ends with its Claude [end.claude]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await expect(cthux.row("fix-login", "working")).toBeVisible();
  await claude("fix-login").exits();
  await expect(cthux.row("fix-login")).toHaveCount(0);
  await expect(cthux.card("fix-login")).toHaveCount(0);
});

test("a shell is left of a Claude that failed [end.claude-error]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").exits(1);
  await cthux.row("fix-login").click();
  await expect(cthux.page.locator(".xterm-rows")).toContainText("you're in a shell now");
  await expect(cthux.card("fix-login").locator(".node-meta")).toContainText("Shell");
  await cthux.typeInTerminal("echo $CTHUX_NAME > ~/still-here\n");
  await expect.poll(() => cthux.read("still-here")).toBe("fix-login\n");
});

test("the sessions below move up [end.children]", async ({ cthux, claude }) => {
  const lead = await create(cthux, "lead", "claude", { x: 0, y: 0 });
  const login = await create(cthux, "fix-login", "claude", { parent: lead, x: 0, y: 240 });
  const build = await create(cthux, "build", "shell", { parent: login, x: 0, y: 480 });
  const lines = () => cthux.page.locator(".react-flow__edge").evaluateAll((all) => all.map((e) => e.getAttribute("data-id")).sort());
  await expect.poll(lines).toEqual([`${lead}->${login}`, `${login}->${build}`].sort());
  await claude("fix-login").exits();
  await expect(cthux.card("fix-login")).toHaveCount(0);
  await expect.poll(lines).toEqual([`${lead}->${build}`]);
  await claude("lead").exits();
  await expect(cthux.card("lead")).toHaveCount(0);
  await expect.poll(lines).toEqual([]);
  await expect(cthux.card("build")).toBeVisible();
});

/** Website with three sessions: one needs you, one works, one is idle. */
async function website(cthux: Cthux, claude: Claudes) {
  await cthux.folder("website");
  const { id: workspace } = await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~/website" });
  await create(cthux, "fix-login", "claude", { workspace });
  await create(cthux, "write-docs", "claude", { workspace });
  await create(cthux, "build", "shell", { workspace });
  await create(cthux, "notes", "shell");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").asks("Keep the old login page, or remove it?", ["Keep it", "Remove it"]);
  await claude("write-docs").works("Write the docs");
  await expect(cthux.row("fix-login", "needs you")).toBeVisible();
  await expect(cthux.row("write-docs", "working")).toBeVisible();
  await expect(cthux.row("build", "idle")).toBeVisible();
}

const remove = (cthux: Cthux) => cthux.page.getByRole("button", { name: "Remove…" });

test("Home has no Remove [remove.button, remove.home]", async ({ cthux }) => {
  await cthux.invoke("create_workspace", { name: "Website", folder: "~" });
  await cthux.workspace("Home").click();
  await expect(cthux.workspace("Home")).toHaveAttribute("aria-current", "true");
  await expect(remove(cthux)).toHaveCount(0);
  await cthux.workspace("Website").click();
  await expect(cthux.page.locator(".ws-row").filter({ hasText: "Website" }).getByRole("button", { name: "Remove…" })).toBeVisible();
  await expect(remove(cthux)).toHaveCount(1);
});

test("a workspace is removed after a question [remove.ask, remove.cancel, remove.ends]", async ({ cthux, claude }) => {
  await website(cthux, claude);
  await cthux.workspace("Website").click();
  await remove(cthux).click();
  await expect(question(cthux)).toContainText("Remove Website? This ends 3 sessions.");
  await expect(question(cthux)).toContainText("Need you: fix-login");
  await expect(question(cthux)).toContainText("Working: write-docs");
  await capture(question(cthux), "remove-workspace");
  await question(cthux).getByRole("button", { name: "Cancel" }).click();
  await expect(question(cthux)).toHaveCount(0);
  await remove(cthux).click();
  await expect(question(cthux)).toBeVisible();
  await cthux.page.keyboard.press("Escape");
  await expect(question(cthux)).toHaveCount(0);
  await expect(cthux.page.locator(".sess")).toHaveCount(4);

  await remove(cthux).click();
  await question(cthux).getByRole("button", { name: "Remove" }).click();
  await expect(cthux.workspace("Website")).toHaveCount(0);
  await expect(cthux.page.locator(".sess-name")).toHaveText(["notes"]);
  expect((await cthux.invoke<{ name: string }[]>("list_sessions")).map((s) => s.name)).toEqual(["notes"]);
});
