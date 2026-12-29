# Publish the handbook Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** anyone can read the handbook at `https://cthux.app/handbook/`, and one command puts what is on `origin/main` there.

**Architecture:** `e2e/site` turns the chapters into a map of files (pure) and writes them to a folder. `scripts/publish-handbook.sh` does that with an export of `origin/main` and pipes the result over SSH into the container, where `receive.sh` unpacks it next to the old version and switches a symlink. Caddy serves that symlink.

**Tech Stack:** TypeScript on Node 26, `marked` 18.4.4 (exact), `node --test`, bash, Caddy from Debian 13.

**Spec:** `docs/superpowers/specs/2026-12-25-publish-handbook-design.md`

## Global Constraints

- No JavaScript in the pages, nothing from other servers, no tracking, no search.
- No server name, address or container number in the repository. They are in `~/.config/cthux/publish.env`.
- Published is only what is on `origin/main`. If anything fails before the switch, the old pages stay.
- Addresses have no chapter number, so they survive reordering: `01-first-session.md` → `/handbook/first-session/`.
- Colours from `app/ui/src/styles.css`: `#0f3b3a`, `#0a2b2a`, `#134846`, text `#ece6d6`, accent `#39ff9f`, amber `#ffb347`. System fonts.

## Review Focus

- A `<!-- … -->` or `<b>` inside a code block or inline code: shown as typed, neither removed nor refused (task 1).
- A mark in the middle of a paragraph or in a table cell: gone, and the text around it whole (task 1).
- A link with an anchor, `02-finding-sessions.md#go-to-a-session`: works, and an anchor that doesn't exist fails the build (task 1).
- A wide table or picture on a phone: the page itself doesn't scroll sideways (task 1, looked at in a browser).
- The connection breaks during the upload: the old pages stay, and the next run works (task 2).

---

### Task 1: The pages

**Files:** Create `e2e/site/build.ts`, `e2e/site/build.test.ts`, `e2e/site/main.ts`, `e2e/site/style.css`. Modify `e2e/package.json`, `e2e/package-lock.json`, `.gitignore` (`e2e/site/out/`), `scripts/check.sh`, `docs/handbook/index.md`, `docs/handbook/README.md`.

**Interfaces — Produces:**
```ts
export interface Source {
  index: string;
  chapters: Map<string, string>;     // "01-a.md" → Markdown
  images: Map<string, Uint8Array>;   // "shot.png" → bytes
  style: string;
  icon: string;                      // SVG
}
/** By path below the web root. Throws one Error that lists every problem, a line each. */
export function buildSite(source: Source, version: string): Map<string, string | Uint8Array>;
/** Only the chunks that make up the picture: IHDR PLTE tRNS IDAT IEND gAMA cHRM sRGB iCCP pHYs. */
export function cleanPng(png: Uint8Array): Uint8Array;
```
`node site/main.ts <repo> <out> <version>` empties `<out>` and writes the files. `npm --prefix e2e run site` does it for this checkout into `e2e/site/out`, version `local`.

Files made: `handbook/index.html`, `handbook/<slug>/index.html`, `handbook/images/*.png`, `handbook/style.css`, `handbook/icon.svg`, `handbook/version.txt` (the version and a line break). Links between them are relative.

- [ ] **Step 1: Failing tests** in `build.test.ts`, with a made-up source of two chapters:
  - paths: exactly the files above, for `01-a.md` and `02-b.md` → `handbook/a/`, `handbook/b/`
  - the order and names of the menu are those of the links in `index.md`; the current page has `aria-current="page"`
  - `a` has a next and no previous, `b` the other way round
  - marks at the end, in the middle of a paragraph and in a table cell are gone; `` `<!-- x -->` `` and a code block with `<b>` come out escaped
  - `[B](02-b.md#go-on)` becomes `../b/#go-on`; from the index `b/`
  - each of these throws and names the file: a chapter not in `index.md`, a link to a missing chapter, a missing anchor, a missing picture, a link to `README.md`, raw HTML in a chapter, a comment that doesn't end
  - `<title>` is the chapter's heading and `cthux handbook`; `lang="en"`; no `<script`, and no `src` or `href` to another server
  - `cleanPng` drops `tEXt`, `iTXt`, `zTXt`, `eXIf` and `tIME`, keeps the rest byte for byte, and throws on what isn't a PNG
