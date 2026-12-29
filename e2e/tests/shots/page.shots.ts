import { test } from "@playwright/test";
import { capture } from "../../support/capture.ts";

test("takes two pictures", async ({ page }) => {
  await page.setContent(`<body style="font: 13px -apple-system"><p>cthux</p><p>${process.env.SHOTS_TEXT}</p></body>`);
  await capture(page, "whole");
  await capture(page.locator("p").first(), "part");
});
