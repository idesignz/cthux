import { writeFileSync } from "node:fs";
import type { FullResult, Reporter, TestCase } from "@playwright/test/reporter";
import { browserName, locked } from "./browser.ts";
import { TAKEN } from "./capture.ts";
import { chapter, savedVersions, updating, versionsFile, words, type Versions } from "./images.ts";

/** Notes what the pictures were taken with, or says that they weren't compared. */
export default class ShotsReporter implements Reporter {
  private now: Versions | null = null;

  onTestEnd(test: TestCase) {
    const taken = test.annotations.find((a) => a.type === TAKEN)?.description;
    if (taken) this.now = JSON.parse(taken) as Versions;
  }

  onEnd(result: FullResult) {
    if (browserName === "chromium") console.log("The screen was locked, so these tests ran in Chromium, and no screenshots were compared. Run them again in WebKit with the screen unlocked.");
    else if (result.status !== "passed" && locked()) console.log("The screen is locked: if that happened during the run, WebKit's clicks went astray. Run it again.");
    if (!this.now) return;
    const saved = savedVersions();
    if (updating) {
      if (result.status === "passed" && (!chapter || !saved)) writeFileSync(versionsFile, `${JSON.stringify(this.now, null, 2)}\n`);
    } else if (saved && words(saved) !== words(this.now)) {
      console.log(`Screenshots taken but not compared: the saved ones are from ${words(saved)}; this is ${words(this.now)}.`);
    }
  }
}
