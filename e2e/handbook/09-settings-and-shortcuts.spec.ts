import { writeFile } from "node:fs/promises";
import path from "node:path";
import { capture } from "../support/capture.ts";
import { KEY, Linear } from "../support/linear.ts";
import { APPLE, programGets, result, shell } from "../support/settings.ts";
import { panelOf } from "../support/orchestrators.ts";
import { expect, test, type Cthux } from "../support/test.ts";
import { known, noAnswer, noOffer, offer } from "../support/update.ts";

const create = async (cthux: Cthux, name: string, more: object = {}) =>
  (await cthux.invoke<{ id: string }>("create_session", { name, agent: "shell", cwd: "~", ...more })).id;
const website = async (cthux: Cthux) => (await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~" })).id;

const settings = (cthux: Cthux) => cthux.page.getByRole("dialog", { name: "Settings" });
const button = (cthux: Cthux) => cthux.page.getByRole("button", { name: "Settings", exact: true });
const perRow = (cthux: Cthux) => settings(cthux).getByLabel("Children per row");
const radio = (cthux: Cthux, name: string) => settings(cthux).getByRole("radio", { name, exact: true });
const full = (cthux: Cthux, name: string) => cthux.page.getByRole("region", { name: `${name}, full size` });
const press = (cthux: Cthux, key: string) => cthux.page.keyboard.press(key);

async function openSettings(cthux: Cthux) {
  await button(cthux).click();
  await expect(settings(cthux)).toBeVisible();
}

test("two ways into the settings [settings.open, shortcuts.settings]", async ({ cthux }) => {
  const menu = (await cthux.page.locator("aside.sidebar").boundingBox())!;
  const at = (await button(cthux).boundingBox())!;
  expect(at.y + at.height).toBeGreaterThan(menu.y + menu.height - 40);
  await openSettings(cthux);
  await expect(settings(cthux).getByRole("heading")).toHaveText("Settings");
  await press(cthux, "Escape");
  await expect(settings(cthux)).toHaveCount(0);
  await press(cthux, "Meta+,");
  await expect(settings(cthux)).toBeVisible();
});

test("two ways out of the settings [settings.close]", async ({ cthux }) => {
  await openSettings(cthux);
  await press(cthux, "Escape");
  await expect(settings(cthux)).toHaveCount(0);
  await openSettings(cthux);
  await settings(cthux).getByRole("button", { name: "Close" }).click();
  await expect(settings(cthux)).toHaveCount(0);
});

test("the terminal has the keyboard again [settings.keyboard-back]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo one");
  await press(cthux, "Meta+,");
  await expect(settings(cthux)).toBeVisible();
  await press(cthux, "Escape");
  await expect(settings(cthux)).toHaveCount(0);
  await cthux.typeInTerminal(" two > ~/result\n");
  await result(cthux).toBe("one two\n");
});

test("children per row [settings.per-row, settings.per-row-default, settings.at-once, settings.kept]", async ({ cthux }) => {
  const lead = await create(cthux, "lead");
  for (const name of ["one", "two", "three", "four"]) await create(cthux, name, { parent: lead });
  await cthux.invoke("set_tidy", { workspace: "default", tidy: true });
  /** How many children stand in each line. */
  const lines = async () => {
    const tops = await Promise.all(["one", "two", "three", "four"].map(async (name) => Math.round((await cthux.card(name).boundingBox())!.y)));
    return [...new Set(tops)].sort((a, b) => a - b).map((top) => tops.filter((t) => t === top).length);
  };
  await expect.poll(lines).toEqual([3, 1]);
  await openSettings(cthux);
  await expect(perRow(cthux)).toHaveValue("3");
  await expect(perRow(cthux).locator("option")).toHaveText(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "All"]);
  await perRow(cthux).selectOption("2");
  await expect.poll(lines).toEqual([2, 2]);
  await perRow(cthux).selectOption("All");
  await expect.poll(lines).toEqual([4]);
  // Nothing was confirmed.
  await cthux.reload();
  await expect.poll(lines).toEqual([4]);
  await openSettings(cthux);
  await expect(perRow(cthux)).toHaveValue("all");
});

