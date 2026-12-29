import path from "node:path";
import { along, box, create, drag, dragBy, inView, line, middle, moved, offset, overlap, pull, ring, terminals, typesInto } from "../support/canvas.ts";
import { capture } from "../support/capture.ts";
import { claudeSession } from "../support/orchestrators.ts";
import { expect, test, type Cthux } from "../support/test.ts";

const GREEN = "rgb(57, 255, 159)";
const AMBER = "rgb(255, 179, 71)";
const QUESTION = "Keep the old login page, or remove it?";
const CHOICES = ["Keep it", "Remove it"];

const button = (cthux: Cthux, name: string) => cthux.page.getByRole("button", { name, exact: true });
const dialog = (cthux: Cthux) => cthux.page.getByRole("form", { name: "New session" });

/** `lead` and its children, side by side below it, or where `at` says. */
async function family(cthux: Cthux, children: string[], at = (i: number) => ({ x: (i - (children.length - 1) / 2) * 260, y: 240 })) {
  const lead = await create(cthux, "lead", { x: 0, y: 0 });
  const ids = new Map([["lead", lead]]);
  for (const [i, name] of children.entries()) ids.set(name, await create(cthux, name, { parent: lead, ...at(i) }));
  await inView(cthux, "lead", ...children);
  return (name: string) => ids.get(name)!;
}

async function arrange(cthux: Cthux) {
  await button(cthux, "Arrange").click();
  await expect(button(cthux, "Arranged")).toBeVisible();
}

/** The names of some cards, by the rows they stand in, each from left to right. */
async function rows(cthux: Cthux, names: string[]): Promise<string[][]> {
  const cards = await Promise.all(names.map(async (name) => ({ name, ...(await box(cthux.card(name))) })));
  const by = new Map<number, typeof cards>();
  for (const c of cards) by.set(Math.round(c.y), [...(by.get(Math.round(c.y)) ?? []), c]);
  return [...by].sort(([a], [b]) => a - b).map(([, row]) => row.sort((a, b) => a.x - b.x).map((c) => c.name));
}

async function perRow(cthux: Cthux, choice: string) {
  await cthux.page.keyboard.press("Meta+,");
  const settings = cthux.page.getByRole("dialog", { name: "Settings" });
  await settings.getByLabel("Children per row").selectOption({ label: choice });
  await settings.getByRole("button", { name: "Close" }).click();
}

test("a click selects a card [canvas.select]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  const card = (name: string) => cthux.card(name).locator(".session-node");
  await expect(card("docs")).not.toHaveCSS("border-top-color", GREEN);
  await cthux.card("docs").click();
  await expect(card("docs")).toHaveCSS("border-top-color", GREEN);
  await expect(card("lead")).not.toHaveCSS("border-top-color", GREEN);
  await expect(terminals(cthux)).toHaveCount(0);
});

test("a card goes where you drag it, and stays there [canvas.move, canvas.place-kept]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  const [docs, build] = [await box(cthux.card("docs")), await box(cthux.card("build"))];
  await dragBy(cthux, middle(docs), { x: -90, y: 60 });
  await expect.poll(async () => moved(docs, await box(cthux.card("docs")), { x: -90, y: 60 })).toBe(true);
  expect(await box(cthux.card("build"))).toEqual(build);
  const place = await offset(cthux, "docs", "build");
  await inView(cthux, "lead", "docs", "build");
  expect(await offset(cthux, "docs", "build")).toEqual(place);
});

test("an open terminal is moved by its top bar [canvas.move-terminal]", async ({ cthux }) => {
  await family(cthux, []);
  await cthux.card("lead").dblclick();
  await expect(terminals(cthux)).toHaveCount(1);
  const before = await box(cthux.card("lead"));
  const bar = cthux.card("lead").locator(".node-name");
  await dragBy(cthux, middle(await box(bar)), { x: 70, y: 40 });
  await expect.poll(async () => moved(before, await box(cthux.card("lead")), { x: 70, y: 40 })).toBe(true);
});

