import { writeFile } from "node:fs/promises";
import path from "node:path";
import type { Locator } from "@playwright/test";
import { box } from "../support/canvas.ts";
import { capture } from "../support/capture.ts";
import { fixTimes, issueUrl, Project, pullUrl, type Issue } from "../support/issues.ts";
import { KEY, Linear, type LinearIssue } from "../support/linear.ts";
import { claudeSession, panelOf } from "../support/orchestrators.ts";
import { APPLE_OFF } from "../support/settings.ts";
import { expect, test, type Cthux } from "../support/test.ts";

const FOOTER: Issue = { n: 12, title: "Links in the footer", body: "The footer needs links to the imprint and the contact page." };
const SEARCH: Issue = { n: 14, title: "Search finds nothing", body: "The search finds no page." };
const SITE: Issue = { n: 11, title: "New website", body: "Everything in the new look.", subs: [1, 3] };
const HOME: Issue = { n: 15, title: "Start page", parent: 11 };
const PRICES: Issue = { n: 16, title: "Price list", parent: 11 };
const ALL = [FOOTER, SITE, HOME, PRICES, SEARCH];

const list = (cthux: Cthux) => cthux.page.getByRole("region", { name: "Issues" });
const issue = (cthux: Cthux, n: number) => list(cthux).getByRole("listitem").filter({ has: cthux.page.getByText(`#${n}`, { exact: true }) });
const brief = (cthux: Cthux) => cthux.page.getByRole("complementary", { name: "Brief" });
const part = (cthux: Cthux, title: string) => brief(cthux).locator(".brief-part").filter({ has: cthux.page.getByRole("heading", { name: title, exact: true }) });
const issueOnCard = (cthux: Cthux, session: string) => cthux.card(session).locator(".node-issue");
const openBrief = (cthux: Cthux, session: string) => cthux.card(session).getByRole("button", { name: "Brief" }).click();
const button = (within: Locator, name: string) => within.getByRole("button", { name, exact: true });

/** Holds the issue over the middle of `to`, or over a point. */
async function drag(cthux: Cthux, n: number, to: Locator | { x: number; y: number }) {
  await issue(cthux, n).hover();
  let at = to as { x: number; y: number };
  if ("boundingBox" in to) {
    const box = (await to.boundingBox())!;
    at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  }
  await cthux.page.mouse.down();
  await cthux.page.mouse.move(at.x, at.y, { steps: 5 });
  await expect(cthux.page.locator(".drag-image")).toContainText(`#${n}`);
}

async function drop(cthux: Cthux, n: number, to: Locator | { x: number; y: number }) {
  await drag(cthux, n, to);
  await cthux.page.mouse.up();
}

/** A dialog refuses the drop with this text, and nothing was typed. */
async function refused(cthux: Cthux, text: string) {
  const dialog = cthux.page.getByRole("dialog", { name: text, exact: true });
  await expect(dialog).toBeVisible();
  return dialog;
}

test("the open issues of the project [issues.list]", async ({ cthux }) => {
  await Project.open(cthux, ALL);
  await expect(button(list(cthux), "Issues")).toHaveText("Issues");
  await expect(issue(cthux, 12)).toContainText("Links in the footer");
  await expect(issue(cthux, 14)).toContainText("Search finds nothing");
  await expect(list(cthux)).toContainText("5 open");
  await cthux.workspace("Home").click();
  await expect(issue(cthux, 12)).toHaveCount(0);
});

test("sub-issues [issues.subs, issues.progress]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await expect(issue(cthux, 11)).toContainText("1/3");
  await expect(issue(cthux, 15)).toHaveCount(0);
  await expect(button(issue(cthux, 12), "Sub-issues of #12")).toHaveCount(0);
  const arrow = button(issue(cthux, 11), "Sub-issues of #11");
  await arrow.click();
  await expect(list(cthux).locator(".issue-num")).toHaveText(["#12", "#11", "#15", "#16", "#14"]);
  await project.session("website-15");
  await claude("website-15").works("work on #15");
  await expect(issue(cthux, 15)).toContainText("in website-15");
  await cthux.page.mouse.move(700, 700);
  await capture(list(cthux), "issue-list");
  await arrow.click();
  await expect(issue(cthux, 15)).toHaveCount(0);
});

test("search by number or word [issues.search]", async ({ cthux }) => {
  await Project.open(cthux, ALL);
  await expect(issue(cthux, 12)).toBeVisible();
  const search = list(cthux).getByPlaceholder("Search number or title");
  await search.fill("14");
  await expect(list(cthux).locator(".issue-num")).toHaveText(["#14"]);
  await search.fill("footer");
  await expect(list(cthux).locator(".issue-num")).toHaveText(["#12"]);
});

test("the list again [issues.refresh]", async ({ cthux }) => {
  const project = await Project.open(cthux, [FOOTER]);
  await expect(issue(cthux, 12)).toBeVisible();
  await project.issues([FOOTER, SEARCH]);
  await expect(issue(cthux, 14)).toHaveCount(0);
  const refresh = button(list(cthux), "Refresh issues");
  await expect(refresh).toHaveText("⟳");
  await refresh.click();
  await expect(issue(cthux, 14)).toBeVisible();
});