test("terminals per row [settings.grid-per-row, settings.grid-per-row-default]", async ({ cthux }) => {
  for (const name of ["one", "two", "three", "four"]) await create(cthux, name);
  await expect(cthux.row("four")).toBeVisible();
  await cthux.page.getByRole("button", { name: "Grid", exact: true }).click();
  const lines = async () => {
    const tops = await cthux.page.locator(".grid-tile").evaluateAll((all) => all.map((t) => Math.round(t.getBoundingClientRect().y)));
    return [...new Set(tops)].map((top) => tops.filter((t) => t === top).length);
  };
  await expect.poll(lines).toEqual([3, 1]);
  await openSettings(cthux);
  const choice = settings(cthux).getByLabel("Terminals per row");
  await expect(choice).toHaveValue("3");
  await expect(choice.locator("option")).toHaveText(["1", "2", "3", "4", "5", "6"]);
  await choice.selectOption("2");
  await expect.poll(lines).toEqual([2, 2]);
  await choice.selectOption("6");
  await expect.poll(lines).toEqual([4]);
});

test("the terminal's engine [settings.engine, settings.engine-default]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("kept=yes\n");
  await openSettings(cthux);
  await expect(radio(cthux, "xterm.js")).toHaveAttribute("aria-checked", "true");
  await cthux.page.evaluate(() => void ((window as any).before = true));
  await radio(cthux, "ghostty").click();
  await expect.poll(() => cthux.page.evaluate(() => (window as any).before).catch(() => true)).toBeUndefined();
  await cthux.row("build").click();
  await expect(cthux.page.locator(".term-host canvas").first()).toBeVisible();
  await expect(cthux.page.locator(".xterm-rows")).toHaveCount(0);
  await cthux.typeInTerminal("echo $kept > ~/result\n");
  await result(cthux).toBe("yes\n");
  await openSettings(cthux);
  await expect(radio(cthux, "ghostty")).toHaveAttribute("aria-checked", "true");
});

const version = (cthux: Cthux) => settings(cthux).locator(".setting").filter({ hasText: "Version" });
const check = (cthux: Cthux) => settings(cthux).getByRole("button", { name: "Check for updates" }).click();

test("the version, and a look for a new one [settings.version, settings.check]", async ({ cthux }) => {
  await openSettings(cthux);
  await expect(version(cthux)).toContainText("Version 0.1.0");
  await expect(version(cthux).getByRole("status")).toHaveText("cthux is up to date.");
  await offer(cthux);
  await check(cthux);
  await expect(version(cthux).getByRole("status")).toHaveText("0.2.0 is available.");
});

test("the version in the left menu [settings.version-badge]", async ({ cthux }) => {
  const badge = cthux.page.locator("aside.sidebar").getByRole("button", { name: "Version 0.1.0" });
  await expect(badge).toHaveText("0.1.0");
  const beside = (await button(cthux).boundingBox())!;
  const at = (await badge.boundingBox())!;
  expect(at.x).toBeGreaterThanOrEqual(beside.x + beside.width);
  expect(Math.abs(at.y + at.height / 2 - (beside.y + beside.height / 2))).toBeLessThan(2);
  await badge.click();
  await expect(version(cthux)).toContainText("Version 0.1.0");
});

test("a wheel turns while it looks [settings.checking]", async ({ cthux }) => {
  await openSettings(cthux);
  const wheel = version(cthux).locator(".spinner");
  await expect(wheel).toHaveCount(0);
  await check(cthux);
  await expect(wheel).toBeVisible();
  await expect(version(cthux).getByRole("status")).toHaveText("cthux is up to date.");
  await expect(wheel).toHaveCount(0);
});

test("what the check says [settings.check-answer]", async ({ cthux }) => {
  await openSettings(cthux);
  await noAnswer(cthux, "GitHub didn't answer.");
  await check(cthux);
  await expect(version(cthux).getByRole("status")).toHaveText("Couldn't check: GitHub didn't answer.");
  await noOffer(cthux);
  await check(cthux);
  await expect(version(cthux).getByRole("status")).toHaveText("cthux is up to date.");
  await offer(cthux);
  await check(cthux);
  await expect(version(cthux).getByRole("status")).toHaveText("0.2.0 is available.");
});

test("from the settings to the question [settings.update]", async ({ cthux }) => {
  await known(cthux);
  await openSettings(cthux);
  await expect(version(cthux).getByRole("status")).toHaveText("0.2.0 is available.");
  await version(cthux).getByRole("button", { name: "Update…" }).click();
  await expect(settings(cthux)).toHaveCount(0);
  await expect(cthux.page.getByRole("dialog")).toContainText("Update cthux to 0.2.0? You have 0.1.0.");
});