test("the canvas moves [canvas.pan]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  const start = await box(cthux.card("lead"));
  const between = await offset(cthux, "docs", "lead");
  const empty = { x: start.x - 150, y: start.y };
  await cthux.page.mouse.move(empty.x, empty.y);
  await cthux.page.mouse.wheel(60, 100);
  await expect.poll(async () => (await box(cthux.card("lead"))).y).toBeLessThan(start.y - 20);
  await expect.poll(async () => (await box(cthux.card("lead"))).x).toBeLessThan(start.x - 10);
  // Until the scroll has ended.
  await cthux.page.waitForTimeout(300);
  const scrolled = await box(cthux.card("lead"));
  await dragBy(cthux, empty, { x: -40, y: 90 });
  await expect.poll(async () => (await box(cthux.card("lead"))).y).toBeCloseTo(scrolled.y + 90, 0);
  expect((await box(cthux.card("lead"))).x).toBeCloseTo(scrolled.x - 40, 0);
  expect(await offset(cthux, "docs", "lead")).toEqual(between);
});

/** Two fingers on the trackpad reach the page as a scroll with Control. */
async function pinch(cthux: Cthux, by: number) {
  const { x, y, width } = await box(cthux.page.locator(".react-flow"));
  await cthux.page.mouse.move(x + width / 2, y + 30);
  await cthux.page.keyboard.down("Control");
  await cthux.page.mouse.wheel(0, by);
  await cthux.page.keyboard.up("Control");
}

test("closer and further away [canvas.zoom, canvas.fit-size]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  const width = async () => (await box(cthux.card("lead"))).width;
  const normal = await width();
  await pinch(cthux, 40);
  await expect.poll(width).toBeLessThan(normal - 20);
  await pinch(cthux, -90);
  await expect.poll(width).toBeGreaterThan(normal + 20);
  await cthux.page.keyboard.press("Meta+0");
  await expect.poll(width).toBeCloseTo(normal, 0);
});

test("the first click into a small terminal [canvas.zoom-terminal]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  await cthux.card("docs").dblclick();
  await expect(terminals(cthux)).toHaveCount(1);
  const width = async () => (await box(cthux.card("docs"))).width;
  const normal = await width();
  await cthux.page.keyboard.press("Meta+0");
  await pinch(cthux, 60);
  await expect.poll(width).toBeLessThan(normal - 50);
  // Its terminal gives the keyboard away first.
  await cthux.page.locator(".react-flow__pane").click({ position: { x: 5, y: 5 } });
  await expect(cthux.page.locator(".term-host :focus")).toHaveCount(0);
  await terminals(cthux).click();
  await expect.poll(width).toBeCloseTo(normal, 0);
  await typesInto(cthux, "docs");
});

test("all sessions in view [canvas.fit]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  const all = ["lead", "docs", "build"];
  for (const fit of [() => button(cthux, "Fit to view").click(), () => cthux.page.keyboard.press("Meta+0")]) {
    await cthux.page.mouse.move((await box(cthux.page.locator(".react-flow"))).x + 20, 200);
    await cthux.page.mouse.wheel(0, 3000);
    for (const name of all) await expect(cthux.card(name)).not.toBeInViewport();
    await cthux.page.waitForTimeout(300);
    await fit();
    for (const name of all) await expect(cthux.card(name)).toBeInViewport({ ratio: 1 });
  }
});

test("all terminals at once [canvas.open-all, canvas.close-all]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await button(cthux, "Open all").click();
  await expect(terminals(cthux)).toHaveCount(3);
  await button(cthux, "Close all").click();
  await expect(terminals(cthux)).toHaveCount(0);
  await expect(button(cthux, "Open all")).toBeVisible();
});

test("a terminal takes most of the canvas, and follows the window [canvas.terminal-size]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  await cthux.card("docs").dblclick();
  await expect(terminals(cthux)).toHaveCount(1);
  /** The terminal's part of the canvas's width and height, in percent. */
  const share = async () => {
    const [t, c] = [await box(cthux.card("docs")), await box(cthux.page.locator(".canvas"))];
    return [Math.round((100 * t.width) / c.width), Math.round((100 * t.height) / c.height)];
  };
  await expect.poll(share).toEqual([80, 80]);
  await cthux.page.setViewportSize({ width: 1700, height: 1000 });
  await expect.poll(share).toEqual([80, 80]);
  await cthux.page.setViewportSize({ width: 1280, height: 800 });
  await expect.poll(share).toEqual([80, 80]);
});