- [ ] **Step 2:** `node --test site/build.test.ts` in `e2e`: fails, no `build.ts`.
- [ ] **Step 3: Build it.** `npm --prefix e2e install --save-exact marked@18.4.4` (a dependency, not a dev one: publishing installs only those). Marks are removed through marked's `html` token, never by a search over the text. Menu on the left; above the text on narrow screens; tables scroll in their own box.
- [ ] **Step 4:** Tests pass. Add `"site"` and `"test:site": "node --test \"site/**/*.test.ts\""` to `package.json`. In `check.sh`, `check_handbook` runs `test:site` and `site` after `install_packages e2e`.
- [ ] **Step 5: The texts.** Remove "How that works, and how to write a chapter: README." from `index.md`. In the README, add under Commands: `npm --prefix e2e run site` (the pages, to look at) and `scripts/publish-handbook.sh` (publishes what is on main).
- [ ] **Step 6:** `npm --prefix e2e run check`, `typecheck` and `site` pass. Look at every page in a browser, 1280 and 390 px wide.
- [ ] **Step 7: Commit** `feat: the handbook as web pages (#157)`.

### Task 2: Publishing

**Files:** Create `scripts/publish-handbook.sh`, `scripts/handbook-server/receive.sh`, `scripts/handbook-server/Caddyfile`, `scripts/tests/publish.test.sh`. Modify `scripts/check.sh`.

**Interfaces:**
- Consumes: `node site/main.ts <repo> <out> <version>`.
- `publish.env`: `HANDBOOK_SSH` (SSH host), `HANDBOOK_CONTAINER` (number), `HANDBOOK_URL` (ends in `/handbook/`). `$CTHUX_PUBLISH_ENV` names another file, for tests.
- `receive.sh <version>`: a tar.gz on stdin. Unpacks to `$ROOT/releases/<time>-<version>` (`ROOT` defaults to `/srv/handbook`), refuses it without `handbook/index.html` and a matching `version.txt`, switches `$ROOT/current` with `mv -T`, and keeps the newest three. In the container it is `/usr/local/bin/receive-handbook`.

- [ ] **Step 1: Failing tests** in `publish.test.sh`, in a temporary repository with an `origin`, with stand-ins for `ssh`, `curl` and `npm` first in `PATH`:
  - publishes the commit of `origin/main`, although the checkout has a newer commit and changed files
  - no `publish.env`: exit 1, and it names the file and the three settings
  - the build fails: `ssh` is never called
  - half an archive: exit 1, `current` is what it was, nothing left in `releases`; the next run works
  - the site answers with another version: exit 1, and it says that the pages were switched but the site doesn't show them
  - four runs leave three releases, and `current` is the last
- [ ] **Step 2:** They fail.
- [ ] **Step 3: Write both scripts.** Export with `git fetch origin` and `git archive origin/main docs/handbook e2e app/src-tauri/icon-src` into `mktemp -d`; there `npm ci --omit=dev --ignore-scripts`. `receive.sh` runs on Linux, and its test on a Mac: where `mv -T` is missing, the test uses `gmv` or replaces it by `mv -h`.
- [ ] **Step 4: Caddyfile.** `cthux.app` serves `/srv/handbook/current`; `/` → `/handbook/` with 302 (a start page may come); `www.cthux.app` → `https://cthux.app{uri}` with 301. Headers: `Content-Security-Policy "default-src 'none'; img-src 'self'; style-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"`, `X-Content-Type-Options nosniff`, `Referrer-Policy no-referrer`, `Cache-Control no-cache`. No access log, no admin API.
- [ ] **Step 5:** Tests and `shellcheck` pass; `check.sh` runs both (`scripts/handbook-server/*.sh` too).
- [ ] **Step 6: Commit** `feat: one command publishes the handbook (#157)`.

### Task 3: The container

Done on the server, and described there: a small container with Caddy, tested from inside before it got an address. The Mac has its details in `~/.config/cthux/publish.env`.

### Task 4: Going online

- [ ] **Step 1: Signoff.** `npm --prefix e2e run site`; the user looks at the pages.
- [ ] **Step 2:** The user sets the DNS records: A for `cthux.app` and `www`, DNS only, no AAAA. Check them with two public resolvers.
- [ ] **Step 3: The proxy** in front of it gets the two host names. Every other host name answers as before.
- [ ] **Step 4:** Start Caddy; the certificate arrives. The "is coming" page, both redirects and `http://` work from outside.
- [ ] **Step 5:** `scripts/check.sh`. Push, pull request with `Closes #157`, try the merge.
- [ ] **Step 6:** After the user's merge: `scripts/publish-handbook.sh`, look at the live site, then the `after-merge` skill.