test.describe("with Apple's model", () => {
  test.use({ env: APPLE });

  test("who writes the briefs [settings.writer]", async ({ cthux }) => {
    await openSettings(cthux);
    await expect(radio(cthux, "Apple")).toHaveAttribute("aria-checked", "true");
    await expect(settings(cthux)).toContainText("Written on this Mac by Apple Intelligence, free.");
    await capture(settings(cthux), "settings");
    await radio(cthux, "Claude").click();
    await expect(radio(cthux, "Claude")).toHaveAttribute("aria-checked", "true");
    await cthux.reload();
    await openSettings(cthux);
    await expect(radio(cthux, "Claude")).toHaveAttribute("aria-checked", "true");
    await radio(cthux, "Apple").click();
    await expect(radio(cthux, "Apple")).toHaveAttribute("aria-checked", "true");
  });
});

test("a Mac without Apple's model [settings.writer-problem]", async ({ cthux }) => {
  await openSettings(cthux);
  await expect(settings(cthux)).toContainText("Apple: This Mac doesn't support Apple Intelligence.");
  await expect(radio(cthux, "Apple")).toBeDisabled();
  await expect(radio(cthux, "Claude")).toBeEnabled();
});

test("font and colours come from Ghostty's file [settings.terminal-look]", async ({ cthux }) => {
  await create(cthux, "build");
  const rows = cthux.card("build").locator(".xterm-rows");
  const look = () => rows.evaluate((e) => ({ size: getComputedStyle(e).fontSize, family: getComputedStyle(e).fontFamily.split(",")[0], colour: getComputedStyle(e).color }));
  await cthux.row("build").click();
  await expect(rows).toBeVisible();
  expect(await look()).not.toMatchObject({ size: "19px" });
  await writeFile(path.join(cthux.home, ".config/ghostty/config"), "font-family = Courier\nfont-size = 19\nforeground = 12ab34\n");
  await cthux.reload();
  await expect(rows).toBeVisible();
  expect(await look()).toEqual({ size: "19px", family: "Courier", colour: "rgb(18, 171, 52)" });
});

test("the load check [settings.stress-test]", async ({ cthux }) => {
  await openSettings(cthux);
  await settings(cthux).getByRole("link", { name: "Stress test" }).click();
  await expect(cthux.page.locator(".stress-bar")).toBeVisible();
  // It waits for a click: no session was started.
  const run = cthux.page.getByRole("button", { name: "Run both engines" });
  await expect(run).toBeEnabled();
  expect(await cthux.invoke("list_sessions")).toEqual([]);
});

test("folded parts of the left menu [settings.folds, settings.folds-kept]", async ({ cthux }) => {
  await create(cthux, "build");
  const part = (name: string) => cthux.page.getByRole("button", { name, exact: true });
  const search = cthux.page.getByRole("searchbox", { name: "Search issues" });
  const folded = async () => {
    await expect(cthux.workspace("Home")).toBeVisible();
    await expect(cthux.row("build")).toHaveCount(0);
    await expect(search).toHaveCount(0);
  };
  await expect(cthux.row("build")).toBeVisible();
  await expect(search).toBeVisible();
  await part("Sessions").click();
  await part("Issues").click();
  await folded();
  await cthux.reload();
  await folded();
  await part("Sessions").click();
  await part("Issues").click();
  await expect(cthux.row("build")).toBeVisible();
  await expect(search).toBeVisible();
});

test("⌘T [shortcuts.new-session]", async ({ cthux }) => {
  await press(cthux, "Meta+t");
  const form = cthux.page.getByRole("form", { name: "New session" });
  await form.getByLabel("Name").fill("build");
  await form.getByRole("radio", { name: "Shell" }).click();
  await form.getByRole("button", { name: "Create" }).click();
  await expect(cthux.card("build")).toBeVisible();
});

test("⌘T in full-size [shortcuts.new-from-full-size]", async ({ cthux }) => {
  await shell(cthux);
  await press(cthux, "Meta+Enter");
  await expect(full(cthux, "build").locator(".xterm-rows")).toBeVisible();
  // As a reader would, from the terminal.
  await full(cthux, "build").locator(".term-host").click();
  await press(cthux, "Meta+t");
  await expect(full(cthux, "build")).toHaveCount(0);
  const form = cthux.page.getByRole("form", { name: "New session" });
  await expect(form.getByRole("heading")).toHaveText("New session");
  await expect(form.getByLabel("Name")).toBeFocused();
  await cthux.page.keyboard.type("docs");
  await form.getByRole("radio", { name: "Shell" }).click();
  await form.getByRole("button", { name: "Create" }).click();
  await expect(cthux.card("docs")).toBeInViewport();
  // Beside the other one, not on top of it.
  const [a, b] = [(await cthux.card("build").boundingBox())!, (await cthux.card("docs").boundingBox())!];
  expect(a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y).toBe(true);
});

