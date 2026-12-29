import { writeFile } from "node:fs/promises";
import path from "node:path";
import { hideLegend } from "../support/canvas.ts";
import { capture } from "../support/capture.ts";
import { claudeSession, command, git, pair, panelOf, repository, row, terminal, toldText, writePage } from "../support/orchestrators.ts";
import { Project } from "../support/issues.ts";
import { expect, test, type ClaudePlayer, type Cthux } from "../support/test.ts";

const LOGIN = "Keep the old login page, or remove it?";
const COLOUR = "Which colour for the button?";
const EXPLAINED = "**The new login page works.** Two things are open:\n\n- the old page, `login-old.html`\n- the colour of the button";
const EXPLAINED_SHOWN = "The new login page works. Two things are open: the old page, login-old.html the colour of the button";
const WORK = "The new login page";
const STEPS = ["Open https://example.com/login", "Sign in with a wrong password", "Sign in as demo"];

const newSession = (cthux: Cthux) => cthux.page.getByRole("form", { name: "New session" });
const settings = (cthux: Cthux) => cthux.page.getByRole("form", { name: "Orchestrator" });
const waiting = (cthux: Cthux) => cthux.page.getByRole("region", { name: "Waiting for you" });
const bar = (cthux: Cthux, name: string) => cthux.card(name).getByRole("region", { name: "Open questions" });
const signoff = (cthux: Cthux) => cthux.page.getByRole("region", { name: "Signoff" });
const badge = (cthux: Cthux, name: string) => cthux.card(name).locator(".orchestrator-badge");
const toggle = (cthux: Cthux, name: string) => cthux.card(name).getByRole("button", { name: "Orchestrator", exact: true });
const answersBox = (cthux: Cthux) => settings(cthux).getByRole("checkbox", { name: "Answers its sessions' questions" });

test("a new orchestrator [orchestrator.new, orchestrator.only-claude, orchestrator.instructions, orchestrator.reset]", async ({ cthux }) => {
  await cthux.page.keyboard.press("Meta+t");
  const form = newSession(cthux);
  await form.getByLabel("Name").fill("lead");
  const box = form.getByRole("checkbox", { name: "Orchestrator" });
  await form.getByRole("radio", { name: "Shell" }).click();
  await expect(box).toHaveCount(0);
  await form.getByRole("radio", { name: "Claude" }).click();
  await box.check();
  const text = form.getByRole("textbox", { name: "Instructions" });
  await expect(text).not.toHaveValue("");
  const prefilled = await text.inputValue();
  await capture(form, "new-orchestrator");
  await text.fill("Something else.");
  await form.getByRole("button", { name: "Reset" }).click();
  await expect(text).toHaveValue(prefilled);
  await text.fill("Merge small changes first.");
  await form.getByRole("button", { name: "Create" }).click();
  await expect(badge(cthux, "lead")).toHaveText("◆ ORCHESTRATOR");
  await expect(row(cthux, "lead", "idle")).toBeVisible();
  const [{ id }] = await cthux.invoke<[{ id: string }]>("list_sessions");
  expect(await toldText(cthux, id)).toContain("Merge small changes first.");
});

test("a session becomes one and leads those below it [orchestrator.make, orchestrator.led-by]", async ({ cthux }) => {
  const lead = await claudeSession(cthux, "lead", { x: 0, y: 0 });
  await expect(badge(cthux, "lead")).toHaveCount(0);
  await expect(toggle(cthux, "lead")).toHaveText("◇");
  await toggle(cthux, "lead").click();
  await settings(cthux).getByRole("button", { name: "Make orchestrator" }).click();
  await expect(badge(cthux, "lead")).toHaveText("◆ ORCHESTRATOR");
  await claudeSession(cthux, "fix-login", { parent: lead, x: 0, y: 240 });
  await expect(cthux.card("fix-login").locator(".led-by")).toHaveText("↑ lead");
});

test("the picture of an orchestrator and its session [orchestrator.led-by]", async ({ cthux }) => {
  await pair(cthux);
  await expect(cthux.card("lead")).toBeInViewport({ ratio: 1 });
  await expect(cthux.card("fix-login")).toBeInViewport({ ratio: 1 });
  await capture(cthux.page.locator(".react-flow"), "orchestrator");
});

/** Issue 12 of the list, dragged onto the card of `lead`. */
async function dropOnLead(cthux: Cthux) {
  const issue = cthux.page.getByRole("region", { name: "Issues" }).getByText("Links in the footer");
  await issue.hover();
  await cthux.page.mouse.down();
  const to = (await cthux.card("lead").boundingBox())!;
  await cthux.page.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 5 });
  await expect(cthux.page.locator(".drag-image")).toHaveAttribute("data-new-session", "New child of lead");
  await cthux.page.mouse.up();
}

