import { existsSync } from "node:fs";
import path from "node:path";
import { capture } from "../support/capture.ts";
import { Cthux, expect, test } from "../support/test.ts";

const dialog = (cthux: Cthux, name: "New workspace" | "New session") => cthux.page.getByRole("form", { name });

/** Through the dialog, as a reader would. */
async function newSession(cthux: Cthux, name: string, folder?: string) {
  await cthux.page.keyboard.press("Meta+t");
  const form = dialog(cthux, "New session");
  await form.getByLabel("Name").fill(name);
  await form.getByRole("radio", { name: "Shell" }).click();
  if (folder !== undefined) await form.getByLabel("Folder").fill(folder);
  await form.getByRole("button", { name: "Create" }).click();
}

async function newWorkspace(cthux: Cthux, name: string, folder: string) {
  await cthux.page.getByRole("button", { name: "+ workspace" }).click();
  const form = dialog(cthux, "New workspace");
  await form.getByLabel("Name").fill(name);
  await form.getByLabel("Folder").fill(folder);
  await form.getByRole("button", { name: "Create" }).click();
}

/** Something that goes on by itself in the terminal in use. */
async function startBeat(cthux: Cthux) {
  await cthux.typeInTerminal("while :; do echo beat >> ~/beat; sleep 0.1; done\n");
  await expect.poll(() => cthux.read("beat")).not.toBe("");
}

async function stillBeats(cthux: Cthux) {
  const before = (await cthux.read("beat")).length;
  await expect.poll(async () => (await cthux.read("beat")).length).toBeGreaterThan(before + 10);
}

test.describe("opened from the disk image", () => {
  // Where the app is only counts in a release; this shows the same in any build.
  test.use({ env: { CTHUX_VIEW: "move" } });

  test("it asks to be moved, and starts nothing [install.move]", async ({ page, service }) => {
    await new Cthux(page, service).open("h1");
    await expect(page.getByRole("heading")).toHaveText("Move cthux to Applications first");
    await expect(page.getByRole("button")).toHaveText(["Quit cthux"]);
    // Long enough for a service that would start.
    await page.waitForTimeout(1500);
    expect(existsSync(path.join(service.state, "rlyehd.sock"))).toBe(false);
    await capture(page, "move-first");
  });
});

test("a new workspace [workspace.ask, workspace.create]", async ({ cthux }) => {
  await cthux.folder("website");
  await cthux.page.getByRole("button", { name: "+ workspace" }).click();
  const form = dialog(cthux, "New workspace");
  await expect(form.getByRole("heading")).toHaveText("New workspace");
  await form.getByLabel("Name").fill("Website");
  await form.getByLabel("Folder").fill("~/website");
  await capture(form, "new-workspace");
  await form.getByRole("button", { name: "Create" }).click();
  await expect(form).toBeHidden();
  await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
});

test("a workspace's name is taken once [workspace.name-taken]", async ({ cthux }) => {
  await newWorkspace(cthux, "Website", "~");
  await expect(cthux.workspace("Website")).toBeVisible();
  await newWorkspace(cthux, "Website", "~");
  const form = dialog(cthux, "New workspace");
  await expect(form.getByText("A workspace with that name exists.")).toBeVisible();
  // Capital letters make no difference.
  await form.getByLabel("Name").fill("website");
  await expect(form.getByText("A workspace with that name exists.")).toBeHidden();
  await form.getByRole("button", { name: "Create" }).click();
  await expect(form.getByText("A workspace with that name exists.")).toBeVisible();
  await expect(cthux.page.locator(".ws")).toHaveCount(2);
});

test("⌘T asks for a new session [session.new-key]", async ({ cthux }) => {
  await cthux.page.keyboard.press("Meta+t");
  await expect(dialog(cthux, "New session").getByRole("heading")).toHaveText("New session");
  await expect(dialog(cthux, "New session").getByLabel("Name")).toBeFocused();
});

test("a double-click on the empty canvas does too [session.new-canvas]", async ({ cthux }) => {
  await cthux.page.locator(".react-flow__pane").dblclick();
  await expect(dialog(cthux, "New session").getByLabel("Name")).toBeFocused();
});

test("Claude or a shell [session.agent]", async ({ cthux, claude }) => {
  await cthux.folder("website");
  await cthux.page.keyboard.press("Meta+t");
  const form = dialog(cthux, "New session");
  const shell = form.getByRole("radio", { name: "Shell" });
  await expect(form.getByRole("radio", { name: "Claude" })).toHaveAttribute("aria-checked", "true");
  await expect(shell).toHaveAttribute("aria-checked", "false");
  await form.getByLabel("Name").fill("fix-login");
  await form.getByLabel("Folder").fill("~/website");
  await capture(form, "new-session");
  await form.getByRole("button", { name: "Create" }).click();
  await expect(cthux.card("fix-login")).toContainText("Claude");
  // Only the `claude` in the session can say it.
  await claude("fix-login").says("Hello from Claude");
  await cthux.row("fix-login").click();
  await expect(cthux.card("fix-login").locator(".xterm-rows")).toContainText("Hello from Claude");
  await newSession(cthux, "build");
  await expect(cthux.card("build")).toContainText("Shell");
  await cthux.row("build").click();
  await cthux.typeInTerminal("echo a shell > ~/shell\n");
  await expect.poll(() => cthux.read("shell")).toBe("a shell\n");
});

