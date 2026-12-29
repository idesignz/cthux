import { capture } from "../support/capture.ts";
import { cardCount, clickLine, history, lineCount, lineTo, sameTimes, writes, type Claudes } from "../support/messages.ts";
import { expect, test, type Cthux } from "../support/test.ts";

const TASK = "Please fix the login.\nIt fails when the password has a space.";
const ANSWER = "The login works again.\n\nPasswords with a space are accepted, and there is a test for it.";

const create = async (cthux: Cthux, name: string, more: object = {}) =>
  (await cthux.invoke<{ id: string }>("create_session", { name, agent: "claude", cwd: "~", ...more })).id;

/** `lead` with `fix-login` and `write-docs` below it. */
async function team(cthux: Cthux, claude: Claudes) {
  const parent = await create(cthux, "lead", { x: 0, y: 0 });
  await create(cthux, "fix-login", { parent, x: -180, y: 260 });
  await create(cthux, "write-docs", { parent, x: 180, y: 260 });
  for (const name of ["lead", "fix-login", "write-docs"]) {
    await claude(name).says("Claude is ready.");
    await expect(cthux.row(name, "idle")).toBeVisible();
    await expect(cthux.card(name)).toBeInViewport({ ratio: 1 });
  }
}

const faint = (cthux: Cthux) => cthux.page.locator('.react-flow__edge[data-id^="ghost:"]');
const texts = (cthux: Cthux) => history(cthux).locator(".msg-text");

test("both cards say it [messages.activity]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await writes(claude, "lead", "fix-login", TASK);
  await expect(cthux.card("lead").locator(".node-activity")).toHaveText("message to fix-login");
  await expect(cthux.card("fix-login").locator(".node-activity")).toHaveText("message from lead");
});

test("a dot runs to the one that gets the message [messages.dot]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  const dot = cthux.page.locator(".msg-pulse");
  // The page's time stands still, so the dot stays.
  const start = Date.now();
  await cthux.page.clock.setFixedTime(start);
  /** How high the dot is as it sets out, and as it arrives. */
  const run = () =>
    dot.evaluate((el) => {
      const svg = (el as SVGElement).ownerSVGElement!;
      const began = el.querySelector("animateMotion")!.getStartTime();
      svg.pauseAnimations();
      return [0.01, 1.19].map((t) => {
        svg.setCurrentTime(began + t);
        const b = el.getBoundingClientRect();
        return b.y + b.height / 2;
      }) as [number, number];
    });
  const lead = (await cthux.card("lead").boundingBox())!;
  const [top, bottom] = [lead.y + lead.height, (await cthux.card("fix-login").boundingBox())!.y];
  const near = (a: number, b: number) => expect(Math.abs(a - b)).toBeLessThan((bottom - top) / 4);
  await claude("lead").sends("fix-login", TASK);
  await expect(dot).toHaveCount(1);
  const down = await run();
  near(down[0], top);
  near(down[1], bottom);
  await cthux.page.clock.setFixedTime(start + 60_000);
  await expect(dot).toHaveCount(0);

  await cthux.page.clock.setFixedTime(start);
  await claude("fix-login").sends("lead", ANSWER);
  await expect(dot).toHaveCount(1);
  const up = await run();
  near(up[0], bottom);
  near(up[1], top);
});

test("they look at each other [messages.glance]", async ({ cthux, claude }) => {
  // The other tests ask for less motion.
  await cthux.page.emulateMedia({ reducedMotion: "no-preference" });
  await team(cthux, claude);
  const start = Date.now();
  await cthux.page.clock.setFixedTime(start);
  await claude("lead").works("Hand out the work");
  await claude("fix-login").works("Wait for work");
  /** How far down the eye looks; 0: straight ahead. */
  const down = (name: string) => cthux.card(name).locator(".eye.working .pupil").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).f);
  await expect.poll(() => down("lead")).toBe(0);
  await expect.poll(() => down("fix-login")).toBe(0);
  await claude("lead").sends("fix-login", TASK);
  await expect.poll(() => down("lead")).toBeGreaterThan(1);
  await expect.poll(() => down("fix-login")).toBeLessThan(-1);
  await cthux.page.clock.setFixedTime(start + 60_000);
  await expect.poll(() => down("lead")).toBe(0);
  await expect.poll(() => down("fix-login")).toBe(0);
});