test("an issue for an orchestrator [orchestrator.issue-drop, orchestrator.issue-report, orchestrator.issue-taken]", async ({ cthux, claude }) => {
  const project = await Project.open(cthux, [{ n: 12, title: "Links in the footer" }]);
  await claudeSession(cthux, "lead", { workspace: project.workspace, orchestrator: true, x: 0, y: 0 }, "~/website");
  await claude("lead").works("Plan the week");
  await expect(row(cthux, "lead", "working")).toBeVisible();
  await dropOnLead(cthux);
  await expect(cthux.card("website-12").locator(".led-by")).toHaveText("↑ lead");
  await expect.poll(() => project.prompt("website-12")).toMatch(/^work on gh issue #12\./);
  expect(await project.prompt("website-12")).toContain('Your orchestrator in cthux is "lead". Before anything else, tell it in one message with SendMessage that you are connected');
  expect(await project.typed("lead")).toBe("");
  await dropOnLead(cthux);
  const dialog = cthux.page.getByRole("dialog");
  await expect(dialog).toContainText("website-12 is already working on #12");
  await dialog.getByRole("button", { name: "Show that session" }).click();
  await expect(row(cthux, "website-12")).toHaveAttribute("aria-current", "true");
  await expect(cthux.page.locator(".sess")).toHaveCount(2);
  await dropOnLead(cthux);
  await dialog.getByRole("button", { name: "New child anyway" }).click();
  await expect(cthux.page.locator(".sess")).toHaveCount(3);
});

test("each session asks you [orchestrator.you-decide]", async ({ cthux }) => {
  await cthux.page.keyboard.press("Meta+t");
  await newSession(cthux).getByRole("checkbox", { name: "Orchestrator" }).check();
  await expect(newSession(cthux).getByRole("checkbox", { name: "Answers its sessions' questions" })).not.toBeChecked();
  await cthux.page.keyboard.press("Escape");
  const { lead, child } = await pair(cthux);
  expect(await toldText(cthux, child)).toContain('commits, pushes and opening the pull request, ask the user, here in this session, and not "lead".');
  expect(await toldText(cthux, lead)).toContain("the user has not authorised you to decide for the sessions below you");
});

test("the orchestrator decides [orchestrator.decides, orchestrator.stays-yours]", async ({ cthux }) => {
  const { lead, child } = await pair(cthux, true);
  const told = await toldText(cthux, child);
  expect(told).toContain("on: the design, the worktree or branch, commits, pushes and opening the pull request.");
  expect(told).toContain('For these, ask "lead" with SendMessage instead of the user');
  expect(told).toContain("merging, installing and restarting are not yours to do, and Claude Code's permission prompts still go to the user.");
  expect(await toldText(cthux, lead)).toContain("The user has authorised you to decide for the sessions below you");
});

test("the sentence for auto mode [orchestrator.auto-mode]", async ({ cthux }) => {
  await pair(cthux);
  await toggle(cthux, "lead").click();
  const sentence = "Decide for your child sessions on design, commits and pushes, and answer them.";
  await expect(settings(cthux).getByText(sentence)).toHaveCount(0);
  await answersBox(cthux).check();
  await expect(settings(cthux).getByText(sentence)).toBeVisible();
  await settings(cthux).getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => cthux.recorded().copied).toEqual([sentence]);
});

test("what a change needs a restart for [orchestrator.edit, orchestrator.restart-line]", async ({ cthux }) => {
  const { lead, child } = await pair(cthux);
  await expect(toggle(cthux, "lead")).toHaveText("◆");
  await expect(cthux.page.locator(".restart-line")).toHaveCount(0);
  await toggle(cthux, "lead").click();
  await answersBox(cthux).check();
  await settings(cthux).getByRole("textbox", { name: "Instructions" }).fill("Merge small changes first.");
  await settings(cthux).getByRole("button", { name: "Save" }).click();
  await expect(settings(cthux)).toHaveCount(0);
  await expect(cthux.card("fix-login").locator(".restart-line")).toHaveText("Restart to let lead decide");
  await expect(cthux.card("lead").locator(".restart-line")).toHaveText("Restart to answer its sessions' questions and use its new instructions");
  expect(await toldText(cthux, lead)).toContain("Merge small changes first.");
  expect(await toldText(cthux, child)).toContain('ask "lead" with SendMessage instead of the user');
});