test("why there is no list [issues.signed-out, issues.no-repository]", async ({ cthux }) => {
  await expect(list(cthux)).toContainText("No GitHub repository in this folder.");
  const project = await Project.open(cthux, [FOOTER]);
  await expect(issue(cthux, 12)).toBeVisible();
  await expect(list(cthux)).not.toContainText("No GitHub repository in this folder.");
  await project.ghFails(4);
  await button(list(cthux), "Refresh issues").click();
  await expect(list(cthux)).toContainText("Run gh auth login in a terminal, then refresh.");
  await project.ghFails(null);
  await button(list(cthux), "Refresh issues").click();
  await expect(list(cthux)).not.toContainText("Run gh auth login");
});

test("drag an issue onto a session [issues.drop, issues.card, issues.who]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer");
  await expect(issue(cthux, 12)).toBeVisible();
  await drag(cthux, 12, cthux.card("fix-footer"));
  await expect(cthux.card("fix-footer").locator("[data-drop-over]")).toBeVisible();
  await capture(cthux.page, "issue-drop");
  expect(await project.typed("fix-footer")).toBe("");
  await cthux.page.mouse.up();
  // A whole line only gets there once it is sent.
  await project.takes("fix-footer", claude("fix-footer"), "work on gh issue #12");
  await expect(cthux.row("fix-footer", "working")).toBeVisible();
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await expect(issue(cthux, 12)).toContainText("in fix-footer");
  await button(brief(cthux), "close").click();
  await expect(brief(cthux)).toHaveCount(0);
  await issue(cthux, 12).getByRole("button", { name: "in fix-footer" }).click();
  await expect(brief(cthux).getByRole("heading", { level: 2 })).toContainText("Links in the footer");
});

test("drag an issue onto the canvas [issues.drop-canvas]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await expect(issue(cthux, 12)).toBeVisible();
  await drop(cthux, 12, { x: 700, y: 500 });
  await expect(cthux.card("website-12")).toBeVisible();
  await expect(cthux.card("website-12").locator(".node-meta")).toContainText("Claude");
  await expect(issueOnCard(cthux, "website-12")).toHaveText("#12 Links in the footer");
  await expect.poll(() => project.prompt("website-12")).toBe("work on gh issue #12");
});

test("an issue with sub-issues is read first [issues.drop-parent]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("lead");
  await drop(cthux, 11, cthux.card("lead"));
  await expect
    .poll(() => project.typed("lead"))
    .toBe("Read gh issue #11 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.\n");
});

const chooser = (cthux: Cthux, parent = "#11") => cthux.page.getByRole("dialog", { name: `Start sub-issues of ${parent}` });
const subIssue = (cthux: Cthux, n: number) => chooser(cthux).getByRole("listitem").filter({ hasText: `#${n}` });
const CANVAS = { x: 700, y: 500 };
const PARENT: Issue = { ...SITE, subs: [1, 4] };
const FORM: Issue = { n: 17, title: "Contact form", parent: 11, body: "Visitors can write to us. We answer within a day." };
const WITH_SUBS = [FOOTER, PARENT, { ...HOME, body: "The first page that visitors see. It is empty." }, { ...PRICES, body: "What everything costs." }, FORM];

