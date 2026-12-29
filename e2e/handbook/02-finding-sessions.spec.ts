import { capture } from "../support/capture.ts";
import { panelOf } from "../support/orchestrators.ts";
import { expect, test, type ClaudePlayer, type Cthux } from "../support/test.ts";

type Claudes = (name: string) => ClaudePlayer;

const QUESTION = "Keep the old login page, or remove it?";
const AMBER = "rgb(255, 179, 71)";
const CHOICES = ["Keep it", "Remove it"];

const create = async (cthux: Cthux, name: string, agent: "claude" | "shell", more: object = {}) =>
  (await cthux.invoke<{ id: string }>("create_session", { name, agent, cwd: "~", ...more })).id;

const website = async (cthux: Cthux) => {
  await cthux.folder("website");
  return (await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~/website" })).id;
};

/** Two workspaces. In Website, `lead` has two children: one works, one asks. */
async function scene(cthux: Cthux, claude: Claudes) {
  const workspace = await website(cthux);
  const lead = await create(cthux, "lead", "claude", { workspace, x: 0, y: 0 });
  await create(cthux, "fix-login", "claude", { workspace, parent: lead, x: -130, y: 240 });
  await create(cthux, "write-docs", "claude", { workspace, parent: lead, x: 130, y: 240 });
  await create(cthux, "notes", "shell", { x: 0, y: 0 });
  await claude("lead").says("Claude waits for the two sessions below it.");
  await claude("write-docs").works("Write the docs");
  await claude("write-docs").says("Claude is writing the docs.");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").says("Claude is working on the login.");
  await claude("fix-login").asks(QUESTION, CHOICES);
  await claude("fix-login").says(`Claude asks: ${QUESTION}`);
  await expect(cthux.row("lead", "idle")).toBeVisible();
  await expect(cthux.row("write-docs", "working")).toBeVisible();
  await expect(cthux.row("fix-login", "needs you")).toBeVisible();
  await expect(cthux.row("notes", "idle")).toBeVisible();
}

let typed = 0;

/** What is typed now ends up in this session: its shell says its own name. */
async function typesInto(cthux: Cthux, name: string) {
  // A file of its own each time, or an earlier one could answer.
  const file = `typed-${++typed}`;
  await cthux.typeInTerminal(`echo $CTHUX_NAME > ~/${file}\n`);
  await expect.poll(() => cthux.read(file)).toBe(`${name}\n`);
}

const shown = (cthux: Cthux, workspace: string) => expect(cthux.workspace(workspace)).toHaveAttribute("aria-current", "true");
const waiting = (cthux: Cthux) => cthux.page.getByRole("region", { name: "Waiting for you" });

test("all sessions in one list, children below their parent [sessions.list]", async ({ cthux, claude }) => {
  await scene(cthux, claude);
  await cthux.page.keyboard.press("Meta+2");
  await shown(cthux, "Website");
  const list = cthux.page.getByRole("navigation", { name: "Workspaces and sessions" });
  await expect(list.locator(".ws-name, .sess-name")).toHaveText(["Home", "notes", "Website", "lead", "fix-login", "write-docs"]);
  await expect(cthux.page.getByRole("button", { name: "Sessions", exact: true })).toHaveText("Sessions");
  const left = async (name: string) => (await cthux.row(name).locator(".eye").boundingBox())!.x;
  expect(await left("lead")).toBe(await left("notes"));
  expect(await left("fix-login")).toBeGreaterThan((await left("lead")) + 5);
  expect(await left("write-docs")).toBe(await left("fix-login"));
  await expect(cthux.page.getByText("No GitHub repository in this folder.")).toBeVisible();
  await capture(cthux.page, "session-list");
});

test("a session says what it does [sessions.working, sessions.needs-you, sessions.idle]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await expect(cthux.row("fix-login", "working")).toBeVisible();
  await claude("fix-login").asks(QUESTION, CHOICES);
  await expect(cthux.row("fix-login", "needs you")).toBeVisible();
  await claude("fix-login").works("Keep it");
  await claude("fix-login").stops("Done.");
  await expect(cthux.row("fix-login", "idle")).toBeVisible();
  await create(cthux, "build", "shell");
  await expect(cthux.row("build", "idle")).toBeVisible();
  await cthux.row("build").click();
  await cthux.typeInTerminal("sleep 100\n");
  await expect(cthux.row("build", "working")).toBeVisible();
  await cthux.page.keyboard.press("Control+c");
  await expect(cthux.row("build", "idle")).toBeVisible();
});