test("an orchestrator no more [orchestrator.stop, orchestrator.still-decides]", async ({ cthux }) => {
  await pair(cthux, true);
  await toggle(cthux, "lead").click();
  await expect(settings(cthux)).toContainText("Until they restart, lead can still decide for: fix-login.");
  await settings(cthux).getByRole("button", { name: "Stop being orchestrator" }).click();
  await expect(badge(cthux, "lead")).toHaveCount(0);
  await expect(toggle(cthux, "lead")).toHaveText("◇");
});

test("each question is a row [questions.told, questions.separate, questions.writing]", async ({ cthux, claude }) => {
  const { lead, child } = await pair(cthux);
  for (const id of [lead, child]) expect(await toldText(cthux, id)).toContain('register each question on its own before you end your turn, with `cthux ask "QUESTION"`');
  await claude("fix-login").works("Fix the login");
  await command(cthux, child, "ask", LOGIN);
  await command(cthux, child, "ask", COLOUR);
  const rows = waiting(cthux).locator(".wait-row");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText(LOGIN);
  await expect(rows.nth(1)).toContainText(COLOUR);
  await expect(rows.locator(".wait-time")).toHaveText(["still writing", "still writing"]);
  const count = waiting(cthux).locator(".waiting-head .ws-badge");
  await expect(count).toHaveCount(0);
  await claude("fix-login").stops("I have two questions.");
  await expect(count).toHaveText("2");
  await expect(rows.filter({ hasText: "still writing" })).toHaveCount(0);
});

test("an orchestrator asks about a session [questions.passed-on, questions.panel, questions.answers-asker]", async ({ cthux }) => {
  const { lead, child } = await pair(cthux);
  await command(cthux, lead, "ask", "--for", "fix-login", "Merge the login today?");
  await command(cthux, child, "ask", LOGIN);
  const groups = waiting(cthux).locator(".wait-groups > li");
  await expect(groups).toHaveCount(1);
  await expect(groups.locator(".wait-name")).toHaveText("fix-login");
  const passedOn = waiting(cthux).locator(".wait-row", { hasText: "Merge the login today?" });
  await expect(passedOn).toContainText("asked by lead");
  await expect(waiting(cthux).locator(".wait-row", { hasText: LOGIN })).not.toContainText("asked by");
  await capture(waiting(cthux), "registered-questions");
  await passedOn.getByRole("button", { name: "Merge the login today?" }).first().click();
  const panel = panelOf(cthux, "fix-login");
  await expect(panel).toBeVisible();
  await expect(cthux.page.locator(".term-host")).toHaveCount(0);
  const from = panel.getByRole("region", { name: "Questions from lead" });
  await expect(from).toContainText("asked by lead");
  await from.getByLabel("Answer: Merge the login today?").fill("Tomorrow");
  await from.getByRole("button", { name: "Send" }).click();
  await expect(passedOn).toHaveCount(0);
  await expect(waiting(cthux).locator(".wait-row", { hasText: LOGIN })).toBeVisible();
  await row(cthux, "lead").click();
  await expect(terminal(cthux, "lead")).toContainText("Answer to question 1 (Merge the login today?): Tomorrow");
});

/** `fix-login` has asked two questions, and its panel is open. */
async function asked(cthux: Cthux, claude: (name: string) => ClaudePlayer) {
  const { child } = await pair(cthux);
  await claude("fix-login").works("Fix the login");
  await command(cthux, child, "ask", LOGIN);
  await command(cthux, child, "ask", COLOUR);
  await claude("fix-login").stops(EXPLAINED);
  await waiting(cthux).getByRole("button", { name: LOGIN }).first().click();
  await expect(panelOf(cthux, "fix-login")).toBeVisible();
  return child;
}

for (const how of ["the button", "⌘↩"] as const) {
  test(`answered in the panel with ${how} [questions.context, questions.some, questions.send, questions.typed, questions.stays-open]`, async ({ cthux, claude }) => {
    const child = await asked(cthux, claude);
    const panel = panelOf(cthux, "fix-login");
    await expect(panel.getByRole("region", { name: "Message" })).toHaveText(EXPLAINED_SHOWN);
    await panel.getByLabel(`Answer: ${LOGIN}`).fill("Remove it");
    if (how === "⌘↩") await cthux.page.keyboard.press("Meta+Enter");
    else {
      await capture(panel, "question-panel");
      await panel.getByRole("button", { name: "Send" }).click();
    }
    await expect(waiting(cthux).locator(".wait-row")).toHaveCount(1);
    expect(await command(cthux, child, "questions")).not.toContain(LOGIN);
    await claude("fix-login").works("Answer to question 1");
    await expect(panel).toContainText("fix-login is working…");
    await command(cthux, child, "answered", "2");
    await command(cthux, child, "ask", "And the logo?");
    await claude("fix-login").stops("The old page is gone. The logo is grey.");
    await expect(panel.getByRole("region", { name: "Message" })).toHaveText("The old page is gone. The logo is grey.");
    await expect(panel.getByLabel("Answer: And the logo?")).toBeEnabled();
    await panel.getByRole("button", { name: "Close panel" }).click();
    await cthux.row("fix-login").click();
    await expect(terminal(cthux, "fix-login")).toContainText(`Answer to question 1 (${LOGIN}): Remove it`);
  });
}