test("⌘↩ [shortcuts.full-size]", async ({ cthux }) => {
  await shell(cthux);
  await press(cthux, "Meta+Enter");
  await expect(full(cthux, "build")).toBeVisible();
  await press(cthux, "Meta+Enter");
  await expect(full(cthux, "build")).toHaveCount(0);
  await expect(cthux.card("build")).toBeVisible();
});

test("⌘0 [shortcuts.fit]", async ({ cthux }) => {
  await create(cthux, "left", { x: 0, y: 0 });
  await create(cthux, "right", { x: 2500, y: 0 });
  await cthux.reload();
  await cthux.row("left").click();
  await expect(cthux.card("left")).toBeInViewport();
  await expect(cthux.card("right")).not.toBeInViewport();
  await press(cthux, "Meta+0");
  await expect(cthux.card("left")).toBeInViewport({ ratio: 1 });
  await expect(cthux.card("right")).toBeInViewport({ ratio: 1 });
});

test("⌘1 to ⌘9 [shortcuts.workspaces]", async ({ cthux }) => {
  for (let n = 2; n <= 9; n++) await cthux.invoke("create_workspace", { name: `Project ${n}`, folder: "~" });
  await expect(cthux.page.locator(".ws")).toHaveCount(9);
  for (const n of [9, 8, 7, 6, 5, 4, 3, 2, 1]) {
    await press(cthux, `Meta+${n}`);
    await expect(cthux.page.locator(".ws").nth(n - 1)).toHaveAttribute("aria-current", "true");
  }
});

test("⌘J [shortcuts.next-waiting]", async ({ cthux, claude }) => {
  for (const name of ["fix-login", "write-docs"]) {
    await create(cthux, name, { agent: "claude" });
    await claude(name).works("Go");
    await claude(name).asks("Which one?", ["This", "That"]);
    await expect(cthux.row(name, "needs you")).toBeVisible();
  }
  for (const name of ["fix-login", "write-docs"]) {
    await press(cthux, "Meta+j");
    await expect(panelOf(cthux, name)).toBeVisible();
  }
});

test("⌘B [shortcuts.left-menu]", async ({ cthux }) => {
  const menu = cthux.page.locator("aside.sidebar");
  await expect(menu).toBeVisible();
  await press(cthux, "Meta+b");
  await expect(menu).toBeHidden();
  await press(cthux, "Meta+b");
  await expect(menu).toBeVisible();
});

test("⌘C [shortcuts.copy]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("clear; echo handbook\n");
  const line = cthux.card("build").locator(".xterm-rows > div").first();
  await expect(line).toHaveText(/^handbook\s*$/);
  const { x, y, height } = (await line.boundingBox())!;
  await cthux.page.mouse.dblclick(x + 20, y + height / 2);
  await press(cthux, "Meta+c");
  await expect.poll(() => cthux.recorded().copied).toEqual(["handbook"]);
});

test("⌘V [shortcuts.paste]", async ({ cthux }) => {
  await shell(cthux);
  cthux.clipboard = { text: "echo pasted > ~/result" };
  await press(cthux, "Meta+v");
  await expect(cthux.card("build").locator(".xterm-rows")).toContainText("echo pasted");
  await press(cthux, "Enter");
  await result(cthux).toBe("pasted\n");
});

test("⌘← [shortcuts.line-start]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("one > ~/result");
  await press(cthux, "Meta+ArrowLeft");
  await cthux.typeInTerminal("echo \n");
  await result(cthux).toBe("one\n");
});

test("⌘→ [shortcuts.line-end]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo one");
  for (let i = 0; i < 5; i++) await press(cthux, "ArrowLeft");
  await press(cthux, "Meta+ArrowRight");
  await cthux.typeInTerminal(" two > ~/result\n");
  await result(cthux).toBe("one two\n");
});

test("⌥← [shortcuts.word-left]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo > ~/result one two");
  await press(cthux, "Alt+ArrowLeft");
  await cthux.typeInTerminal("and \n");
  await result(cthux).toBe("one and two\n");
});

test("⌥→ [shortcuts.word-right]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo one two > ~/result");
  await press(cthux, "Control+a");
  await press(cthux, "Alt+ArrowRight");
  await cthux.typeInTerminal("zero \n");
  await result(cthux).toBe("zero one two\n");
});