test("cards make room for a terminal [canvas.room]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  const place = await offset(cthux, "build", "docs");
  await cthux.card("docs").dblclick();
  await expect(terminals(cthux)).toHaveCount(1);
  await expect.poll(() => offset(cthux, "build", "docs")).not.toEqual(place);
  expect(overlap(await box(cthux.card("docs")), await box(cthux.card("build")))).toBe(false);
  await cthux.card("docs").getByRole("button", { name: "Close terminal" }).click();
  await expect.poll(() => offset(cthux, "build", "docs")).toEqual(place);
});

test("a child out of the ring [child.drag, child.dialog, child.agent, child.line]", async ({ cthux }) => {
  await create(cthux, "lead", { agent: "claude", x: 0, y: 0 });
  await create(cthux, "notes", { x: 260, y: 0 });
  await inView(cthux, "lead", "notes");
  for (const [parent, agent, child] of [["lead", "Claude", "fix-login"], ["notes", "Shell", "build"]] as const) {
    const from = await ring(cthux, parent);
    const to = { x: from.x, y: from.y + 120 };
    await drag(cthux, from, to);
    await expect(dialog(cthux).getByRole("heading")).toHaveText(`New session from ${parent}`);
    await expect(dialog(cthux).getByRole("radio", { name: agent })).toHaveAttribute("aria-checked", "true");
    await dialog(cthux).getByLabel("Name").fill(child);
    await dialog(cthux).getByRole("button", { name: "Create" }).click();
    await expect(cthux.card(child)).toContainText(agent);
    const card = await box(cthux.card(child));
    expect(card.x + card.width / 2).toBeCloseTo(to.x, -1);
    expect(card.y).toBeCloseTo(to.y, -1);
    // The line runs from the one to the other.
    const points = await along(cthux.page.locator(".react-flow__edge").last());
    const top = await box(cthux.card(parent));
    expect(points[0]!.x).toBeCloseTo(top.x + top.width / 2, -1);
    expect(points[0]!.y).toBeCloseTo(top.y + top.height, -1);
    expect(points.at(-1)!.x).toBeCloseTo(card.x + card.width / 2, -1);
    expect(points.at(-1)!.y).toBeCloseTo(card.y, -1);
  }
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(2);
});

test("a child starts where its parent is now [child.folder]", async ({ cthux, claude }) => {
  const docs = await cthux.folder("website/docs");
  await create(cthux, "lead", { agent: "claude", cwd: "~/website", x: 0, y: 0 });
  await create(cthux, "notes", { cwd: "~/website", x: 260, y: 0 });
  await claude("lead").goesTo(docs);
  await cthux.row("notes").click();
  await cthux.typeInTerminal("cd docs\n");
  await cthux.card("notes").getByRole("button", { name: "Close terminal" }).click();
  await inView(cthux, "lead", "notes");
  for (const parent of ["lead", "notes"]) {
    await expect(cthux.card(parent).getByTitle(docs)).toBeAttached();
    const from = await ring(cthux, parent);
    await drag(cthux, from, { x: from.x, y: from.y + 120 });
    await expect(dialog(cthux).getByLabel("Folder")).toHaveValue(docs);
    await dialog(cthux).getByLabel("Name").fill(`below-${parent}`);
    await dialog(cthux).getByRole("radio", { name: "Shell" }).click();
    await dialog(cthux).getByRole("button", { name: "Create" }).click();
    await expect(cthux.row(`below-${parent}`)).toBeVisible();
  }
  await cthux.row("below-lead").click();
  await cthux.typeInTerminal("pwd > ~/pwd\n");
  await expect.poll(() => cthux.read("pwd")).toBe(`${docs}\n`);
});

test("another folder [child.folder-complete, child.folder-choose]", async ({ cthux }) => {
  await cthux.folder("website");
  await cthux.folder("shop-api");
  await cthux.folder("shop-app");
  await create(cthux, "lead", { x: 0, y: 0 });
  await inView(cthux, "lead");
  const from = await ring(cthux, "lead");
  await drag(cthux, from, { x: from.x, y: from.y + 120 });
  const folder = dialog(cthux).getByLabel("Folder");
  await folder.fill("~/WEB");
  await folder.press("Tab");
  await expect(folder).toHaveValue("~/website/");
  await folder.fill("~/sh");
  await folder.press("Tab");
  const list = dialog(cthux).getByRole("listbox", { name: "Folders" });
  await expect(list.getByRole("option")).toHaveText(["shop-api/", "shop-app/"]);
  await list.getByRole("option", { name: "shop-app/" }).click();
  await expect(folder).toHaveValue("~/shop-app/");
  cthux.pickNext(path.join(cthux.home, "website"));
  await dialog(cthux).getByRole("button", { name: "Choose…" }).click();
  await expect(folder).toHaveValue(path.join(cthux.home, "website"));
});