test("choose sub-issues to start [issues.subs-dialog, issues.subs-about, issues.subs-choose, issues.subs-taken, issues.subs-start, issues.subs-lead, issues.subs-again]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, WITH_SUBS);
  await project.written("about", { name: "Start page", about: "The start page gets a picture, a greeting and the opening hours." }, HOME.title);
  await project.written("about", { name: "Prices", about: "One page lists all products with their prices." }, PRICES.title);
  await project.written("about", { name: "Form", about: "A form sends what visitors write to the office." }, FORM.title);
  await cthux.invoke("set_brief_writer", { writer: "claude" });
  await project.session("website-16", { x: 0, y: 0 });
  await claude("website-16").works("work on #16");
  await expect(issue(cthux, 11)).toContainText("1/4");
  await drop(cthux, 11, CANVAS);
  const dialog = chooser(cthux);
  await expect(dialog).toContainText("Below a new orchestrator");
  await expect(subIssue(cthux, 15)).toContainText("The start page gets a picture, a greeting and the opening hours.");
  await expect(subIssue(cthux, 17)).toContainText("A form sends what visitors write to the office.");
  await expect(subIssue(cthux, 16)).toContainText("in website-16");
  await expect(subIssue(cthux, 16).getByRole("checkbox")).toBeDisabled();
  await dialog.getByRole("checkbox", { name: "Select all" }).check();
  await expect(button(dialog, "Start 2 sessions")).toBeEnabled();
  await expect(subIssue(cthux, 16).getByRole("checkbox")).not.toBeChecked();
  await subIssue(cthux, 17).getByRole("checkbox").uncheck();
  await capture(dialog, "sub-issues");
  await button(dialog, "Start 1 session").click();
  await expect(dialog).toHaveCount(0);
  await expect(cthux.card("website-11").locator(".orchestrator-badge")).toHaveText("◆ ORCHESTRATOR");
  await expect(cthux.card("website-15").locator(".led-by")).toHaveText("↑ website-11");
  await expect.poll(() => project.prompt("website-11")).toMatch(/^Read gh issue #11 and its open sub-issues\. cthux is starting a session below you for #15\./);
  await expect.poll(() => project.prompt("website-15")).toMatch(/^work on gh issue #15\./);
  // The next ones. The brief of website-11 has opened over the canvas.
  await button(brief(cthux), "close").click();
  await drop(cthux, 11, { x: 1000, y: 700 });
  await expect(dialog).toContainText("Below website-11");
  await expect(subIssue(cthux, 15)).toContainText("in website-15");
  await subIssue(cthux, 17).getByRole("checkbox").check();
  await button(dialog, "Start 1 session").click();
  await expect(cthux.card("website-17").locator(".led-by")).toHaveText("↑ website-11");
  await expect(cthux.page.locator(".sess")).toHaveCount(4);
});

test("sub-issues without a brief, and some elsewhere [issues.subs-first-sentence, issues.subs-elsewhere]", async ({ cthux }) => {
  // The stand-in for Apple's model writes nothing.
  await Project.open(cthux, [...WITH_SUBS, { n: 3, title: "The logo", parent: 11, repository: "example/logos" }]);
  await drop(cthux, 11, CANVAS);
  await expect(subIssue(cthux, 17)).toContainText("“Visitors can write to us.”");
  await expect(chooser(cthux)).toContainText("1 more is in another project.");
  await expect(chooser(cthux).getByRole("listitem")).toHaveCount(3);
});

test("sub-issues below an orchestrator, and one that fails [issues.subs-onto, issues.subs-failed]", async ({ cthux }) => {
  const project = await Project.open(cthux, WITH_SUBS);
  await claudeSession(cthux, "lead", { workspace: project.workspace, orchestrator: true, x: 0, y: 0 }, "~/website");
  await project.unreadable(15);
  await drop(cthux, 11, cthux.card("lead"));
  const dialog = chooser(cthux);
  await expect(dialog).toContainText("Below lead");
  await subIssue(cthux, 15).getByRole("checkbox").check();
  await subIssue(cthux, 17).getByRole("checkbox").check();
  await button(dialog, "Start 2 sessions").click();
  await expect(subIssue(cthux, 17)).toContainText("Started");
  await expect(subIssue(cthux, 15)).toContainText("Couldn't read #15.");
  await expect(button(dialog, "Start 1 session")).toBeEnabled();
  await button(dialog, "Cancel").click();
  await expect(cthux.card("website-17").locator(".led-by")).toHaveText("↑ lead");
  await expect(cthux.page.locator(".sess")).toHaveCount(2);
});

test("one session for all sub-issues [issues.subs-one]", async ({ cthux }) => {
  const project = await Project.open(cthux, WITH_SUBS);
  await drop(cthux, 11, CANVAS);
  await button(chooser(cthux), "One session for all").click();
  await expect(cthux.card("website-11")).toBeVisible();
  await expect
    .poll(() => project.prompt("website-11"))
    .toBe("Read gh issue #11 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.");
  await expect(cthux.page.locator(".sess")).toHaveCount(1);
});

test("Esc ends a drag [issues.drop-esc]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer");
  await drag(cthux, 12, cthux.card("fix-footer"));
  await cthux.page.keyboard.press("Escape");
  await expect(cthux.page.locator(".drag-image")).toHaveCount(0);
  await cthux.page.mouse.up();
  // One that counts comes after it, so nothing of the first is still on its way.
  await drop(cthux, 14, cthux.card("fix-footer"));
  await expect.poll(() => project.typed("fix-footer")).toBe("work on gh issue #14\n");
  await expect(issue(cthux, 12)).not.toContainText("in fix-footer");
});

/** A session at rest with issue #14. */
async function onSearch(cthux: Cthux, project: Project, claude: (name: string) => { works(p: string): Promise<void>; stops(a: string): Promise<void> }) {
  await project.session("fix-search");
  await claude("fix-search").works("work on #14");
  await expect(issueOnCard(cthux, "fix-search")).toHaveText("#14 Search finds nothing");
  await claude("fix-search").stops("The search works.");
  await expect(cthux.row("fix-search", "idle")).toBeVisible();
}

test("a session with another issue: a new child [issues.has-issue]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await onSearch(cthux, project, claude);
  await drop(cthux, 12, cthux.card("fix-search"));
  const dialog = await refused(cthux, "fix-search is already working on #14 Search finds nothing");
  await button(dialog, "New child session").click();
  await expect.poll(() => project.prompt("website-12")).toBe("work on gh issue #12");
  const left = async (name: string) => (await cthux.row(name).locator(".sess-name").boundingBox())!.x;
  expect(await left("website-12")).toBeGreaterThan((await left("fix-search")) + 5);
  await expect(issueOnCard(cthux, "fix-search")).toHaveText("#14 Search finds nothing");
  expect(await project.typed("fix-search")).toBe("");
});