test("⌘⌫ [shortcuts.delete-line]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo wrong >> ~/result; ");
  await press(cthux, "Meta+Backspace");
  await cthux.typeInTerminal("echo right >> ~/result\n");
  await result(cthux).toBe("right\n");
});

test("⇧↩ [shortcuts.new-line]", async ({ cthux }) => {
  await shell(cthux);
  await cthux.typeInTerminal("echo one >> ~/result");
  await press(cthux, "Shift+Enter");
  await cthux.typeInTerminal("echo two >> ~/result");
  await expect(cthux.card("build").locator(".xterm-rows")).toContainText("echo two");
  // Had the first line been sent, it would have run before the second one showed.
  expect(await cthux.read("result")).toBe("");
  await press(cthux, "Enter");
  await result(cthux).toBe("one\ntwo\n");
});

test("⇧⇥ [shortcuts.back-tab]", async ({ cthux }) => {
  await shell(cthux);
  await programGets(cthux, "Shift+Tab", "\x1b[Z");
});

test("keys for the program in the terminal [shortcuts.to-terminal]", async ({ cthux }) => {
  await shell(cthux);
  for (const [key, bytes] of [["Escape", "\x1b"], ["Control+c", "\x03"], ["Control+v", "\x16"], ["Control+b", "\x02"], ["j", "j"]] as const) {
    await programGets(cthux, key, bytes);
  }
});

test("characters typed with ⌥ [shortcuts.option-characters]", async ({ cthux }) => {
  await shell(cthux);
  // As a German keyboard does for ⌥L: the key is already the character.
  await programGets(cthux, "Alt+@", "@");
});

test("no shortcuts behind a dialog [shortcuts.dialog]", async ({ cthux, claude }) => {
  await website(cthux);
  await create(cthux, "left", { x: 0, y: 0 });
  await create(cthux, "right", { agent: "claude", x: 2500, y: 0 });
  await claude("right").works("Go");
  await claude("right").asks("Which one?", ["This", "That"]);
  await expect(cthux.row("right", "needs you")).toBeVisible();
  await cthux.row("left").click();
  await expect(cthux.card("right")).not.toBeInViewport();
  const nothing = async (dialogs: string) => {
    for (const key of ["t", "Enter", "0", "2", "j", "b", ","]) await press(cthux, `Meta+${key}`);
    await expect(cthux.page.locator(".overlay")).toHaveCount(1);
    await expect(cthux.page.locator(".overlay").getByRole("heading")).toHaveText(dialogs);
    await expect(cthux.page.locator("aside.sidebar")).toBeVisible();
    await expect(cthux.workspace("Home")).toHaveAttribute("aria-current", "true");
    await expect(full(cthux, "left")).toHaveCount(0);
    await expect(cthux.row("left")).toHaveAttribute("aria-current", "true");
    await expect(cthux.card("right")).not.toBeInViewport();
  };
  await openSettings(cthux);
  await nothing("Settings");
  await press(cthux, "Escape");
  await expect(settings(cthux)).toHaveCount(0);
  await cthux.page.getByRole("button", { name: "+ workspace" }).click();
  await nothing("New workspace");
});

test("full-size goes to another workspace [shortcuts.full-size-jump]", async ({ cthux }) => {
  await create(cthux, "docs", { workspace: await website(cthux) });
  await shell(cthux);
  await press(cthux, "Meta+Enter");
  await expect(full(cthux, "build")).toBeVisible();
  await cthux.row("docs").click();
  await expect(full(cthux, "docs")).toBeVisible();
  await expect(full(cthux, "build")).toHaveCount(0);
  await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
  await cthux.typeInTerminal("echo $CTHUX_NAME > ~/result\n");
  await result(cthux).toBe("docs\n");
});

test("connect and disconnect Linear [settings.linear, settings.linear-disconnect]", async ({ cthux }) => {
  await Linear.with(cthux, []);
  await openSettings(cthux);
  const field = settings(cthux).getByLabel("Linear API key");
  await field.fill(KEY);
  await settings(cthux).getByRole("button", { name: "Connect", exact: true }).click();
  await expect(settings(cthux)).toContainText("Connected as Robin Example, Example.");
  await settings(cthux).getByRole("button", { name: "Disconnect" }).click();
  await expect(field).toBeVisible();
  await expect(cthux.invoke("get_linear")).resolves.toEqual({ state: "not_connected" });
});