test("Claude's formatting [questions.formatted]", async ({ cthux, claude }) => {
  const { child } = await pair(cthux);
  await claude("fix-login").works("Fix the login");
  await command(cthux, child, "ask", LOGIN);
  const code = `npm run ${"x".repeat(200)}`;
  await claude("fix-login").stops(`I looked at it.\n\n**Two ways:**\n\n- keep \`login.html\`\n- remove it\n\n\`\`\`\n${code}\n\`\`\`\n\n| Way | Work |\n|---|---|\n| keep | none |`);
  await waiting(cthux).getByRole("button", { name: LOGIN }).first().click();
  const message = panelOf(cthux, "fix-login").getByRole("region", { name: "Message" });
  await expect(message.locator("strong")).toHaveText("Two ways:");
  await expect(message.locator("li")).toHaveText(["keep login.html", "remove it"]);
  await expect(message.locator("li code")).toBeVisible();
  await expect(message.locator("table")).toBeVisible();
  await expect(message.locator("li").first()).toHaveCSS("display", "list-item");
  await expect(message.locator("p").nth(1)).toHaveCSS("margin-top", "8px");
  const wider = (el: Element) => el.scrollWidth > el.clientWidth;
  expect(await message.evaluate(wider)).toBe(false);
  expect(await message.locator("pre").evaluate(wider)).toBe(true);
});

for (const [host, text, links] of [
  ["github.com", "Merge #12?", { "#12": "https://github.com/example/website/issues/12" }],
  ["gitlab.example.com", "Merge !12 for #7?", { "!12": "https://gitlab.example.com/example/website/-/merge_requests/12", "#7": "https://gitlab.example.com/example/website/-/issues/7" }],
] as const) {
  test(`numbers on ${host} [questions.links, questions.numbers, questions.merge-requests]`, async ({ cthux, claude }) => {
    await repository(cthux);
    await git(cthux, "website", "remote", "add", "origin", `git@${host}:example/website.git`);
    const id = await claudeSession(cthux, "fix-login", {}, "~/login");
    await claude("fix-login").works("Fix the login");
    await command(cthux, id, "ask", text);
    await claude("fix-login").stops("It is at https://example.com/login now.");
    await waiting(cthux).getByRole("button", { name: text }).first().click();
    const panel = panelOf(cthux, "fix-login");
    await panel.getByRole("button", { name: "https://example.com/login" }).click();
    for (const number of Object.keys(links)) await panel.getByRole("button", { name: number, exact: true }).click();
    await expect.poll(() => cthux.recorded().links).toEqual(["https://example.com/login", ...Object.values(links)]);
  });
}

test("the answer waits for unsent text [questions.unsent, questions.draft, questions.terminal]", async ({ cthux, claude }) => {
  await asked(cthux, claude);
  const panel = panelOf(cthux, "fix-login");
  await panel.getByRole("button", { name: "terminal" }).click();
  await expect(cthux.card("fix-login").locator(".term-host :focus")).toBeAttached();
  await cthux.typeInTerminal("wait");
  await expect(terminal(cthux, "fix-login")).toContainText("wait");
  await waiting(cthux).getByRole("button", { name: LOGIN }).first().click();
  await panel.getByLabel(`Answer: ${LOGIN}`).fill("Remove it");
  await panel.getByRole("button", { name: "Send" }).click();
  await expect(panel.getByRole("alert")).toContainText("You typed something in fix-login that isn't sent yet.");
  await expect(terminal(cthux, "fix-login")).not.toContainText("Remove it");
  await panel.getByRole("button", { name: "Close panel" }).click();
  await waiting(cthux).getByRole("button", { name: LOGIN }).first().click();
  await expect(panel.getByLabel(`Answer: ${LOGIN}`)).toHaveValue("Remove it");
});