test("a session with another issue: switch [issues.has-issue-switch]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await onSearch(cthux, project, claude);
  await drop(cthux, 12, cthux.card("fix-search"));
  const dialog = await refused(cthux, "fix-search is already working on #14 Search finds nothing");
  expect(await project.typed("fix-search")).toBe("");
  await button(dialog, "Switch to #12").click();
  await expect.poll(() => project.typed("fix-search")).toBe("work on gh issue #12\n");
  await expect(issueOnCard(cthux, "fix-search")).toHaveText("#12 Links in the footer");
});

test("a session that is busy or asks [issues.busy, issues.asks]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer");
  await claude("fix-footer").works("Look around");
  await expect(cthux.row("fix-footer", "working")).toBeVisible();
  await drop(cthux, 12, cthux.card("fix-footer"));
  const busy = await refused(cthux, "fix-footer is working right now. Drop the issue again when it's done.");
  await button(busy, "OK").click();
  await claude("fix-footer").asks("Which page first?", ["Imprint", "Contact"]);
  await expect(cthux.row("fix-footer", "needs you")).toBeVisible();
  await drop(cthux, 12, cthux.card("fix-footer"));
  const asks = await refused(cthux, "fix-footer is waiting for your answer. Answer it first.");
  expect(await project.typed("fix-footer")).toBe("");
  await button(asks, "Answer").click();
  const panel = panelOf(cthux, "fix-footer");
  await panel.getByRole("radio", { name: "Contact" }).check();
  await expect(button(panel, "Send")).toHaveAttribute("aria-disabled", "false");
  await button(panel, "Send").click();
  expect(await claude("fix-footer").decided()).toMatchObject({ updatedInput: { answers: { "Which page first?": "Contact" } } });
});

test("text that isn't sent yet [issues.unsent]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer");
  await cthux.card("fix-footer").dblclick();
  await cthux.typeInTerminal("Be quick and ");
  await expect(cthux.card("fix-footer").locator(".xterm-rows")).toContainText("Be quick and");
  await drop(cthux, 12, cthux.card("fix-footer"));
  const dialog = await refused(cthux, "You typed something in fix-footer that isn't sent yet. The issue would be added to it.");
  expect(await project.typed("fix-footer")).toBe("");
  await button(dialog, "Send anyway").click();
  await expect.poll(() => project.typed("fix-footer")).toBe("Be quick and work on gh issue #12\n");
});

test("a session without Claude [issues.no-ai]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("build", { agent: "shell" });
  await drop(cthux, 12, cthux.card("build"));
  const dialog = await refused(cthux, "build isn't running an AI, so it can't work on an issue.");
  await button(dialog, "OK").click();
  await cthux.card("build").dblclick();
  await expect(cthux.card("build").locator(".xterm-rows")).toContainText("~/website %");
  await expect(cthux.card("build").locator(".xterm-rows")).not.toContainText("work on");
});

test("Claude is told to work on an issue [issues.phrase]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveCount(0);
  await claude("fix-footer").works("Please work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
});

test("a folder named for an issue [issues.folder]", async ({ cthux }) => {
  const project = await Project.open(cthux, ALL);
  await cthux.folder("website/worktrees/gh-12-footer");
  await project.session("fix-footer", { cwd: "~/website/worktrees/gh-12-footer" });
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
});

test("an issue that is only mentioned [issues.suggest, issues.dismiss]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  for (const name of ["one", "two"]) {
    const x = name === "one" ? -200 : 200;
    await project.session(name, { x, y: 0 });
    await claude(name).works("Is #12 hard to do?");
    await openBrief(cthux, name);
    await expect(brief(cthux)).toContainText("Mentions #12. Link it?");
    await expect(issueOnCard(cthux, name)).toHaveCount(0);
    await button(brief(cthux), name === "one" ? "link" : "dismiss").click();
    await expect(brief(cthux)).not.toContainText("Mentions #12");
    await button(brief(cthux), "close").click();
  }
  await expect(issueOnCard(cthux, "one")).toHaveText("#12 Links in the footer");
  await expect(issueOnCard(cthux, "two")).toHaveCount(0);
});

test("a session moves on to another issue [issues.suggest-switch]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await onSearch(cthux, project, claude);
  await claude("fix-search").works("Now work on #12");
  await expect(issueOnCard(cthux, "fix-search")).toHaveText("#14 Search finds nothing → #12?");
  await openBrief(cthux, "fix-search");
  await expect(brief(cthux)).toContainText("Now on #12?");
  await button(brief(cthux), "switch").click();
  await expect(issueOnCard(cthux, "fix-search")).toHaveText("#12 Links in the footer");
});