test("the ring connects two sessions [child.connect, child.connect-label]", async ({ cthux }) => {
  const lead = await create(cthux, "lead", { x: 0, y: 0 });
  const docs = await create(cthux, "docs", { x: 180, y: 240 });
  await inView(cthux, "lead", "docs");
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(0);
  await pull(cthux, await ring(cthux, "lead"), middle(await box(cthux.card("docs"))));
  const label = cthux.page.locator(".connect-label");
  await expect(label).toHaveText("Child of lead");
  await capture(cthux.page, "connect-sessions");
  await cthux.page.mouse.up();
  await expect(line(cthux, lead, docs)).toHaveCount(1);
  await expect(label).toBeHidden();
  await expect(dialog(cthux)).toHaveCount(0);
});

test("a child gets another parent, but not one below itself [child.change-parent, child.no-loop]", async ({ cthux }) => {
  const id = await family(cthux, ["docs", "build"]);
  const label = cthux.page.locator(".connect-label");
  const lines = cthux.page.locator(".react-flow__edge");
  await pull(cthux, await ring(cthux, "docs"), middle(await box(cthux.card("lead"))));
  await expect(label).toHaveText("docs is below lead already");
  await cthux.page.mouse.up();
  await pull(cthux, await ring(cthux, "docs"), middle(await box(cthux.card("build"))));
  await expect(label).toHaveText("Child of docs instead of lead");
  await cthux.page.mouse.up();
  await expect(line(cthux, id("docs"), id("build"))).toHaveCount(1);
  // The drop on lead has changed nothing.
  await expect(line(cthux, id("lead"), id("docs"))).toHaveCount(1);
  await expect(lines).toHaveCount(2);
});

test("a line can be cut [child.disconnect]", async ({ cthux }) => {
  const id = await family(cthux, ["docs"], () => ({ x: 0, y: 260 }));
  const on = (await along(line(cthux, id("lead"), id("docs"))))[50]!;
  await cthux.page.mouse.click(on.x, on.y);
  await button(cthux, "Disconnect").click();
  await expect(cthux.page.locator(".react-flow__edge")).toHaveCount(0);
  await expect(cthux.card("docs")).toBeVisible();
});

test("a tidy tree [canvas.arrange, canvas.arrange-order]", async ({ cthux, claude }) => {
  const lead = await create(cthux, "lead", { agent: "claude", x: 60, y: 30 });
  const child = (name: string, parent: string, x: number, y: number) => create(cthux, name, { agent: "claude", parent, x, y });
  const login = await child("fix-login", lead, 330, 200);
  await child("write-docs", lead, -240, 260);
  await child("footer", lead, 30, 330);
  await child("test-login", login, 360, 400);
  await claude("write-docs").works("Write the docs");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").asks(QUESTION, CHOICES);
  const all = ["lead", "fix-login", "write-docs", "footer", "test-login"];
  await inView(cthux, ...all);
  await arrange(cthux);
  const tree = [["lead"], ["write-docs", "footer", "fix-login"], ["test-login"]];
  await expect.poll(() => rows(cthux, all)).toEqual(tree);
  const x = async (name: string) => middle(await box(cthux.card(name))).x;
  expect(await x("lead")).toBeCloseTo(await x("footer"), 0);
  expect((await x("footer")) - (await x("write-docs"))).toBeCloseTo((await x("fix-login")) - (await x("footer")), 0);
  expect(await x("test-login")).toBeCloseTo(await x("fix-login"), 0);
  await expect(cthux.row("write-docs", "working")).toBeVisible();
  await expect(cthux.row("fix-login", "needs you")).toBeVisible();
  await expect(cthux.row("test-login", "idle")).toBeVisible();
  await capture(cthux.page, "arranged");
});

