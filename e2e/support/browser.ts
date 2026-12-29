import { execFileSync } from "node:child_process";

/** While the screen is locked, macOS gives WebKit no mouse moves, and its clicks land elsewhere. */
export const locked = () => /<key>IOConsoleLocked<\/key>\s*<true\/>/.test(execFileSync("/usr/sbin/ioreg", ["-n", "Root", "-d1", "-a"], { encoding: "utf8" }));

/** WebKit is the app's engine. Chromium stands in for it while the screen is locked. */
export const browserName = (process.env.HANDBOOK_BROWSER ?? (locked() ? "chromium" : "webkit")) as "webkit" | "chromium";
// The workers read this file again, and the screen may be locked by then.
process.env.HANDBOOK_BROWSER = browserName;