test("a shell is marked while no Claude runs in it [sessions.shell, sessions.shell-changes]", async ({ cthux }) => {
  await create(cthux, "fix-login", "claude");
  await create(cthux, "build", "shell");
  const mark = (name: string) => cthux.row(name).getByText(">_", { exact: true });
  await expect(cthux.row("build", "idle")).toBeVisible();
  await expect(mark("build")).toBeVisible();
  await expect(cthux.row("fix-login", "idle")).toBeVisible();
  await expect(mark("fix-login")).toHaveCount(0);
  await cthux.row("build").click();
  await cthux.typeInTerminal("claude\n");
  await expect(mark("build")).toHaveCount(0);
  // Still starting, the stand-in can miss Control+C.
  await expect(cthux.row("build", "idle")).toBeVisible();
  await cthux.page.keyboard.press("Control+c");
  await expect(mark("build")).toBeVisible();
});

test("the canvas says it, too [canvas.states]", async ({ cthux, claude }) => {
  await scene(cthux, claude);
  await cthux.page.keyboard.press("Meta+2");
  for (const [name, state] of [["lead", "idle"], ["fix-login", "needs you"], ["write-docs", "working"]] as const) {
    await expect(cthux.card(name)).toBeInViewport({ ratio: 1 });
    await expect(cthux.card(name).locator(".node-meta")).toHaveText(`Claude · ${state}`);
  }
});

test("a click opens the terminal [sessions.jump]", async ({ cthux }) => {
  await create(cthux, "one", "shell");
  await create(cthux, "two", "shell");
  await cthux.row("one").click();
  await typesInto(cthux, "one");
  await cthux.row("two").click();
  await expect(cthux.row("two")).toHaveAttribute("aria-current", "true");
  await typesInto(cthux, "two");
});

test("a click goes to another workspace [sessions.jump-workspace]", async ({ cthux }) => {
  await create(cthux, "build", "shell", { workspace: await website(cthux) });
  await shown(cthux, "Home");
  await cthux.row("build").click();
  await shown(cthux, "Website");
  await typesInto(cthux, "build");
});

test("a folded workspace [sessions.fold, sessions.badge, sessions.badge-folded]", async ({ cthux, claude }) => {
  await scene(cthux, claude);
  const badge = cthux.workspace("Website").locator(".ws-badge");
  await expect(badge).toHaveText("1");
  await claude("write-docs").asks("In English, or in German, too?", ["English", "Both"]);
  await expect(badge).toHaveText("2");
  await claude("write-docs").works("Both");
  await expect(badge).toHaveText("1");
  await expect(badge).toHaveCSS("background-color", AMBER);
  await expect(cthux.workspace("Home").locator(".ws-badge")).toHaveCount(0);
  await cthux.page.getByRole("button", { name: "Sessions of Website" }).click();
  await expect(cthux.row("lead")).toHaveCount(0);
  await expect(cthux.row("notes")).toBeVisible();
  await expect(badge).toHaveText("1");
  await cthux.reload();
  await expect(cthux.row("notes")).toBeVisible();
  await expect(cthux.row("lead")).toHaveCount(0);
  await expect(badge).toHaveText("1");
});

test("open questions in one place [waiting.list]", async ({ cthux, claude }) => {
  await scene(cthux, claude);
  await expect(waiting(cthux).locator(".wait-groups > li")).toHaveCount(1);
  await expect(waiting(cthux).locator(".wait-name")).toHaveText("fix-login");
  await expect(waiting(cthux).locator(".wait-text")).toHaveText(QUESTION);
  await capture(waiting(cthux), "waiting-for-you");
  await claude("write-docs").asks("In English, or in German, too?", ["English", "Both"]);
  const groups = waiting(cthux).locator(".wait-groups > li");
  await expect(groups).toHaveCount(2);
  await expect(groups.nth(0)).toContainText(new RegExp(`^fix-login.*${QUESTION.replace("?", "\\?")}`));
  await expect(groups.nth(1)).toContainText(/^write-docs.*In English, or in German, too\?/);
});

test("a question opens its panel [waiting.opens-panel, waiting.answer]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").stops("There are two pages.\n\nKeep the old one?");
  await waiting(cthux).getByRole("button", { name: "Keep the old one?" }).first().click();
  const panel = panelOf(cthux, "fix-login");
  await expect(panel).toContainText("There are two pages.");
  await expect(cthux.card("fix-login").locator(".term-host")).toHaveCount(0);
  await panel.getByLabel("Answer: Keep the old one?").fill("Remove it");
  await panel.getByRole("button", { name: "Send" }).click();
  await expect(waiting(cthux)).toContainText("Nothing is waiting for you");
  await cthux.row("fix-login").click();
  await expect(cthux.card("fix-login").locator(".xterm-rows")).toContainText("Remove it");
});

