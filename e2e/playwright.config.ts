import { fileURLToPath } from "node:url";
import { defineConfig } from "@playwright/test";
import { browserName } from "./support/browser.ts";
import { images, updating } from "./support/images.ts";

export default defineConfig({
  testDir: ".",
  testMatch: ["tests/**/*.spec.ts", "handbook/**/*.spec.ts"],
  workers: 4,
  fullyParallel: true,
  forbidOnly: true,
  retries: 0,
  reporter: [["list"], [fileURLToPath(new URL("support/shots-reporter.ts", import.meta.url))]],
  snapshotPathTemplate: `${images}/{arg}{ext}`,
  updateSnapshots: updating ? "changed" : "none",
  // On one system a page looks the same to the pixel; a changed word is some hundred of them.
  expect: { toHaveScreenshot: { maxDiffPixels: 50 } },
  use: {
    browserName,
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 2,
    locale: "en-US",
    actionTimeout: 10_000,
    contextOptions: { reducedMotion: "reduce" },
  },
});