test("replies and what is left [questions.bar, questions.replied, questions.left-open, questions.tick]", async ({ cthux, claude }) => {
  const { child } = await pair(cthux);
  await claude("fix-login").says("Claude is working on the login.");
  await command(cthux, child, "ask", LOGIN);
  await command(cthux, child, "ask", COLOUR);
  await cthux.row("fix-login").click();
  const rows = bar(cthux, "fix-login").getByRole("listitem");
  await expect(rows.locator(".asked-number")).toHaveText(["1", "2"]);
  await expect(rows.locator(".asked-text")).toHaveText([LOGIN, COLOUR]);
  await expect(terminal(cthux, "fix-login")).toContainText("Claude is working on the login.");
  await hideLegend(cthux);
  await capture(cthux.card("fix-login"), "question-bar");
  await rows.nth(1).getByRole("button", { name: COLOUR }).first().click();
  await expect(panelOf(cthux, "fix-login").getByLabel(`Answer: ${COLOUR}`)).toBeVisible();
  await panelOf(cthux, "fix-login").getByRole("button", { name: "Close panel" }).click();
  await claude("fix-login").works("1: remove it");
  const list = waiting(cthux).locator(".wait-row");
  await expect(list.locator(".wait-time")).toHaveText(["replied", "replied"]);
  await command(cthux, child, "answered", "1");
  await claude("fix-login").stops("The old page is gone.");
  await expect(list).toHaveCount(1);
  await expect(list).toContainText(COLOUR);
  await expect(list).not.toContainText("replied");
  await expect(waiting(cthux).locator(".waiting-head .ws-badge")).toHaveText("1");
  await list.getByRole("button", { name: `Answered: ${COLOUR}` }).click();
  await expect(cthux.page.getByRole("region", { name: "Waiting for you" })).toContainText("Nothing is waiting for you");
  expect(await command(cthux, child, "questions")).toBe("No open questions.\n");
});

/** The dialog in the open panel of `fix-login`, once its buttons take a click. */
async function dialog(cthux: Cthux, name: string) {
  const block = panelOf(cthux, "fix-login").getByRole("region", { name });
  await expect(block.getByRole("button", { name: "Answer in the terminal" })).toHaveAttribute("aria-disabled", "false");
  return block;
}

const COMMAND = "npm run build &&\n  npm run deploy -- --to test";
const PERMISSION = { command: COMMAND, description: "Build the page and put it on the test server" };

test("a permission [dialogs.permission, dialogs.said, dialogs.allow]", async ({ cthux, claude }) => {
  await pair(cthux);
  const player = claude("fix-login");
  await player.works("Fix the login");
  const said = { type: "assistant", message: { content: [{ type: "text", text: "The new page is done. I'd like to put it on the test server, so that you can try it." }] } };
  const transcript = path.join(cthux.home, "transcript.jsonl");
  await writeFile(transcript, `${JSON.stringify(said)}\n`);
  await player.wants("Bash", PERMISSION, { transcript_path: transcript });
  await cthux.page.keyboard.press("Meta+j");
  const block = await dialog(cthux, "Wants to use Bash");
  await expect(block.locator("pre")).toHaveText(COMMAND);
  await expect(block).toContainText(PERMISSION.description);
  await expect(block.getByRole("region", { name: "Message" })).toContainText("The new page is done.");
  await capture(panelOf(cthux, "fix-login"), "permission-panel");
  await block.getByRole("button", { name: "Allow" }).click();
  expect(await player.decided()).toEqual({ behavior: "allow" });
  await expect(block).toHaveCount(0);
  await expect(waiting(cthux)).toContainText("Nothing is waiting for you");
});

test("a long command [dialogs.read-first]", async ({ cthux, claude }) => {
  await pair(cthux);
  const command = `${Array.from({ length: 60 }, (_, i) => `echo ${i}`).join("\n")}\nrm -r old-login`;
  await claude("fix-login").wants("Bash", { command });
  await cthux.page.keyboard.press("Meta+j");
  const block = await dialog(cthux, "Wants to use Bash");
  await expect(block.getByRole("button", { name: "Allow" })).toBeDisabled();
  await expect(block).toContainText("Scroll down to read the rest.");
  await block.locator("pre").hover();
  await cthux.page.mouse.wheel(0, 5000);
  await expect(block.getByRole("button", { name: "Allow" })).toBeEnabled();
});

test("a permission denied [dialogs.deny]", async ({ cthux, claude }) => {
  await pair(cthux);
  await claude("fix-login").wants("Edit", { file_path: "/website/login.css", old_string: "grey", new_string: "red" });
  await cthux.page.keyboard.press("Meta+j");
  const block = await dialog(cthux, "Wants to use Edit");
  await expect(block.locator(".diff-line")).toHaveText(["- grey", "+ red"]);
  await block.getByLabel("Why not?").fill("Green, please");
  await block.getByRole("button", { name: "Deny" }).click();
  expect(await claude("fix-login").decided()).toEqual({ behavior: "deny", message: "Green, please" });
});

