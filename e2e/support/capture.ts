import { existsSync } from "node:fs";
import path from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { chapter, images, macos, savedVersions, updating, words, type Versions } from "./images.ts";

/** The annotation that tells the reporter (shots-reporter.ts) this run's versions. */
export const TAKEN = "taken with";

/**
 * The handbook's picture `images/<slug>.png`: compared with the saved one, or
 * saved by `npm run screenshots`. `mask`: what differs in each run.
 */
export async function capture(target: Page | Locator, slug: string, { mask }: { mask?: Locator[] } = {}): Promise<void> {
  const page = "page" in target ? target.page() : target;
  const name = `${slug}.png`;
  const file = path.join(images, name);
  if (!updating && !existsSync(file)) throw new Error(`${name} is missing. Take it with: npm --prefix e2e run screenshots`);
  const options = { animations: "disabled", scale: "device", mask, maskColor: "#24524f" } as const;
  const browser = page.context().browser()!;
  if (browser.browserType().name() !== "webkit") {
    if (updating) throw new Error("The pictures are taken in WebKit, which needs an unlocked screen. Unlock it and try again.");
    await target.screenshot({ ...options, path: test.info().outputPath(name) });
    return;
  }
  const now: Versions = { macos: macos(), webkit: browser.version() };
  const saved = savedVersions();
  const same = saved === null || words(saved) === words(now);
  test.info().annotations.push({ type: TAKEN, description: JSON.stringify(now) });

  if (updating && chapter && !same) throw new Error(`The saved pictures are from ${words(saved)}; this is ${words(now)}. Retake all: npm --prefix e2e run screenshots`);
  if (updating || same) await expect(target as Page).toHaveScreenshot(name, options);
  else await target.screenshot({ ...options, path: test.info().outputPath(name) });
}