test("it stays tidy [canvas.arrange-new, canvas.arrange-kept]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  await arrange(cthux);
  const from = await ring(cthux, "lead");
  await drag(cthux, from, { x: from.x + 300, y: from.y - 60 });
  await dialog(cthux).getByLabel("Name").fill("build");
  await dialog(cthux).getByRole("button", { name: "Create" }).click();
  await expect(cthux.card("build")).toBeVisible();
  await expect.poll(() => rows(cthux, ["lead", "docs", "build"])).toEqual([["lead"], ["docs", "build"]]);
  await inView(cthux, "lead", "docs", "build");
  await expect(button(cthux, "Arranged")).toBeVisible();
  expect(await rows(cthux, ["lead", "docs", "build"])).toEqual([["lead"], ["docs", "build"]]);
});

test("a drag ends it [canvas.arrange-drag]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await arrange(cthux);
  const place = await offset(cthux, "build", "lead");
  const docs = await box(cthux.card("docs"));
  await dragBy(cthux, middle(docs), { x: -60, y: 90 });
  await expect(button(cthux, "Arrange")).toBeVisible();
  await expect.poll(async () => moved(docs, await box(cthux.card("docs")), { x: -60, y: 90 })).toBe(true);
  expect(await offset(cthux, "build", "lead")).toEqual(place);
});

test("how many children stand in a row [canvas.per-row, canvas.per-row-choice]", async ({ cthux }) => {
  const children = ["one", "two", "three", "four"];
  await family(cthux, children);
  await arrange(cthux);
  await expect.poll(() => rows(cthux, children)).toEqual([["one", "two", "three"], ["four"]]);
  await perRow(cthux, "1");
  await expect.poll(() => rows(cthux, children)).toEqual([["one"], ["two"], ["three"], ["four"]]);
  await perRow(cthux, "All");
  await expect.poll(() => rows(cthux, children)).toEqual([children]);
  await inView(cthux, "lead", ...children);
  expect(await rows(cthux, children)).toEqual([children]);
});

test("a terminal in one of several rows [canvas.row-terminal]", async ({ cthux }) => {
  await family(cthux, ["one", "two", "three", "four"]);
  await arrange(cthux);
  const y = async (name: string) => (await offset(cthux, name, "lead")).y;
  const [row, below] = [await y("two"), await y("four")];
  await cthux.card("one").getByRole("button", { name: "Open terminal" }).click();
  await expect(terminals(cthux)).toHaveCount(1);
  await expect.poll(() => y("four")).toBeGreaterThan(below + 100);
  expect(await y("two")).toBe(row);
  expect(await y("three")).toBe(row);
  await cthux.card("one").getByRole("button", { name: "Close terminal" }).click();
  await expect.poll(() => y("four")).toBe(below);
  expect(await y("two")).toBe(row);
});

test("the terminal in use stays where it is [canvas.arrange-still]", async ({ cthux }) => {
  const id = await family(cthux, ["one", "two"]);
  await arrange(cthux);
  await cthux.row("one").click();
  await cthux.typeInTerminal("until [ -e ~/end ]; do sleep 0.1; done; exit\n");
  await cthux.row("two").click();
  await typesInto(cthux, "two");
  const place = await box(cthux.card("two"));
  const beside = await offset(cthux, "lead", "two");
  await cthux.folder("end");
  await expect(cthux.row("one")).toHaveCount(0);
  await expect.poll(() => offset(cthux, "lead", "two")).not.toEqual(beside);
  expect(await box(cthux.card("two"))).toEqual(place);
  await create(cthux, "three", { parent: id("lead") });
  await expect(cthux.row("three")).toBeVisible();
  await expect.poll(() => box(cthux.card("two"))).toEqual(place);
  await typesInto(cthux, "two");
});