test("unlink [issues.unlink]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await onSearch(cthux, project, claude);
  await openBrief(cthux, "fix-search");
  await button(brief(cthux), "unlink").click();
  await expect(issueOnCard(cthux, "fix-search")).toHaveCount(0);
  await expect(issue(cthux, 14)).not.toContainText("in fix-search");
  // Only a Claude that still runs can say it.
  await claude("fix-search").works("Go on");
  await expect(cthux.row("fix-search", "working")).toBeVisible();
});

const settings = (cthux: Cthux) => cthux.page.getByRole("dialog", { name: "Settings" });

/** Claude writes the briefs from now on. */
async function claudeWrites(cthux: Cthux) {
  await cthux.page.keyboard.press("Meta+,");
  const writer = settings(cthux).getByRole("radiogroup", { name: "Brief writer" });
  await expect(settings(cthux)).toContainText("Briefs");
  await expect(writer.getByRole("radio")).toHaveText(["Apple", "Claude"]);
  await writer.getByRole("radio", { name: "Claude" }).click();
  await expect(writer.getByRole("radio", { name: "Claude" })).toHaveAttribute("aria-checked", "true");
  await button(settings(cthux), "Close").click();
}

const ABOUT = "The footer gets links to the imprint and the contact page.";

test("a brief in the grid leaves the way out free [briefs.grid]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer", { x: 0, y: 0 });
  await claude("fix-footer").works("work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await cthux.page.getByRole("button", { name: "Grid", exact: true }).click();
  await cthux.page.getByRole("group", { name: "fix-footer" }).getByRole("button", { name: "Brief" }).click();
  await expect(brief(cthux).getByRole("heading", { level: 2 })).toContainText("Links in the footer");
  await cthux.page.getByRole("button", { name: "Back to canvas" }).click({ timeout: 3000 });
  await expect(cthux.card("fix-footer")).toBeVisible();
});

test.describe("Apple Intelligence is off", () => {
  test.use({ env: APPLE_OFF });

  test("the brief says so, and catches up [briefs.apple-off]", async ({ cthux, claude }) => {
    const project = await Project.open(cthux, ALL);
    await project.session("fix-footer", { x: 0, y: 0 });
    await claude("fix-footer").works("work on #12");
    await openBrief(cthux, "fix-footer");
    const about = part(cthux, "What it's about");
    await expect(about).toContainText("Turn on Apple Intelligence in System Settings.");
    await button(about, "open System Settings").click();
    await expect.poll(() => cthux.recorded().links).toEqual(["Apple Intelligence"]);
    await button(about, "choose Claude instead").click();
    await expect(cthux.page.getByRole("dialog", { name: "Settings" })).toBeVisible();
    await cthux.page.keyboard.press("Escape");

    await writeFile(path.join(cthux.home, "apple-on"), "");
    // Back from System Settings.
    await cthux.page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(about).toContainText("Adds the links to the footer.");
    await expect(about).not.toContainText("Turn on");
  });
});

test("what a brief says [briefs.open, briefs.about, briefs.needs-you, briefs.now, briefs.show-all, briefs.so-far, briefs.link]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.written("about", { name: "Footer links", about: ABOUT });
  await project.session("fix-footer", { x: 0, y: 0 });
  await claude("fix-footer").works("work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await openBrief(cthux, "fix-footer");
  await expect(brief(cthux).getByRole("heading", { level: 2 })).toContainText("Links in the footer");
  await button(brief(cthux), "close").click();
  await expect(brief(cthux)).toHaveCount(0);
  await openBrief(cthux, "fix-footer");
  await expect(part(cthux, "What it's about")).toHaveCount(0);

  await claude("fix-footer").stops("The footer has its new layout. It took a while.");
  await claude("fix-footer").works("Go on");
  await claude("fix-footer").stops("The link to the imprint is in place. I checked it.\n\nThe contact page has no address yet.");
  const now = part(cthux, "Now");
  await expect(now.locator("blockquote")).toHaveText("The contact page has no address yet.");
  await button(now, "show all").click();
  await expect(now.locator("blockquote")).toContainText("The link to the imprint is in place. I checked it.");
  await button(now, "show less").click();
  await expect(part(cthux, "So far").locator("li span")).toHaveText([/^The link to the imprint is in place\.?$/, /^The footer has its new layout\.?$/]);

  await claude("fix-footer").works("Go on");
  await claude("fix-footer").asks("Which address belongs on the contact page?", ["The office", "The shop"]);
  const needs = part(cthux, "Needs you");
  await expect(needs.locator("p")).toHaveText("Which address belongs on the contact page?");
  await expect(needs.getByRole("listitem")).toHaveText(["The office", "The shop"]);
  await button(needs, "Answer").click();
  await expect(panelOf(cthux, "fix-footer")).toContainText("Which address belongs on the contact page?");
  await panelOf(cthux, "fix-footer").getByRole("button", { name: "Close panel" }).click();

  // Claude writes only this part here: its other answer is missing, so "So far" stays.
  await cthux.page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await claudeWrites(cthux);
  await expect(part(cthux, "What it's about")).toContainText(ABOUT);
  await fixTimes(cthux);
  await capture(brief(cthux), "brief");

  await brief(cthux).getByRole("link", { name: "#12" }).click();
  expect(cthux.recorded().links).toEqual([issueUrl(12)]);
});