test("a session starts in its folder [session.folder, workspace.folder]", async ({ cthux }) => {
  await cthux.folder("website");
  await cthux.folder("website/docs");
  await newWorkspace(cthux, "Website", "~/website");
  await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
  await newSession(cthux, "one");
  await cthux.row("one").click();
  await cthux.typeInTerminal("pwd > ~/one\n");
  await expect.poll(() => cthux.read("one")).toBe(`${path.join(cthux.home, "website")}\n`);
  await newSession(cthux, "two", "docs");
  await cthux.row("two").click();
  await cthux.typeInTerminal("pwd > ~/two\n");
  await expect.poll(() => cthux.read("two")).toBe(`${path.join(cthux.home, "website/docs")}\n`);
});

test("the folder must exist [session.folder-missing, session.dialog-stays]", async ({ cthux }) => {
  await newSession(cthux, "build", "~/nowhere");
  await expect(dialog(cthux, "New session").getByText("That folder doesn't exist.")).toBeVisible();
  await expect(cthux.page.locator(".sess")).toHaveCount(0);
  // The same dialog goes on with a folder that exists.
  await dialog(cthux, "New session").getByLabel("Folder").fill("~");
  await dialog(cthux, "New session").getByRole("button", { name: "Create" }).click();
  await expect(cthux.row("build")).toBeVisible();
});

test("a free name instead of one that is taken [session.name-taken]", async ({ cthux }) => {
  await newSession(cthux, "build");
  await expect(cthux.row("build")).toBeVisible();
  await newSession(cthux, "build");
  const form = dialog(cthux, "New session");
  await expect(form.getByText("That name is taken.")).toBeVisible();
  const use = form.getByRole("button", { name: /^Use / });
  const free = (await use.textContent())!.replace("Use ", "");
  await use.click();
  await expect(form.getByLabel("Name")).toHaveValue(free);
  await form.getByRole("button", { name: "Create" }).click();
  await expect(cthux.row(free)).toBeVisible();
});

test("a session has a card and a row in the left menu [session.card]", async ({ cthux }) => {
  await newSession(cthux, "build");
  await expect(cthux.card("build")).toBeVisible();
  await expect(cthux.row("build", "idle")).toBeVisible();
  await capture(cthux.page, "session-card");
});

test("two ways to open a terminal [terminal.open]", async ({ cthux }) => {
  await cthux.folder("website");
  await newWorkspace(cthux, "Website", "~/website");
  await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
  await newSession(cthux, "build");
  await expect(cthux.row("build", "idle")).toBeVisible();
  await cthux.card("build").dblclick();
  // What is typed before the prompt is there would show twice.
  await expect(cthux.page.locator(".xterm-rows")).toContainText("~/website %");
  await cthux.typeInTerminal("echo Hello from cthux | tee ~/hello\n");
  await expect.poll(() => cthux.read("hello")).toBe("Hello from cthux\n");
  await expect(cthux.row("build", "idle")).toBeVisible();
  await capture(cthux.page, "session-terminal");
  await newSession(cthux, "docs");
  const open = cthux.card("docs").getByRole("button", { name: "Open terminal" });
  await expect(open).toHaveText("open");
  await open.click();
  await cthux.typeInTerminal("echo hello > ~/docs\n");
  await expect.poll(() => cthux.read("docs")).toBe("hello\n");
});

test("a closed terminal's session goes on [terminal.close]", async ({ cthux }) => {
  await newSession(cthux, "build");
  await cthux.card("build").dblclick();
  await startBeat(cthux);
  const close = cthux.card("build").getByRole("button", { name: "Close terminal" });
  await expect(close).toHaveText("close");
  await close.click();
  await expect(cthux.card("build").getByRole("button", { name: "Open terminal" })).toBeVisible();
  await expect(cthux.page.locator(".term-host")).toHaveCount(0);
  await stillBeats(cthux);
});

test("sessions go on without the window [app.keeps-running]", async ({ cthux }) => {
  await newSession(cthux, "build");
  await cthux.card("build").dblclick();
  await startBeat(cthux);
  await cthux.page.goto("about:blank");
  await stillBeats(cthux);
  await cthux.reload();
  await expect(cthux.card("build")).toBeVisible();
  await stillBeats(cthux);
});