test("how many, and when [messages.count, messages.date]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await cthux.page.clock.install();
  await cthux.reload();
  await expect(cthux.card("fix-login")).toBeVisible();
  const count = lineCount(cthux, "lead", "fix-login");
  await expect(count).toHaveCount(0);
  const clock = () => cthux.page.evaluate(() => new Date().toTimeString().slice(0, 5));
  await writes(claude, "lead", "fix-login", TASK);
  await expect(count).toHaveText(/^✉ 1 · \d\d:\d\d$/);
  const [at, card] = [(await count.boundingBox())!, (await cthux.card("fix-login").boundingBox())!];
  expect(at.y).toBeLessThan(card.y);
  expect(card.y - (at.y + at.height)).toBeLessThan(at.height * 2);
  const before = await clock();
  await writes(claude, "fix-login", "lead", ANSWER);
  await expect(count).toHaveText(/^✉ 2 · \d\d:\d\d$/);
  expect([before, await clock()]).toContain((await count.textContent())!.slice(-5));
  await expect(lineCount(cthux, "lead", "write-docs")).toHaveCount(0);

  const today = await cthux.page.evaluate(() => `${new Date().getDate()} ${new Date().toLocaleString("en-US", { month: "short" })}`);
  // It changes by itself, at midnight. 26 hours: a day can have 25.
  await cthux.page.clock.fastForward(26 * 60 * 60 * 1000);
  await expect(count).toHaveText(`✉ 2 · ${today}`);
});

test("a faint line for a minute [messages.faint]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await cthux.page.clock.install();
  await cthux.reload();
  await expect(cthux.card("fix-login")).toBeVisible();
  await expect(faint(cthux)).toHaveCount(0);
  await writes(claude, "fix-login", "write-docs", "The login has a new address.");
  await expect(faint(cthux)).toHaveCount(1);
  await expect(faint(cthux).locator(".react-flow__edge-path")).toHaveCSS("stroke-dasharray", /^6(px)?, 4(px)?$/);
  await expect(faint(cthux).locator(".react-flow__edge-path")).toHaveCSS("opacity", "0.25");
  await cthux.page.clock.fastForward(40_000);
  await writes(claude, "write-docs", "fix-login", "Thanks, the docs have it.");
  await expect(lineCount(cthux, "fix-login", "write-docs").or(lineCount(cthux, "write-docs", "fix-login"))).toHaveText(/^✉ 2 /);
  // The page is ahead of the service, whose clock dates the message.
  await cthux.page.clock.fastForward(5_000);
  await expect(faint(cthux)).toHaveCount(1);
  await cthux.page.clock.fastForward(20_000);
  await expect(faint(cthux)).toHaveCount(0);
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(2);
});

test("a picture of who writes to whom", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await writes(claude, "lead", "fix-login", TASK, "Fix the login");
  await writes(claude, "lead", "write-docs", "Please write the docs.", "Write the docs");
  await writes(claude, "fix-login", "write-docs", "The login has a new address.", "New address of the login");
  await writes(claude, "fix-login", "lead", ANSWER, "The login works again");
  await expect(lineCount(cthux, "lead", "fix-login")).toHaveText(/^✉ 2 /);
  await expect(lineCount(cthux, "lead", "write-docs")).toHaveText(/^✉ 1 /);
  await expect(faint(cthux)).toHaveCount(1);
  // In the middle, clear of the legend.
  await cthux.page.getByRole("button", { name: "Fit to view" }).click();
  await cthux.page.mouse.move(1200, 100);
  await sameTimes(cthux);
  await capture(cthux.page, "messages-canvas");
});

test("a session in another workspace [messages.other-workspace]", async ({ cthux, claude }) => {
  const { id: workspace } = await cthux.invoke<{ id: string }>("create_workspace", { name: "Website", folder: "~" });
  await create(cthux, "lead");
  await create(cthux, "fix-login", { workspace });
  await writes(claude, "lead", "fix-login", TASK);
  await expect(cardCount(cthux, "lead")).toHaveText("✉ 1");
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(0);
  await cthux.page.keyboard.press("Meta+2");
  await expect(cardCount(cthux, "fix-login")).toHaveText("✉ 1");
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(0);
});