test("a choice [dialogs.choose, dialogs.own-words]", async ({ cthux, claude }) => {
  await pair(cthux);
  const player = claude("fix-login");
  await player.asks(COLOUR, ["Green, as on the other pages", "Grey"]);
  await cthux.page.keyboard.press("Meta+j");
  const block = await dialog(cthux, "Asks you to choose");
  await expect(block.getByRole("button", { name: "Send" })).toBeDisabled();
  await capture(panelOf(cthux, "fix-login"), "choice-panel");
  await block.getByRole("radio", { name: "Grey" }).check();
  await block.getByRole("button", { name: "Send" }).click();
  expect(await player.decided()).toMatchObject({ updatedInput: { answers: { [COLOUR]: "Grey" } } });
  await player.asks(COLOUR, ["Green", "Grey"]);
  await (await dialog(cthux, "Asks you to choose")).getByLabel(`Something else: ${COLOUR}`).fill("Blue");
  await block.getByRole("button", { name: "Send" }).click();
  expect(await player.decided()).toMatchObject({ updatedInput: { answers: { [COLOUR]: "Blue" } } });
});

test("one after the other [dialogs.several]", async ({ cthux, claude }) => {
  await pair(cthux);
  const player = claude("fix-login");
  await player.wants("Bash", { command: "ls" });
  await player.wants("Bash", { command: "rm -r old-login" }, { agent_id: "a1" });
  await cthux.page.keyboard.press("Meta+j");
  const allow = panelOf(cthux, "fix-login").getByRole("button", { name: "Allow" });
  await expect(allow).toHaveCount(2);
  await expect(allow.first()).toHaveAttribute("aria-disabled", "false");
  await allow.first().click();
  await expect(allow).toHaveCount(1);
  await allow.first().dispatchEvent("click");
  await expect(allow).toHaveAttribute("aria-disabled", "false");
  // The one from the background: nothing was decided on it yet.
  await expect(panelOf(cthux, "fix-login").locator("pre")).toHaveText("rm -r old-login");
  await allow.click();
  expect(await player.decided()).toEqual({ behavior: "allow" });
});

test("in the terminal [dialogs.terminal-first, dialogs.terminal]", async ({ cthux, claude }) => {
  await pair(cthux);
  const player = claude("fix-login");
  await player.wants("Bash", { command: "ls" });
  await cthux.page.keyboard.press("Meta+j");
  await dialog(cthux, "Wants to use Bash");
  await player.runs("ls", "login.html");
  await expect(panelOf(cthux, "fix-login").locator(".dialog-block")).toHaveCount(0);
  expect(await player.decided()).toBeNull();
  await player.wants("Bash", { command: "pwd" });
  await (await dialog(cthux, "Wants to use Bash")).getByRole("button", { name: "Answer in the terminal" }).click();
  await expect(cthux.card("fix-login").locator(".term-host :focus")).toBeAttached();
  await expect(panelOf(cthux, "fix-login")).toHaveCount(0);
  expect(await player.decided()).toBeNull();
});

test.describe("without the app", () => {
  test.use({ env: { CTHUX_APP_GONE_MS: "500" } });

  test("a background agent's dialog moves on [dialogs.background, dialogs.app-closed]", async ({ cthux, claude }) => {
    await pair(cthux);
    const player = claude("fix-login");
    await player.wants("Bash", { command: "ls" }, { agent_id: "a1" });
    await player.stops("It works in the background.", 1);
    await expect(row(cthux, "fix-login", "needs you")).toBeVisible();
    await cthux.page.keyboard.press("Meta+j");
    await expect(await dialog(cthux, "Wants to use Bash")).toContainText("from a background agent");
    await cthux.page.goto("about:blank");
    expect(await player.decided()).toBeNull();
  });
});

test("only in the terminal [dialogs.plan, dialogs.too-long]", async ({ cthux, claude }) => {
  await pair(cthux);
  const player = claude("fix-login");
  await player.wants("ExitPlanMode", { plan: "1. A new page" });
  expect(await player.decided()).toBeNull();
  await cthux.page.keyboard.press("Meta+j");
  const panel = panelOf(cthux, "fix-login");
  await expect(panel).toContainText("Needs you in the terminal");
  await expect(panel.getByRole("button", { name: "Allow" })).toHaveCount(0);
  await player.wants("Write", { file_path: "/website/all.html", content: "x".repeat(1_100_000) });
  const block = await dialog(cthux, "Wants to use Write");
  await expect(block).toContainText("Too long to show in full.");
  await expect(block.getByRole("button")).toHaveText(["Answer in the terminal"]);
});