test("no line runs across a card or a terminal [canvas.lines]", async ({ cthux }) => {
  const children = Array.from({ length: 10 }, (_, i) => `part-${i}`);
  const id = await family(cthux, children);
  const below = await create(cthux, "below", { parent: id("part-1") });
  await arrange(cthux);
  await expect(cthux.card("below")).toBeVisible();
  const links = [...children.map((c) => ["lead", c, line(cthux, id("lead"), id(c))] as const), ["part-1", "below", line(cthux, id("part-1"), below)] as const];
  const crossed = async () => {
    const cards = await Promise.all(["lead", ...children, "below"].map(async (name) => ({ name, ...(await box(cthux.card(name))) })));
    const hits: string[] = [];
    for (const [parent, child, l] of links) {
      const points = await along(l);
      for (const c of cards) {
        if (c.name === parent || c.name === child) continue;
        if (points.some((p) => p.x > c.x && p.x < c.x + c.width && p.y > c.y && p.y < c.y + c.height)) hits.push(`${parent} to ${child}, across ${c.name}`);
      }
    }
    return hits;
  };
  for (const choice of ["3", "All"]) {
    await perRow(cthux, choice);
    await expect.poll(async () => (await rows(cthux, children)).length).toBe(choice === "3" ? 4 : 1);
    await expect.poll(crossed).toEqual([]);
    // Beside a card that has a child itself.
    await cthux.page.keyboard.press("Meta+0");
    await cthux.card("part-0").getByRole("button", { name: "Open terminal" }).click();
    await expect(terminals(cthux)).toHaveCount(1);
    await expect.poll(crossed).toEqual([]);
    await button(cthux, "Close all").click();
    await expect(terminals(cthux)).toHaveCount(0);
  }
});

test("a done session steps back [canvas.done, canvas.done-needs-you]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", { agent: "claude", x: 0, y: 0 });
  await inView(cthux, "fix-login");
  const card = cthux.card("fix-login").locator(".session-node");
  const tick = cthux.card("fix-login").getByTitle("Mark as done");
  await expect(card).toHaveCSS("opacity", "1");
  await expect(tick).toHaveText("✓");
  await tick.click();
  await expect(card).toHaveCSS("opacity", "0.5");
  await claude("fix-login").works("Fix the login");
  await claude("fix-login").asks(QUESTION, CHOICES);
  await expect(card).toHaveCSS("opacity", "1");
  await claude("fix-login").works("Keep it");
  await expect(card).toHaveCSS("opacity", "0.5");
  await cthux.card("fix-login").getByTitle("Done (click to unmark)").click();
  await expect(card).toHaveCSS("opacity", "1");
});

test("the eye on a card [canvas.eyes]", async ({ cthux, claude }) => {
  await create(cthux, "fix-login", { agent: "claude", x: 0, y: 0 });
  await inView(cthux, "fix-login");
  const eye = cthux.card("fix-login").locator("svg.eye");
  await claude("fix-login").works("Fix the login");
  await expect(eye.locator("circle.pupil")).toBeVisible();
  await expect(eye.locator(".lid")).toHaveCSS("fill", GREEN);
  await claude("fix-login").asks(QUESTION, CHOICES);
  // Higher than wide.
  await expect(eye.locator("ellipse.pupil")).toBeVisible();
  const slit = await box(eye.locator("ellipse.pupil"));
  expect(slit.height).toBeGreaterThan(slit.width * 2);
  await expect(eye.locator(".lid")).toHaveCSS("fill", AMBER);
  await claude("fix-login").works("Keep it");
  await claude("fix-login").stops("Done.");
  await expect(eye.locator(".shut")).toBeVisible();
  await expect(eye.locator(".lid, .pupil")).toHaveCount(0);
});

test("the small map in full-size [canvas.minimap, canvas.minimap-name]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await cthux.card("docs").click();
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(cthux.page.getByRole("region", { name: "docs, full size" })).toBeVisible();
  const map = cthux.page.getByRole("group", { name: "Mini-map" });
  await expect(map.getByRole("button")).toHaveCount(3);
  await expect(map.getByRole("button", { name: "docs" })).toHaveAttribute("aria-current", "true");
  await map.getByRole("button", { name: "build" }).hover();
  await expect(cthux.page.locator(".minimap-name")).toHaveText("build");
  await capture(map, "mini-map");
  await map.getByRole("button", { name: "build" }).click();
  await expect(cthux.page.getByRole("region", { name: "build, full size" })).toBeVisible();
  await typesInto(cthux, "build");
});

test("back from full-size [canvas.fullsize-back]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await pinch(cthux, 40);
  await dragBy(cthux, { x: (await box(cthux.card("lead"))).x - 100, y: (await box(cthux.card("lead"))).y }, { x: 50, y: 30 });
  await cthux.card("docs").click();
  const before = await box(cthux.card("docs"));
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(cthux.page.getByRole("region", { name: "docs, full size" })).toBeVisible();
  await expect(cthux.card("docs")).toHaveCount(0);
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(cthux.card("docs")).toBeVisible();
  expect(await box(cthux.card("docs"))).toEqual(before);
});