test("the sessions below [briefs.sessions]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  const lead = await project.session("lead", { x: 0, y: 0 });
  await project.session("fix-footer", { parent: lead, x: 0, y: 240 });
  await claude("fix-footer").works("work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await openBrief(cthux, "lead");
  await part(cthux, "Sessions").getByRole("button", { name: "fix-footer" }).click();
  await expect(brief(cthux).locator(".brief-name")).toHaveText("fix-footer");
  await expect(brief(cthux).getByRole("heading", { level: 2 })).toContainText("Links in the footer");
});

test("reading a brief while typing elsewhere [briefs.keyboard]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.session("fix-footer", { x: 0, y: -150 });
  await project.session("build", { agent: "shell", x: 0, y: 0 });
  await claude("fix-footer").works("work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await cthux.card("build").dblclick();
  await expect(cthux.card("build").locator(".xterm-rows")).toContainText("~/website %");
  await cthux.typeInTerminal("echo one");
  // The open terminal leaves only the edge of the card above it in view.
  const canvas = await box(cthux.page.locator(".canvas"));
  await cthux.page.mouse.move(canvas.x + 20, canvas.y + 20);
  await cthux.page.mouse.wheel(0, -120);
  await openBrief(cthux, "fix-footer");
  await expect(brief(cthux)).toBeVisible();
  await cthux.typeInTerminal(" two > ~/typed\n");
  await expect.poll(() => cthux.read("typed")).toBe("one two\n");
});

test("Claude writes the brief [briefs.writer, briefs.done]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.written("about", { name: "Footer links", about: ABOUT });
  await project.written("done", { done: ["The footer has its new layout"], next: ["Add the contact page"] });
  await project.session("fix-footer");
  await claude("fix-footer").works("work on #12");
  await claude("fix-footer").stops("The layout is done. I looked at it twice.");
  await openBrief(cthux, "fix-footer");
  await expect(part(cthux, "So far")).toBeVisible();
  await expect(part(cthux, "What it's about")).toHaveCount(0);
  await claudeWrites(cthux);
  await expect(part(cthux, "What it's about")).toContainText(ABOUT);
  await claude("fix-footer").works("Go on");
  await claude("fix-footer").stops("Next is the contact page. Then I am done.");
  await expect(part(cthux, "Done").getByRole("listitem")).toHaveText(["The footer has its new layout"]);
  await expect(part(cthux, "Next").getByRole("listitem")).toHaveText(["Add the contact page"]);
  await expect(part(cthux, "So far")).toHaveCount(0);
});

const pull = (cthux: Cthux, session: string) => cthux.card(session).locator(".pull");

test("Claude creates a pull request [pr.card, pr.open]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.pulls([{ n: 21, title: "Add links to the footer" }]);
  await project.session("fix-footer");
  await claude("fix-footer").works("work on #12");
  await expect(issueOnCard(cthux, "fix-footer")).toHaveText("#12 Links in the footer");
  await expect(pull(cthux, "fix-footer")).toHaveCount(0);
  await claude("fix-footer").runs("gh pr create --fill", pullUrl(21));
  await expect(pull(cthux, "fix-footer")).toHaveText("PR #21");
  await claude("fix-footer").stops("The pull request is open.");
  await expect(cthux.row("fix-footer", "idle")).toBeVisible();
  await capture(cthux.card("fix-footer"), "pull-request");
  await pull(cthux, "fix-footer").click();
  expect(cthux.recorded().links).toEqual([pullUrl(21)]);
});

test("a pull request of the session's branch [pr.branch]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.pulls([], { n: 22, title: "Add links to the footer" });
  await project.session("fix-footer");
  await claude("fix-footer").works("Go");
  await claude("fix-footer").stops("Done.");
  await expect(cthux.row("fix-footer", "idle")).toBeVisible();
  await expect(pull(cthux, "fix-footer")).toHaveCount(0);
  await project.branch("footer");
  await claude("fix-footer").works("Go on");
  await claude("fix-footer").stops("Done.");
  await expect(pull(cthux, "fix-footer")).toHaveText("PR #22");
});

test("what became of a pull request [pr.states]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  await project.pulls([
    { n: 21, title: "One", draft: true },
    { n: 22, title: "Two", state: "MERGED" },
    { n: 23, title: "Three", state: "CLOSED" },
  ]);
  for (const [i, [name, n, says]] of ([["one", 21, "PR #21 draft"], ["two", 22, "PR #22 merged"], ["three", 23, "PR #23 closed"]] as const).entries()) {
    await project.session(name, { x: 0, y: i * 150 });
    await claude(name).runs("gh pr create --fill", pullUrl(n));
    await expect(pull(cthux, name)).toHaveText(says);
  }
});