/** `fix-login` with work to try, and its signoff card open. */
async function ready(cthux: Cthux) {
  const { child } = await pair(cthux);
  await command(cthux, child, "ready", WORK, ...STEPS);
  await waiting(cthux).getByRole("button", { name: `Ready to try: ${WORK}` }).click();
  await expect(signoff(cthux).getByRole("heading")).toHaveText(`Ready to try: ${WORK}`);
  return child;
}

test("work to try [signoff.row, signoff.steps, signoff.link]", async ({ cthux }) => {
  await ready(cthux);
  const card = signoff(cthux);
  await expect(card.getByRole("listitem")).toHaveText(STEPS);
  await card.getByRole("checkbox", { name: `Tried: ${STEPS[0]}` }).check();
  await capture(panelOf(cthux, "fix-login"), "signoff-panel");
  await card.getByLabel("What isn't right?").fill("The button is grey");
  await panelOf(cthux, "fix-login").getByRole("button", { name: "Close panel" }).click();
  await expect(card).toHaveCount(0);
  await waiting(cthux).getByRole("button", { name: `Ready to try: ${WORK}` }).click();
  await expect(card.getByRole("checkbox").nth(0)).toBeChecked();
  await expect(card.getByRole("checkbox").nth(1)).not.toBeChecked();
  await expect(card.getByLabel("What isn't right?")).toHaveValue("The button is grey");
  await card.getByRole("button", { name: "https://example.com/login" }).click();
  await expect.poll(() => cthux.recorded().links).toEqual(["https://example.com/login"]);
});

test("approved [signoff.approve, signoff.typed]", async ({ cthux }) => {
  await ready(cthux);
  await signoff(cthux).getByRole("button", { name: "Approve" }).click();
  await expect(signoff(cthux)).toHaveCount(0);
  await expect(waiting(cthux)).toContainText("Nothing is waiting for you");
  await cthux.row("fix-login").click();
  await expect(terminal(cthux, "fix-login")).toContainText(`Signoff: approved. ${WORK}`);
});

for (const how of ["the button", "⌘↩"] as const) {
  test(`sent back with ${how} [signoff.send-back, signoff.typed]`, async ({ cthux }) => {
    await ready(cthux);
    await expect(signoff(cthux).getByRole("button", { name: "Send back" })).toBeDisabled();
    await signoff(cthux).getByLabel("What isn't right?").fill("The button is grey");
    if (how === "⌘↩") await cthux.page.keyboard.press("Meta+Enter");
    else await signoff(cthux).getByRole("button", { name: "Send back" }).click();
    await expect(signoff(cthux)).toHaveCount(0);
    await expect(waiting(cthux)).toContainText("Nothing is waiting for you");
    await cthux.row("fix-login").click();
    await expect(terminal(cthux, "fix-login")).toContainText(`Signoff: sent back. ${WORK} — The button is grey`);
  });
}

test("unsent text comes first [signoff.unsent]", async ({ cthux }) => {
  const child = await ready(cthux);
  await cthux.row("fix-login").click();
  await cthux.typeInTerminal("wait");
  await expect(terminal(cthux, "fix-login")).toContainText("wait");
  await signoff(cthux).getByRole("button", { name: "Approve" }).click();
  await expect(signoff(cthux).getByRole("alert")).toContainText("You typed something in fix-login that isn't sent yet.");
  await expect(terminal(cthux, "fix-login")).not.toContainText("Signoff");
  expect(await command(cthux, child, "questions")).toContain(WORK);
});

test("from the terminal, and without a verdict [signoff.bar, signoff.dismiss]", async ({ cthux }) => {
  const child = await ready(cthux);
  await panelOf(cthux, "fix-login").getByRole("button", { name: "Close panel" }).click();
  await cthux.row("fix-login").click();
  await bar(cthux, "fix-login").getByRole("button", { name: `Try it: ${WORK}` }).click();
  await expect(signoff(cthux).getByRole("heading")).toHaveText(`Ready to try: ${WORK}`);
  await signoff(cthux).getByRole("button", { name: "Dismiss" }).click();
  await expect(signoff(cthux)).toHaveCount(0);
  await expect(waiting(cthux)).toContainText("Nothing is waiting for you");
  await expect(terminal(cthux, "fix-login")).not.toContainText("Signoff");
  expect(await command(cthux, child, "questions")).toBe("No open questions.\n");
});

