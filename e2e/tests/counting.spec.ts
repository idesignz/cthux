// The published handbook's pages in a browser, with the server's own headers.
// Nothing here reaches cthux.app or the Matomo server.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, test as base, type Page } from "@playwright/test";

const e2e = path.join(import.meta.dirname, "..");
const caddyfile = readFileSync(path.join(e2e, "../scripts/handbook-server/Caddyfile"), "utf8");
const header = (name: string) => new RegExp(`${name} "?([^"\n]*)"?\n`).exec(caddyfile)![1]!;
const headers = { "content-security-policy": header("Content-Security-Policy"), "referrer-policy": header("Referrer-Policy") };

const TYPES: Record<string, string> = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript", ".svg": "image/svg+xml", ".png": "image/png" };
/** Stands in for Matomo's script: sends what it was told, both ways the real one can. */
const MATOMO = `navigator.sendBeacon("https://stats.cthux.app/matomo.php", JSON.stringify(_paq)); new Image().src = "https://stats.cthux.app/matomo.php?image";`;

interface Stats {
  answers: "yes" | "no script" | "nothing";
  scripts: number;
  counted: unknown[][][];
  images: number;
}
const test = base.extend<{ stats: Stats }, { site: string }>({
  site: [
    async ({}, use) => {
      const out = mkdtempSync(path.join(tmpdir(), "cthux-site-"));
      execFileSync("node", ["site/main.ts", "..", out, "test", "Ada Example <ada@example.com>"], { cwd: e2e });
      await use(out);
      rmSync(out, { recursive: true });
    },
    { scope: "worker" },
  ],
  stats: async ({ page, site }, use) => {
    const stats: Stats = { answers: "yes", scripts: 0, counted: [], images: 0 };
    const wrong: string[] = [];
    page.on("pageerror", (e) => wrong.push(e.message));
    page.on("console", (m) => {
      if (/Content.Security.Policy/i.test(m.text())) wrong.push(m.text());
    });
    await page.context().route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (url.origin === "https://cthux.app") {
        const file = url.pathname.replace(/\/$/, "/index.html");
        return route.fulfill({ headers, contentType: TYPES[path.extname(file)], body: readFileSync(path.join(site, file)) });
      }
      if (url.origin !== "https://stats.cthux.app") {
        wrong.push(`a request to ${url.origin}`);
        return route.abort();
      }
      if (url.pathname === "/matomo.js") stats.scripts++;
      if (stats.answers === "nothing") return route.abort("connectionrefused");
      if (url.pathname === "/matomo.js") return stats.answers === "no script" ? route.abort("blockedbyclient") : route.fulfill({ contentType: "text/javascript", body: MATOMO });
      if (url.search === "?image") stats.images++;
      else stats.counted.push(JSON.parse(route.request().postData()!));
      return route.fulfill({ status: 204 });
    });
    await use(stats);
    expect(wrong).toEqual([]);
  },
});

const HOME = "https://cthux.app/handbook/";
const button = (page: Page) => page.getByRole("button");
const status = (page: Page) => page.getByRole("status");
/** After this, a page that counts would have asked for the script. */
const settled = (page: Page) => page.waitForLoadState("networkidle");

test("each page is counted once, without cookies", async ({ page, stats }) => {
  await page.goto(HOME);
  await expect.poll(() => stats.counted.length).toBe(1);
  await expect.poll(() => stats.images).toBe(1);
  expect(stats.counted[0]).toEqual([
    ["disableCookies"],
    ["disableBrowserFeatureDetection"],
    ["disablePerformanceTracking"],
    ["setTrackerUrl", "https://stats.cthux.app/matomo.php"],
    ["setSiteId", "4"],
    ["trackPageView"],
  ]);
  await page.getByRole("link", { name: "Your first session" }).first().click();
  await expect.poll(() => stats.counted.length).toBe(2);
  expect(await page.context().cookies()).toEqual([]);
  expect(await page.evaluate(() => localStorage.length + sessionStorage.length)).toBe(0);
});

for (const answers of ["no script", "nothing"] as const) {
  test(`a page works the same with ${answers} from the server`, async ({ page, stats }) => {
    stats.answers = answers;
    await page.goto(HOME);
    await expect.poll(() => stats.scripts).toBe(1);
    await page.getByRole("link", { name: "Your first session" }).first().click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Your first session");
    await page.getByRole("link", { name: "Privacy" }).click();
    await button(page).click();
    await expect(status(page)).toHaveText("Counting is off in this browser.");
  });
}

test("turning it off, and on again", async ({ page, stats }) => {
  await page.goto(HOME);
  await page.getByRole("link", { name: "Privacy" }).click();
  await expect(status(page)).toHaveText("Counting is on in this browser.");
  await expect(page.getByRole("link", { name: "ada@example.com" })).toBeVisible();
  await expect.poll(() => stats.counted.length).toBe(2);
  await expect(button(page)).toHaveText("Don't count me in this browser");
  await button(page).click();
  await expect(status(page)).toHaveText("Counting is off in this browser.");

  await page.goto(HOME);
  await settled(page);
  await page.goto(`${HOME}privacy/`);
  await expect(status(page)).toHaveText("Counting is off in this browser.");
  await settled(page);
  expect(stats.scripts).toBe(2);

  await expect(button(page)).toHaveText("Count me again");
  await button(page).click();
  await expect(status(page)).toHaveText("Counting is on in this browser.");
  await page.goto(HOME);
  await expect.poll(() => stats.counted.length).toBe(3);
});

test("a choice that can't be read: nothing is counted", async ({ page, stats }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("blocked", "SecurityError");
      },
    });
  });
  await page.goto(`${HOME}privacy/`);
  await expect(status(page)).toHaveText("This browser doesn't let this site remember a choice, so you aren't counted.");
  await expect(button(page)).toBeHidden();
  await settled(page);
  expect(stats.scripts).toBe(0);
});

test('"Do Not Track": nothing is counted', async ({ page, stats }) => {
  await page.addInitScript(() => Object.defineProperty(navigator, "doNotTrack", { value: "1" }));
  await page.goto(HOME);
  await settled(page);
  await page.goto(`${HOME}privacy/`);
  await expect(status(page)).toHaveText("This browser asks not to be tracked, so you aren't counted.");
  await expect(button(page)).toBeHidden();
  await settled(page);
  expect([stats.scripts, stats.counted.length, stats.images]).toEqual([0, 0, 0]);
});

for (const [how, breakIt] of [
  ["throws", () => void (Storage.prototype.setItem = () => { throw new DOMException("full", "QuotaExceededError"); })],
  ["does nothing", () => void (Storage.prototype.setItem = () => {})],
] as const) {
  test(`a choice that isn't kept isn't shown as off: storing ${how}`, async ({ page, stats }) => {
    await page.addInitScript(breakIt);
    await page.goto(`${HOME}privacy/`);
    await expect.poll(() => stats.counted.length).toBe(1);
    await button(page).click();
    await expect(status(page)).toHaveText("This browser didn't keep your choice. Counting is still on.");
    await expect(button(page)).toHaveText("Don't count me in this browser");
  });
}

test.describe("without JavaScript", () => {
  test.use({ javaScriptEnabled: false });
  test("no button and no counting", async ({ page, stats }) => {
    await page.goto(`${HOME}privacy/`);
    await expect(page.getByText("Without JavaScript, nothing is counted.")).toBeVisible();
    await expect(button(page)).toBeHidden();
    expect(stats.scripts).toBe(0);
  });
});