test("Claude's own helpers don't count [messages.helpers]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await claude("lead").sends("reviewer", "Look at the login, please.");
  await expect(cthux.card("lead").locator(".node-activity")).toHaveText("message to reviewer");
  await expect(cardCount(cthux, "lead")).toHaveCount(0);
  await writes(claude, "lead", "fix-login", TASK);
  await expect(cardCount(cthux, "lead")).toHaveText("✉ 1");
});

test("what two sessions wrote [messages.pair, messages.read, messages.close]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await writes(claude, "lead", "fix-login", TASK);
  await writes(claude, "lead", "write-docs", "Please write the docs.");
  await claude("fix-login").sends("lead", ANSWER);
  await lineCount(cthux, "lead", "fix-login").click();
  await expect(history(cthux).locator(".msg-panel-title")).toHaveText("lead ⇄ fix-login");
  await expect(texts(cthux)).toHaveText([TASK, ANSWER], { useInnerText: true });
  const heads = history(cthux).locator(".msg-meta");
  await expect(heads).toHaveText([/^lead → fix-login · \d\d:\d\d · read$/, /^fix-login → lead · \d\d:\d\d$/]);
  await claude("lead").receives("fix-login", ANSWER);
  await expect(heads.nth(1)).toHaveText(/^fix-login → lead · \d\d:\d\d · read$/);
  await cthux.page.setViewportSize({ width: 1280, height: 340 });
  await sameTimes(cthux);
  await capture(history(cthux), "messages-history");
  await history(cthux).getByRole("button", { name: "close", exact: true }).click();
  await expect(history(cthux)).toHaveCount(0);
});

test("a click on the line [messages.line]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await writes(claude, "lead", "fix-login", TASK);
  await expect(lineCount(cthux, "lead", "fix-login")).toBeVisible();
  await clickLine(cthux, await lineTo(cthux, "fix-login"));
  await expect(history(cthux).locator(".msg-panel-title")).toHaveText("lead ⇄ fix-login");
  await expect(texts(cthux)).toHaveText([TASK], { useInnerText: true });
  await history(cthux).getByRole("button", { name: "close", exact: true }).click();
  await clickLine(cthux, await lineTo(cthux, "write-docs"));
  await expect(history(cthux).locator(".msg-panel-title")).toHaveText("lead ⇄ write-docs");
  await expect(history(cthux).locator(".msg-list")).toHaveText("No messages yet.");
});

test("all of one session, also after a restart [messages.session, messages.kept]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  await writes(claude, "lead", "fix-login", "One");
  await writes(claude, "fix-login", "write-docs", "Two");
  await writes(claude, "lead", "write-docs", "Not for fix-login");
  await writes(claude, "fix-login", "lead", "Three");
  const all = async () => {
    await expect(cardCount(cthux, "fix-login")).toHaveText("✉ 3");
    await cardCount(cthux, "fix-login").click();
    await expect(history(cthux).locator(".msg-panel-title")).toHaveText("fix-login · messages");
    await expect(texts(cthux)).toHaveText(["One", "Two", "Three"]);
  };
  await all();
  await cthux.reload();
  await all();
});

test("the last report [messages.report, messages.report-line]", async ({ cthux, claude }) => {
  await team(cthux, claude);
  const report = cthux.card("fix-login").locator(".node-report");
  await writes(claude, "lead", "fix-login", TASK, "Fix the login");
  await expect(cthux.card("lead").locator(".node-report")).toHaveText("→ fix-login: Fix the login");
  await expect(report).toHaveCount(0);
  await writes(claude, "fix-login", "lead", ANSWER, "The login works again");
  await expect(report).toHaveText("→ lead: The login works again");
  // The last line that says something.
  const said = await cthux.card("fix-login").locator(".session-card").innerText();
  expect(said.trim().split("\n").at(-1)).toBe("→ lead: The login works again");
  // What it gets is no report of its own.
  await writes(claude, "lead", "fix-login", "Thank you.", "Thanks");
  await expect(cthux.card("lead").locator(".node-report")).toHaveText("→ fix-login: Thanks");
  await expect(report).toHaveText("→ lead: The login works again");
  await writes(claude, "fix-login", "write-docs", "\nThe login has a new address.\nPlease add it.");
  await expect(report).toHaveText("→ write-docs: The login has a new address.");
});
