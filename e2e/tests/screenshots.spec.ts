import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { expect, test as base } from "@playwright/test";

interface Shots {
  images: string;
  /** Takes the pictures of ./shots, as `npm test` or `npm run screenshots` would. */
  run(text: string, env?: Record<string, string>): Promise<{ code: number; out: string }>;
}

const test = base.extend<{ shots: Shots }>({
  shots: async ({}, use, info) => {
    const images = info.outputPath("images");
    const run: Shots["run"] = (text, env = {}) =>
      new Promise((resolve) => {
        const { UPDATE_SCREENSHOTS: _u, CHAPTER: _c, HANDBOOK_BROWSER: _b, ...rest } = process.env;
        execFile(
          process.execPath,
          ["node_modules/@playwright/test/cli.js", "test", "-c", "tests/shots"],
          { cwd: path.resolve(import.meta.dirname, ".."), env: { ...rest, HANDBOOK_IMAGES: images, SHOTS_OUTPUT: info.outputPath("inner"), SHOTS_TEXT: text, HANDBOOK_BROWSER: "webkit", ...env } },
          (error, stdout, stderr) => resolve({ code: error ? 1 : 0, out: stdout + stderr }),
        );
      });
    await use({ images, run });
  },
});

const UPDATE = { UPDATE_SCREENSHOTS: "1" };
const OTHER = JSON.stringify({ macos: "1.2", webkit: "3.4" });

test("an update saves the pictures, and the same page passes", async ({ shots }) => {
  expect(await shots.run("three sessions", UPDATE)).toMatchObject({ code: 0 });
  expect(["whole.png", "part.png"].map((f) => existsSync(path.join(shots.images, f)))).toEqual([true, true]);
  expect(JSON.parse(await readFile(path.join(shots.images, "taken-with.json"), "utf8"))).toEqual({ macos: expect.stringMatching(/^\d+\./), webkit: expect.stringMatching(/^\d+\./) });
  const again = await shots.run("three sessions");
  expect(again).toMatchObject({ code: 0 });
  expect(again.out).not.toContain("not compared");
});

test("one word that changed fails, and leaves the saved picture alone", async ({ shots }) => {
  await shots.run("three sessions", UPDATE);
  const saved = await readFile(path.join(shots.images, "whole.png"));
  const r = await shots.run("seven sessions");
  expect(r.code).toBe(1);
  expect(r.out).toContain("whole.png");
  expect(await readFile(path.join(shots.images, "whole.png"))).toEqual(saved);
});

test("pictures from other versions aren't compared, and it says so once", async ({ shots }) => {
  await shots.run("three sessions", UPDATE);
  await writeFile(path.join(shots.images, "taken-with.json"), OTHER);
  const r = await shots.run("seven sessions");
  expect(r.code).toBe(0);
  expect(r.out.match(/Screenshots taken but not compared: the saved ones are from macOS 1\.2, WebKit 3\.4; this is macOS \d\S*, WebKit \d\S*\./g)).toHaveLength(1);
});

test("a picture that isn't saved fails, on any version", async ({ shots }) => {
  await shots.run("three sessions", UPDATE);
  await rm(path.join(shots.images, "part.png"));
  for (const versions of [null, OTHER]) {
    if (versions) await writeFile(path.join(shots.images, "taken-with.json"), versions);
    const r = await shots.run("three sessions");
    expect(r.code).toBe(1);
    expect(r.out).toContain("part.png is missing. Take it with: npm --prefix e2e run screenshots");
    expect(existsSync(path.join(shots.images, "part.png"))).toBe(false);
  }
});

test("one chapter alone isn't retaken on other versions", async ({ shots }) => {
  await shots.run("three sessions", UPDATE);
  const saved = await readFile(path.join(shots.images, "whole.png"));
  await writeFile(path.join(shots.images, "taken-with.json"), OTHER);
  const r = await shots.run("seven sessions", { ...UPDATE, CHAPTER: "01" });
  expect(r.code).toBe(1);
  expect(r.out).toContain("Retake all: npm --prefix e2e run screenshots");
  expect(await readFile(path.join(shots.images, "whole.png"))).toEqual(saved);
  // All of them are fine, and then the versions are the new ones.
  expect(await shots.run("seven sessions", UPDATE)).toMatchObject({ code: 0 });
  expect(await readFile(path.join(shots.images, "taken-with.json"), "utf8")).not.toContain("1.2");
});

test("in Chromium nothing is compared or saved", async ({ shots }) => {
  await shots.run("three sessions", UPDATE);
  const saved = await readFile(path.join(shots.images, "whole.png"));
  const chromium = { SHOTS_BROWSER: "chromium", HANDBOOK_BROWSER: "chromium" };
  const r = await shots.run("seven sessions", chromium);
  expect(r.code).toBe(0);
  expect(r.out).toContain("these tests ran in Chromium, and no screenshots were compared");
  const update = await shots.run("seven sessions", { ...chromium, ...UPDATE });
  expect(update.code).toBe(1);
  expect(update.out).toContain("needs an unlocked screen");
  expect(await readFile(path.join(shots.images, "whole.png"))).toEqual(saved);
});
