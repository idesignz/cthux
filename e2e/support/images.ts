// Where the handbook's pictures are, and which system they were taken on.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

/** `HANDBOOK_IMAGES`: only for the tests of the screenshots themselves. */
export const images = process.env.HANDBOOK_IMAGES ?? path.resolve(import.meta.dirname, "../../docs/handbook/images");
export const updating = process.env.UPDATE_SCREENSHOTS === "1";
/** Only this chapter is retaken. */
export const chapter = process.env.CHAPTER || null;

/** Fonts and their rendering come with these. */
export interface Versions {
  macos: string;
  webkit: string;
}

export const versionsFile = path.join(images, "taken-with.json");
export const macos = () => execFileSync("/usr/bin/sw_vers", ["-productVersion"], { encoding: "utf8" }).trim();
export const words = (v: Versions) => `macOS ${v.macos}, WebKit ${v.webkit}`;

/** What the saved pictures were taken with; null: there are none yet. */
export function savedVersions(): Versions | null {
  try {
    return JSON.parse(readFileSync(versionsFile, "utf8")) as Versions;
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw e;
  }
}