test("a notification of the merge [pr.merged-notice]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, ALL);
  const footer = { n: 21, title: "Add links to the footer" };
  await project.pulls([footer]);
  await project.session("fix-footer");
  await claude("fix-footer").runs("gh pr create --fill", pullUrl(21));
  await expect(pull(cthux, "fix-footer")).toHaveAttribute("title", /Add links/);
  await cthux.focused(false);
  await project.pulls([{ ...footer, state: "MERGED" }]);
  // The end of a turn is one of the times when cthux asks GitHub.
  await claude("fix-footer").stops("Merged.");
  await expect.poll(() => cthux.recorded().notices).toEqual([{ title: "fix-footer: PR #21 is merged", body: "Add links to the footer" }]);
});

const CART: LinearIssue = { n: 12, title: "Links in the footer", mine: true, status: "Waiting for review" };
const TEAM: LinearIssue[] = [{ n: 14, title: "Search finds nothing", mine: false }, { n: 11, title: "New website", subs: [1, 3] }, CART];
const settingsDialog = (cthux: Cthux) => cthux.page.getByRole("dialog", { name: "Settings" });
const source = (cthux: Cthux) => cthux.page.getByRole("form", { name: "Issues of Website" });
const linearIssue = (cthux: Cthux, n: number) => list(cthux).getByRole("listitem").filter({ has: cthux.page.getByText(`WEB-${n}`, { exact: true }) });

/** The workspace Website with the issues of the team WEB. */
async function withLinear(cthux: Cthux) {
  const project = await Project.open(cthux, ALL);
  const linear = await Linear.with(cthux, TEAM);
  await linear.use(project.workspace);
  await expect(linearIssue(cthux, 12)).toBeVisible();
  return { project, linear };
}

async function dropLinear(cthux: Cthux, n: number, to: { x: number; y: number }) {
  await linearIssue(cthux, n).hover();
  await cthux.page.mouse.down();
  await cthux.page.mouse.move(to.x, to.y, { steps: 5 });
  await expect(cthux.page.locator(".drag-image")).toContainText(`WEB-${n}`);
  await cthux.page.mouse.up();
}

