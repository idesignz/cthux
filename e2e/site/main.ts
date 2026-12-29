// node site/main.ts <repo> <out> <version> [<contact>]: writes the start page and the handbook's pages to <out>.
// With a contact, "Name <address>", they count their visits.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { buildSite } from "./build.ts";

const [repo, out, version, contact] = process.argv.slice(2);
if (!repo || !out || !version) {
  console.error("usage: node site/main.ts <repo> <out> <version> [<contact>]");
  process.exit(2);
}
if (existsSync(out) && readdirSync(out).length > 0 && !existsSync(path.join(out, "handbook/version.txt"))) {
  console.error(`${out} has other files in it: not emptied`);
  process.exit(1);
}
const book = path.join(repo, "docs/handbook");
const named = (dir: string, end: string) => readdirSync(dir).filter((f) => f.endsWith(end)).sort();
try {
  const files = buildSite(
    {
      index: readFileSync(path.join(book, "index.md"), "utf8"),
      chapters: new Map(named(book, ".md").filter((f) => f !== "index.md" && f !== "README.md").map((f) => [f, readFileSync(path.join(book, f), "utf8")])),
      images: new Map(named(path.join(book, "images"), ".png").map((f) => [f, readFileSync(path.join(book, "images", f))])),
      engraving: readFileSync(path.join(import.meta.dirname, "engraving.css"), "utf8"),
      style: readFileSync(path.join(import.meta.dirname, "style.css"), "utf8"),
      home: readFileSync(path.join(import.meta.dirname, "home.css"), "utf8"),
      icon: readFileSync(path.join(repo, "app/src-tauri/icon-src/icon-small.svg"), "utf8"),
      privacy: readFileSync(path.join(import.meta.dirname, "privacy.md"), "utf8"),
      count: readFileSync(path.join(import.meta.dirname, "count.js"), "utf8"),
    },
    version,
    contact,
  );
  rmSync(out, { recursive: true, force: true });
  for (const [file, content] of files) {
    mkdirSync(path.dirname(path.join(out, file)), { recursive: true });
    writeFileSync(path.join(out, file), content);
  }
  for (const page of ["index.html", "handbook/index.html"]) console.log(path.resolve(out, page));
} catch (e) {
  console.error((e as Error).message);
  process.exit(1);
}