test("a dialog is answered in the panel [waiting.dialog, waiting.mark]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").asks(QUESTION, CHOICES);
  await cthux.card("fix-login").getByRole("button", { name: "needs you" }).click();
  const panel = panelOf(cthux, "fix-login");
  await expect(panel).toContainText(QUESTION);
  await panel.getByRole("radio", { name: CHOICES[0] }).check();
  await expect(panel.getByRole("button", { name: "Send" })).toHaveAttribute("aria-disabled", "false");
  await panel.getByRole("button", { name: "Send" }).click();
  expect(await claude("fix-login").decided()).toMatchObject({ behavior: "allow", updatedInput: { answers: { [QUESTION]: CHOICES[0] } } });
});

test("from one question to the next [waiting.next]", async ({ cthux, claude }) => {
  for (const name of ["fix-login", "write-docs"]) {
    await create(cthux, name, "claude");
    await claude(name).works("Go");
    await claude(name).asks(QUESTION, CHOICES);
    await expect(cthux.row(name, "needs you")).toBeVisible();
  }
  await waiting(cthux).getByRole("button", { name: "Next" }).click();
  await expect(panelOf(cthux, "fix-login")).toBeVisible();
  await cthux.page.keyboard.press("Meta+j");
  await expect(panelOf(cthux, "write-docs")).toBeVisible();
  await expect(panelOf(cthux, "fix-login")).toHaveCount(0);
});

test("a notification while you are elsewhere [waiting.notice]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", "claude");
  await claude("fix-login").works("Fix the login");
  await expect(cthux.row("fix-login", "working")).toBeVisible();
  await claude("fix-login").asks(QUESTION, CHOICES);
  await expect(cthux.row("fix-login", "needs you")).toBeVisible();
  await claude("fix-login").works("Keep it");
  await expect(cthux.row("fix-login", "working")).toBeVisible();
  // In front, it stayed quiet.
  expect(cthux.recorded().notices).toEqual([]);
  await cthux.focused(false);
  await claude("fix-login").asks("And the old password page?", CHOICES);
  await expect.poll(() => cthux.recorded().notices).toEqual([{ title: "fix-login needs you", body: "And the old password page?" }]);
});

test("one session full-size [fullsize.toggle]", async ({ cthux, claude }) => {
  await scene(cthux, claude);
  await cthux.row("fix-login").click();
  await expect(cthux.row("fix-login")).toHaveAttribute("aria-current", "true");
  await cthux.page.keyboard.press("Meta+Enter");
  const full = cthux.page.getByRole("region", { name: "fix-login, full size" });
  await expect(full).toBeVisible();
  await expect(full.locator(".xterm-rows")).toContainText("Claude asks");
  await expect(cthux.page.getByText("No GitHub repository in this folder.")).toBeVisible();
  await capture(cthux.page, "full-size");
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(full).toHaveCount(0);
  await expect(cthux.card("fix-login")).toBeVisible();
});

test("another session full-size [fullsize.jump]", async ({ cthux }) => {
  await create(cthux, "one", "shell");
  await create(cthux, "two", "shell");
  await cthux.row("one").click();
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(cthux.page.getByRole("region", { name: "one, full size" })).toBeVisible();
  await cthux.row("two").click();
  await expect(cthux.page.getByRole("region", { name: "two, full size" })).toBeVisible();
  await expect(cthux.page.getByRole("region", { name: "one, full size" })).toHaveCount(0);
  await typesInto(cthux, "two");
});

test("⌘B hides the left menu [sidebar.hide]", async ({ cthux }) => {
  await create(cthux, "build", "shell");
  const menu = cthux.page.locator("aside.sidebar");
  const canvas = cthux.page.locator(".react-flow");
  await expect(menu).toBeVisible();
  const narrow = (await canvas.boundingBox())!.width;
  await cthux.page.keyboard.press("Meta+b");
  await expect(menu).toBeHidden();
  await expect.poll(async () => (await canvas.boundingBox())!.width).toBeGreaterThan(narrow);
  await cthux.page.keyboard.press("Meta+b");
  await expect(menu).toBeVisible();
});

test("⌘1 to ⌘9 choose a workspace [workspace.keys]", async ({ cthux }) => {
  await website(cthux);
  for (let n = 3; n <= 9; n++) await cthux.invoke("create_workspace", { name: `Project ${n}`, folder: "~" });
  await expect(cthux.page.locator(".ws")).toHaveCount(9);
  for (const n of [9, 8, 7, 6, 5, 4, 3, 2, 1]) {
    await cthux.page.keyboard.press(`Meta+${n}`);
    await shown(cthux, ["Home", "Website"][n - 1] ?? `Project ${n}`);
  }
});
