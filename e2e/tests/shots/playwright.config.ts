// For ../screenshots.spec.ts, which runs it with images of its own.
import config from "../../playwright.config.ts";

export default { ...config, testDir: ".", testMatch: "page.shots.ts", use: { ...config.use, browserName: process.env.SHOTS_BROWSER ?? "webkit" }, outputDir: process.env.SHOTS_OUTPUT };