const GRID = ["lead", "docs", "footer", "release", "notes", "build", "server"];
const tile = (cthux: Cthux, name: string) => cthux.page.getByRole("group", { name, exact: true });

/** `lead` and `release`, two orchestrators, with the sessions they lead, and two shells: all in the grid. */
async function grid(cthux: Cthux) {
  const lead = await claudeSession(cthux, "lead", { orchestrator: true });
  for (const name of ["docs", "footer"]) await claudeSession(cthux, name, { parent: lead });
  const release = await claudeSession(cthux, "release", { orchestrator: true });
  await claudeSession(cthux, "notes", { parent: release });
  for (const name of ["build", "server"]) await create(cthux, name);
  await expect(cthux.row("server")).toBeVisible();
  await button(cthux, "Grid").click();
  await expect(cthux.page.locator(".grid-tile")).toHaveCount(GRID.length);
}

test("every terminal side by side [grid.open]", async ({ cthux, claude }) => {
  await grid(cthux);
  await expect(cthux.page.locator(".react-flow")).toHaveCount(0);
  await expect(cthux.page.locator(".grid-tile .node-name")).toHaveText(GRID);
  const menu = await cthux.page.getByRole("navigation", { name: "Workspaces and sessions" }).locator(".sess-name").allTextContents();
  expect(menu.map((name) => name.replace("◆ ", "").trim())).toEqual(GRID);
  const says = {
    lead: "Claude waits for the two sessions below it.",
    docs: "Claude is writing the docs.",
    footer: "Claude asks which links to keep.",
    release: "Claude waits for the notes.",
    notes: "Claude is writing the notes.",
  };
  for (const [name, text] of Object.entries(says)) {
    await claude(name).says(text);
    await expect(tile(cthux, name).locator(".xterm-rows")).toContainText(text.slice(0, 20));
  }
  for (const name of ["docs", "notes"]) await claude(name).works("Go on");
  await claude("footer").asks("Which links stay?", ["All", "None"]);
  await expect(tile(cthux, "footer")).toHaveCSS("border-top-color", AMBER);
  await expect(tile(cthux, "build").locator(".xterm-rows")).toContainText("~ %");
  await capture(cthux.page, "grid");
});

test("three in a row, and the rest below [grid.scroll]", async ({ cthux }) => {
  await grid(cthux);
  const boxes = await Promise.all(GRID.map((name) => box(tile(cthux, name))));
  const tops = [...new Set(boxes.map((b) => Math.round(b.y)))];
  expect(tops.map((top) => boxes.filter((b) => Math.round(b.y) === top).length)).toEqual([3, 3, 1]);
  await expect(tile(cthux, "server")).not.toBeInViewport();
  const over = middle(boxes[1]!);
  await cthux.page.mouse.move(over.x, over.y);
  await cthux.page.mouse.wheel(0, 2000);
  await expect(tile(cthux, "server")).toBeInViewport({ ratio: 1 });
});

test("two terminals share the whole width [grid.few]", async ({ cthux }) => {
  for (const name of ["build", "server"]) await create(cthux, name);
  await expect(cthux.row("server")).toBeVisible();
  await button(cthux, "Grid").click();
  await expect(cthux.page.locator(".grid-tile")).toHaveCount(2);
  const [all, build, server] = await Promise.all([cthux.page.locator(".grid-view"), tile(cthux, "build"), tile(cthux, "server")].map(box));
  expect(build!.y).toBe(server!.y);
  expect(build!.width).toBeCloseTo(server!.width, 0);
  expect(build!.width + server!.width).toBeGreaterThan(all!.width - 30);
});

test("the colour of an orchestrator [grid.color]", async ({ cthux }) => {
  await grid(cthux);
  const edge = (name: string) => tile(cthux, name).evaluate((e) => getComputedStyle(e, "::before").backgroundColor);
  const [lead, docs, footer, release, notes, build, server] = await Promise.all(GRID.map(edge));
  expect([docs, footer]).toEqual([lead, lead]);
  expect(notes).toBe(release);
  expect(server).toBe(build);
  expect(new Set([lead, release, build]).size).toBe(3);
});