const middle = async (of: Locator) => {
  const box = (await of.boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

test("connect Linear and choose a team [linear.field, linear.connect, linear.choose, linear.choose-team, linear.list, linear.kept]", async ({ cthux }) => {
  await Project.open(cthux, ALL);
  await Linear.with(cthux, TEAM);
  await cthux.page.keyboard.press("Meta+,");
  const field = settingsDialog(cthux).getByLabel("Linear API key");
  await expect(field).toHaveAttribute("placeholder", "API key");
  await field.click();
  await cthux.page.keyboard.type(KEY);
  await button(settingsDialog(cthux), "Connect").click();
  await expect(settingsDialog(cthux)).toContainText("Connected as Robin Example, Example.");
  // Its ring would be cut off.
  await button(settingsDialog(cthux), "Disconnect").blur();
  await capture(settingsDialog(cthux).locator(".setting").filter({ hasText: "Linear" }), "linear-settings");
  await button(settingsDialog(cthux), "Close").click();

  const from = button(list(cthux), "Issues from GitHub");
  await expect(from).toHaveText("GitHub");
  await from.click();
  await source(cthux).getByRole("radio", { name: "Linear" }).click();
  await source(cthux).getByLabel("Team").selectOption({ label: "WEB · Website" });
  await capture(source(cthux), "linear-source");
  await button(source(cthux), "Save").click();
  await expect(source(cthux)).toHaveCount(0);
  await expect(button(list(cthux), "Issues from Linear WEB")).toHaveText("Linear WEB");
  await expect(linearIssue(cthux, 14)).toContainText("Search finds nothing");
  await expect(issue(cthux, 14)).toHaveCount(0);
  await cthux.reload();
  await cthux.workspace("Website").click();
  await expect(linearIssue(cthux, 14)).toBeVisible();
});

test("Linear for a folder without a repository [linear.use]", async ({ cthux }) => {
  await cthux.folder("notes");
  await cthux.invoke("create_workspace", { name: "Website", folder: "~/notes" });
  await cthux.workspace("Website").click();
  await expect(list(cthux)).toContainText("No GitHub repository in this folder.");
  await button(list(cthux), "Use Linear…").click();
  await expect(source(cthux)).toBeVisible();
});

test("yours come first [linear.mine]", async ({ cthux }) => {
  await withLinear(cthux);
  await expect(list(cthux).locator(".issue-num")).toHaveText(["WEB-12", "WEB-14", "WEB-11"]);
  await expect(linearIssue(cthux, 12).getByRole("img", { name: "Assigned to you" })).toBeVisible();
  await expect(list(cthux).getByRole("img", { name: "Assigned to you" })).toHaveCount(1);
  await expect(linearIssue(cthux, 11)).toContainText("1/3");
  await cthux.page.mouse.move(700, 700);
  await capture(list(cthux), "linear-list");
});

test("the status is below the number [linear.status]", async ({ cthux }) => {
  await withLinear(cthux);
  const status = (n: number) => linearIssue(cthux, n).locator(".issue-status");
  const cut = (of: Locator) => of.evaluate((e) => e.scrollWidth > e.clientWidth);
  await expect(status(14)).toHaveText("Todo");
  expect(await cut(status(14))).toBe(false);
  const number = (await linearIssue(cthux, 12).locator(".issue-num").boundingBox())!;
  const below = (await status(12).boundingBox())!;
  expect(below.y).toBeGreaterThanOrEqual(number.y + number.height - 1);
  expect(below.width).toBeLessThanOrEqual(number.width + 1);
  expect(await cut(status(12))).toBe(true);
  await expect(status(12)).toHaveAttribute("title", "Waiting for review");
});

test("start on an issue from Linear [linear.drop, linear.drop-canvas]", async ({ cthux }) => {
  const { project } = await withLinear(cthux);
  await project.session("fix-footer");
  await dropLinear(cthux, 12, await middle(cthux.card("fix-footer")));
  await expect.poll(() => project.typed("fix-footer")).toBe("work on linear issue WEB-12\n");
  await expect(issueOnCard(cthux, "fix-footer")).toContainText("WEB-12");
  const card = (await cthux.card("fix-footer").boundingBox())!;
  await dropLinear(cthux, 14, { x: card.x + card.width / 2, y: card.y + card.height + 150 });
  await expect(cthux.card("web-14")).toBeVisible();
  await expect.poll(() => project.prompt("web-14")).toBe("work on linear issue WEB-14");
});

test("cthux notices an issue from Linear [linear.phrase, linear.folder, linear.mention]", async ({ cthux, claude }) => {
  const { project } = await withLinear(cthux);
  await project.session("told");
  await claude("told").works("work on WEB-12");
  await expect(issueOnCard(cthux, "told")).toContainText("WEB-12");
  await cthux.folder("website/web-14-search");
  await project.session("placed", { cwd: "~/website/web-14-search" });
  await expect(issueOnCard(cthux, "placed")).toContainText("WEB-14");
  await project.session("asked");
  await claude("asked").works("Then look at WEB-11.");
  await openBrief(cthux, "asked");
  await expect(brief(cthux)).toContainText("Mentions WEB-11. Link it?");
});

test("a small key is no issue [linear.small]", async ({ cthux, claude }) => {
  const { project } = await withLinear(cthux);
  await project.session("asked");
  await claude("asked").works("Ask web-11 to wait, and look at WEB-14.");
  await openBrief(cthux, "asked");
  await expect(brief(cthux)).toContainText("Mentions WEB-14. Link it?");
});

test("back to GitHub [linear.change]", async ({ cthux, claude }) => {
  const { project } = await withLinear(cthux);
  await project.session("told");
  await claude("told").works("work on WEB-12");
  await expect(issueOnCard(cthux, "told")).toContainText("WEB-12");
  await button(list(cthux), "Issues from Linear WEB").click();
  await source(cthux).getByRole("radio", { name: "GitHub, by the folder's repository" }).click();
  await expect(source(cthux)).toContainText("1 session loses the link to its issue. It keeps running.");
  await button(source(cthux), "Save").click();
  await expect(issue(cthux, 12)).toBeVisible();
  await expect(cthux.card("told")).toBeVisible();
  await expect(issueOnCard(cthux, "told")).toHaveCount(0);
});

test("why there are no issues from Linear [linear.no-key, linear.refused, linear.team-gone]", async ({ cthux }) => {
  const { linear } = await withLinear(cthux);
  const refresh = button(list(cthux), "Refresh issues");
  await linear.refuses(true);
  await refresh.click();
  await expect(list(cthux)).toContainText("Linear doesn't accept the key any more. Enter a new one in Settings.");
  await linear.refuses(false);
  await linear.teamGone();
  await refresh.click();
  await expect(list(cthux)).toContainText("Linear doesn't show this team to you. Choose another one.");
  await cthux.invoke("disconnect_linear");
  await refresh.click();
  await expect(list(cthux)).toContainText("Connect Linear in Settings to see issues.");
  await button(list(cthux), "Open settings").click();
  await expect(settingsDialog(cthux)).toBeVisible();
});

test("sub-issues in Linear [linear.subs]", async ({ cthux }) => {
  const project = await Project.open(cthux, []);
  const linear = await Linear.with(cthux, [...TEAM, { n: 15, title: "Start page", parent: 11, status: "In Review" }]);
  await linear.use(project.workspace);
  await expect(linearIssue(cthux, 11)).toContainText("1/3");
  await dropLinear(cthux, 11, CANVAS);
  const dialog = chooser(cthux, "WEB-11");
  await expect(dialog.getByRole("listitem")).toHaveCount(1);
  await expect(dialog.getByRole("listitem")).toContainText("WEB-15 Start page");
  await expect(dialog.getByRole("listitem")).toContainText("In Review");
  await expect(dialog).toContainText("1 more is in another project.");
});