test.describe("conflicts", () => {
  // It looks for conflicts all the time, not twice a minute.
  test.use({ env: { CTHUX_CLASHES_MS: "200", CTHUX_CLASH_LASTS_MS: "500" } });

  const line = (cthux: Cthux) => cthux.page.locator(".edge-count.clash");
  const files = (cthux: Cthux) => cthux.page.getByRole("complementary", { name: "Conflict" });
  /** Both change the third line. */
  const conflict = async (cthux: Cthux) => {
    await writePage(cthux, "login", { 2: "one, for the login" });
    await writePage(cthux, "docs", { 2: "one, for the docs" });
  };

  test("a line between two sessions [conflicts.line, conflicts.files, conflicts.uncommitted, conflicts.gone, conflicts.untouched]", async ({ cthux }) => {
    await repository(cthux);
    await claudeSession(cthux, "fix-login", { x: -150, y: 0 }, "~/login");
    await claudeSession(cthux, "write-docs", { x: 150, y: 0 }, "~/docs");
    await conflict(cthux);
    const status = () => Promise.all(["login", "docs"].flatMap((at) => [git(cthux, at, "status", "--porcelain"), git(cthux, at, "log", "--format=%H"), cthux.read(`${at}/page.txt`)]));
    const before = await status();
    expect(before[0]).toBe(" M page.txt\n");
    await expect(line(cthux)).toHaveText("⚡ 1 file");
    // Without the list, which names the two in random order (#156).
    await capture(cthux.page.locator(".react-flow"), "conflict");
    await line(cthux).click();
    await expect(files(cthux).getByRole("listitem")).toHaveText(["page.txt"]);
    expect(await status()).toEqual(before);
    await writePage(cthux, "docs");
    await expect(line(cthux)).toHaveCount(0);
    await expect(files(cthux)).toContainText("They don't conflict any more.");
  });

  test("changes in different places [conflicts.separate]", async ({ cthux }) => {
    await repository(cthux);
    await claudeSession(cthux, "fix-login", { x: 0, y: 0 }, "~/login");
    await claudeSession(cthux, "write-docs", { x: 0, y: 260 }, "~/docs");
    // First a conflict, or no line would only mean that it hasn't looked yet.
    await conflict(cthux);
    await expect(line(cthux)).toHaveCount(1);
    await writePage(cthux, "docs", { 8: "Goodbye, docs" });
    await expect(line(cthux)).toHaveCount(0);
    // It has looked at these changes by then, and goes on.
    await cthux.page.waitForTimeout(1000);
    await expect(line(cthux)).toHaveCount(0);
  });

  test("a session in another workspace [conflicts.elsewhere]", async ({ cthux }) => {
    await repository(cthux);
    const { id } = await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~/website" });
    await claudeSession(cthux, "fix-login", { x: 0, y: 0 }, "~/login");
    await claudeSession(cthux, "write-docs", { workspace: id, x: 0, y: 0 }, "~/docs");
    await conflict(cthux);
    const there = cthux.card("fix-login").getByRole("button", { name: "⚡ write-docs" });
    await expect(there).toBeVisible();
    await expect(line(cthux)).toHaveCount(0);
    await there.click();
    await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
    await expect(cthux.row("write-docs")).toHaveAttribute("aria-current", "true");
  });

  test("the orchestrator is told [conflicts.told, conflicts.not-while-used]", async ({ cthux }) => {
    test.setTimeout(60_000);
    await repository(cthux);
    const parent = await claudeSession(cthux, "lead", { orchestrator: true, x: 0, y: 0 });
    await claudeSession(cthux, "fix-login", { parent, x: -150, y: 260 }, "~/login");
    await claudeSession(cthux, "write-docs", { parent, x: 150, y: 260 }, "~/docs");
    await row(cthux, "lead").click();
    await cthux.typeInTerminal("hello\n");
    await expect(terminal(cthux, "lead")).toContainText("hello");
    await cthux.focused(true);
    await conflict(cthux);
    await expect(line(cthux)).toHaveCount(1);
    const notice = "cthux: fix-login and write-docs would conflict in page.txt. Decide who goes first, and tell them.";
    // Long enough for it to be due several times over.
    await cthux.page.waitForTimeout(3000);
    await expect(terminal(cthux, "lead")).not.toContainText("cthux:");
    await cthux.focused(false);
    // cthux tries again every ten seconds.
    await expect(terminal(cthux, "lead")).toContainText(notice, { timeout: 20_000 });
    await cthux.page.waitForTimeout(3000);
    expect((await terminal(cthux, "lead").textContent())!.split("cthux:")).toHaveLength(2);
  });
});