test("typing in the grid, and the left menu [grid.type, grid.menu]", async ({ cthux }) => {
  await grid(cthux);
  await tile(cthux, "build").locator(".live-body").click();
  await typesInto(cthux, "build");
  await expect(tile(cthux, "server")).not.toBeInViewport({ ratio: 1 });
  await cthux.row("server").click();
  await expect(tile(cthux, "server")).toBeInViewport({ ratio: 1 });
  await typesInto(cthux, "server");
});

test("full-size from the grid [grid.full-size]", async ({ cthux }) => {
  await grid(cthux);
  const alone = (name: string) => cthux.page.getByRole("region", { name: `${name}, full size` });
  await tile(cthux, "docs").getByRole("button", { name: "Full-size" }).click();
  await expect(alone("docs")).toBeVisible();
  await expect(terminals(cthux)).toHaveCount(1);
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(tile(cthux, "docs")).toBeVisible();
  await tile(cthux, "build").locator(".live-body").click();
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(alone("build")).toBeVisible();
  await cthux.page.keyboard.press("Meta+Enter");
  await expect(tile(cthux, "build")).toBeVisible();
});

test("from the grid back to the canvas [grid.back]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await pinch(cthux, 40);
  await cthux.card("docs").locator(".session-node").dblclick();
  await expect(terminals(cthux)).toHaveCount(1);
  await expect.poll(async () => (await box(cthux.card("docs"))).width).toBeGreaterThan(700);
  const names = ["lead", "docs", "build"];
  const places = () => Promise.all(names.map((name) => box(cthux.card(name))));
  let before = await places();
  await expect.poll(async () => { const was = before; before = await places(); return JSON.stringify(was) === JSON.stringify(before); }).toBe(true);
  await button(cthux, "Grid").click();
  await expect(cthux.page.locator(".grid-tile")).toHaveCount(3);
  await button(cthux, "Back to canvas").click();
  await expect(terminals(cthux)).toHaveCount(1);
  expect(await places()).toEqual(before);
});

test("⌘T in the grid [grid.new-session]", async ({ cthux }) => {
  await family(cthux, ["docs", "build"]);
  await button(cthux, "Grid").click();
  await expect(cthux.page.locator(".grid-tile")).toHaveCount(3);
  await cthux.page.keyboard.press("Meta+t");
  await expect(cthux.page.locator(".grid-tile")).toHaveCount(0);
  await expect(cthux.card("docs")).toBeVisible();
  const form = cthux.page.getByRole("form", { name: "New session" });
  await expect(form.getByRole("heading")).toHaveText("New session");
  await expect(form.getByLabel("Name")).toBeFocused();
});

test("the legend [canvas.legend]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  const legend = cthux.page.locator(".legend");
  await expect(legend).toContainText("parent and child");
  await legend.getByRole("button", { name: "hide" }).click();
  await expect(legend).toHaveCount(0);
  await inView(cthux, "lead", "docs");
  await expect(legend).toHaveCount(0);
  await button(cthux, "legend").click();
  await expect(legend).toBeVisible();
});

test("⌘-click opens and closes a terminal [canvas.meta-click]", async ({ cthux }) => {
  await family(cthux, ["docs"]);
  await cthux.card("docs").click({ modifiers: ["Meta"] });
  await expect(cthux.card("docs").locator(".term-host")).toHaveCount(1);
  await cthux.card("docs").locator(".live-header .node-name").click({ modifiers: ["Meta"] });
  await expect(terminals(cthux)).toHaveCount(0);
});

test("the keys work while you type in a terminal [canvas.keys-while-typing]", async ({ cthux }) => {
  await cthux.invoke("create_workspace", { name: "Website", folder: "~" });
  await family(cthux, ["docs"]);
  await cthux.card("docs").dblclick();
  await typesInto(cthux, "docs");
  await expect(cthux.card("lead")).not.toBeInViewport({ ratio: 1 });
  await cthux.page.keyboard.press("Meta+0");
  await expect(cthux.card("lead")).toBeInViewport({ ratio: 1 });
  await typesInto(cthux, "docs");
  await cthux.page.keyboard.press("Meta+t");
  await expect(dialog(cthux)).toBeVisible();
  await cthux.page.keyboard.press("Escape");
  await typesInto(cthux, "docs");
  await cthux.page.keyboard.press("Meta+2");
  await expect(cthux.workspace("Website")).toHaveAttribute("aria-current", "true");
});
