# Homepage and Releases Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A small homepage whose button downloads the newest GitHub release, and a script on this Mac that makes signed, notarized releases.

**Architecture:** `scripts/release.sh` has three commands (`prepare`, `build`, `publish`) and always works on `origin/main` in a worktree of its own. The homepage is one more page of the handbook's site generator in `e2e/site`, uploaded by `publish-handbook.sh`. The two meet only in the fixed download address.

**Tech Stack:** bash, `codesign`/`notarytool`/`stapler`/`hdiutil`, `gh`, Tauri 2, TypeScript run by Node, plain HTML and CSS.

**Spec:** `docs/superpowers/specs/2026-12-28-homepage-release-design.md`, mockup beside it (page `#p4`).

One pull request, `Closes #193`. Tasks 1–5 (releases) and 6–7 (homepage) don't depend on each other. Not in this plan: the "move to Applications" screen (#194), and the first signed release and going public (#195).

## Global Constraints

- Download address: `https://github.com/idesignz/cthux/releases/latest/download/cthux.dmg`. The file is always called `cthux.dmg`.
- Versions `X.Y.Z`, tags `vX.Y.Z`. The first release is 0.1.0.
- `minimumSystemVersion` is `26.0`. Apple silicon only.
- No secret, certificate name or private address in the repository. Notarization uses the keychain profile `cthux`.
- Never touch `~/.local/state/cthux`, `~/Applications/cthux.app` or a running cthux. Never open a built release app.
- No test uses the network, Apple, the real `gh` or the real build lock.
- No inline style or script in a page. The Content-Security-Policy stays as it is.
- Heavy cargo runs take the lock (see `CLAUDE.md`); `check.sh` takes it itself.
- All scripts pass `shellcheck -x`.

## Review Focus

1. A `build` that was killed, leaving its worktree or a mounted DMG: the next `build` cleans up and works (Task 3).
2. Apple answers `Invalid` although `notarytool` exits with 0: it counts as a failure, shows Apple's log and uploads nothing (Task 3).
3. `main` moves on between `build` and `publish`: the commit that was built is published, with its own notes (Task 4).
4. GitHub serves the new file at the fixed address only after some seconds: `publish` tries again before it complains (Task 4).
5. A phone 320 px wide: the page doesn't scroll sideways, and the button is visible at once (Task 6).

---

### Task 1: One home for the version, and what a signed app needs

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock`, `crates/*/Cargo.toml`, `app/src-tauri/Cargo.toml`, `app/src-tauri/tauri.conf.json`, `app/package.json`, `app/package-lock.json`
- Create: `app/src-tauri/Info.plist`, `app/src-tauri/entitlements.plist`

**Interfaces:**
- Produces: the line `version = "X.Y.Z"` under `[workspace.package]` in `Cargo.toml`, the only place with cthux's version. `app/src-tauri/entitlements.plist` for Task 3.

- [ ] **Step 1: Move the version.** Root `Cargo.toml` gets `[workspace.package]` with `version = "0.1.0"`. All six crates say `version.workspace = true`. Remove `version` from `tauri.conf.json` and from `app/package.json` and its lockfile (`npm --prefix app install --package-lock-only`).
- [ ] **Step 2: Set the system version.** `tauri.conf.json`: `"macOS": { "minimumSystemVersion": "26.0" }` in `bundle`.
- [ ] **Step 3: Add the Apple Events files.** `entitlements.plist` has exactly one key, `com.apple.security.automation.apple-events` = true. `Info.plist` (Tauri merges it) has `NSAppleEventsUsageDescription`: "A program in one of your sessions wants to control another app."
- [ ] **Step 4: Check it with a signoff bundle that isn't opened.**

Run: `scripts/signoff.sh up --no-open`, then `plutil -p "$HOME/.local/state/cthux-signoff/gh-193/cthux gh-193.app/Contents/Info.plist"`
Expected: `CFBundleShortVersionString => "0.1.0"`, `LSMinimumSystemVersion => "26.0"`, the Apple Events sentence. Then `scripts/signoff.sh destroy gh-193`.

If Tauri doesn't take the inherited version, `tauri.conf.json` keeps its own, and `prepare` in Task 2 sets both; say so in the commit.

- [ ] **Step 5: Commit** `build: one place for the version, macOS 26, Apple Events (#193)`

### Task 2: `release.sh prepare`

**Files:**
- Create: `scripts/release.sh`, `scripts/tests/release.test.sh`
- Modify: `scripts/check.sh` (`check_scripts` runs the new test)

**Interfaces:**
- Consumes: Task 1's version line; `die`, `main_checkout` from `scripts/lib/worktrees.sh`.
- Produces, in `release.sh`: `repo=idesignz/cthux`; `worktree=$main/.claude/worktrees/release`; `out=${CTHUX_RELEASE_DIR:-$HOME/.local/state/cthux-release}`; `version_at <commit>` (prints the version in that commit's `Cargo.toml`); `published` (prints the published versions, one per line, from `gh release list --json tagName,isDraft`); `fresh_worktree <commit>` (removes a leftover one, then makes it detached). In the test: `pass`, `fail`, `ok`, `refused`, `stand_in` as in `publish.test.sh`, a temporary origin and clone, and `$tmp/calls`, to which every stand-in appends its name and arguments.

- [ ] **Step 1: Write the failing tests.** `gh` is a stand-in that keeps releases as folders in `$tmp/releases`, `cargo` one that only logs.

```bash
refused "no version" "usage" scripts/release.sh prepare
refused "not X.Y.Z" "1.2" scripts/release.sh prepare 1.2
# with v0.2.0 published:
refused "not higher" "0.2.0" scripts/release.sh prepare 0.1.9
refused "the same" "0.2.0" scripts/release.sh prepare 0.2.0
ok "0.10.0 is higher than 0.2.0" scripts/release.sh prepare 0.10.0
```

After the last: `origin/workspace/release-0.10.0` has version 0.10.0 and `docs/releases/0.10.0.md` with `- <title>` for each pull request merged since `v0.2.0` and none before; the calls have `gh pr create` with the title `Release 0.10.0`; the clone's checkout, branches and worktrees are as before. Also: with nothing published and 0.1.0 already on main, `prepare 0.1.0` changes only the notes. With notes for that version on main, it is refused and says to run `build`.

- [ ] **Step 2: Run it.** `scripts/tests/release.test.sh`. Expected: FAIL, `scripts/release.sh` doesn't exist.
- [ ] **Step 3: Implement `prepare <version>`.** Compare with `sort -V`. Titles are the bodies of `git log --merges --first-parent`. Update the lockfile with `cargo update --workspace --offline`. Commit in the detached worktree and push `HEAD:refs/heads/workspace/release-<version>`, so no local branch is left. The commit and the pull request carry no `Closes`. A `trap` removes the worktree.
- [ ] **Step 4: Run it again, and `shellcheck -x scripts/release.sh scripts/tests/release.test.sh`.** Expected: all `ok`, no findings.
- [ ] **Step 5: Commit** `feat: release.sh prepares a version (#193)`

### Task 3: `release.sh build`

**Files:**
- Modify: `scripts/release.sh`, `scripts/tests/release.test.sh`

**Interfaces:**
- Consumes: Task 2's functions, Task 1's `entitlements.plist`, `app/scripts/copy-sidecars.sh`.
- Produces: `$out/<version>/cthux.dmg` and `$out/<version>/built` with the two lines `commit=<40 hex>` and `sha256=<64 hex>`; a draft release `v<version>` with the asset `cthux.dmg`. `build --local` writes to `$out/local/` and never calls `gh` or `notarytool`.

- [ ] **Step 1: Write the failing tests.** Stand-ins: `security`, `codesign`, `xcrun`, `hdiutil`, `spctl`, `ditto`, `lockf` (runs its command), and in the temporary repository `scripts/check.sh`, `app/scripts/copy-sidecars.sh`, `app/node_modules/.bin/tauri` (makes an app with the five programs) and `npm`. `$tmp/break` names the call that fails.

| Test | Expected |
|---|---|
| no notes for the version | refused, names `release.sh prepare`; `check.sh` not called |
| version already published | refused, says it is published; `check.sh` not called |
| no "Developer ID Application" certificate | refused, names `docs/releases/README.md` |
| two certificates, none named in `release.env` | refused, names `CTHUX_SIGN_IDENTITY` |
| no notary profile; `gh` not logged in | each refused with what to do |
| everything is fine | the draft exists, for origin/main's commit, with that commit's notes; `built` has the DMG's real sha256 |
| the clone has other local commits and changes | they aren't in the build |
| each of check, tauri, codesign, notarytool, stapler, hdiutil, spctl breaks | fails, names the step, no `gh release create` |
| notarytool prints `"status": "Invalid"`, exits 0 | fails, prints the output of `notarytool log`, no upload |
| the upload breaks | fails, and no draft is left |
| a draft of the same version is there | replaced; one release is left |
| a leftover worktree and a DMG still mounted at the script's mount point | the build works |
| the app's version differs, or a program is missing | fails at the test of the DMG |
| `build --local` without certificate, notes or `gh` | makes `$out/local/cthux.dmg`; no `gh`, no `notarytool`, no `spctl` in the calls |

- [ ] **Step 2: Run it.** Expected: FAIL at the first `build` test.
- [ ] **Step 3: Implement `build [--local]`.** The order is the spec's. What the spec leaves open:
  - `~/.config/cthux/release.env` (`CTHUX_RELEASE_ENV` overrides the path) may set `CTHUX_SIGN_IDENTITY`. `--local` signs with `-`, without a timestamp.
  - Run `npm --prefix app ci` in the worktree before bundling, also when `check.sh` cloned packages. Bundle under `lockf -k /private/tmp/cthux-check.lock` with `scripts/copy-sidecars.sh` and `tauri build --bundles app --config src-tauri/tauri.bundle.conf.json`.
  - Sign inside out: `cthux-brief`, `cthux-hook`, `cthux-holder`, `rlyehd`, then the app. Always `--force --options runtime`. The helpers get `--identifier org.idesignz.cthux.<name>`. The entitlements go to the app, `rlyehd` and `cthux-holder`, as macOS may hold any of them responsible for a session.
  - Notarize with `xcrun notarytool submit <file> --keychain-profile cthux --wait --output-format json`, the app as a `ditto -c -k --keepParent` archive. Only the status `Accepted` counts.
  - DMG: `hdiutil create -volname cthux -srcfolder <folder with cthux.app and a link to /Applications> -format UDZO`.
  - Test: on a copy with `xattr -w com.apple.quarantine "0083;00000000;Safari;"`, mounted with `-nobrowse -readonly -mountpoint <in $out>`. `spctl -a -vv -t open --context context:primary-signature` for the DMG, `spctl -a -vv -t exec` for the app, `codesign --verify --deep --strict`, `stapler validate` for both. The same team in all five programs.
  - Upload: delete an existing release only if `isDraft` is true, then `gh release create v<version> --draft --target <commit> --title "cthux <version>" --notes-file …`. Delete the draft if that fails.
  - One `trap` unmounts and removes the worktree. Every step prints one line when it starts.
- [ ] **Step 4: Run the tests and shellcheck.** Expected: all `ok`.
- [ ] **Step 5: Commit** `feat: release.sh builds, signs and uploads a draft (#193)`

### Task 4: `release.sh publish`

**Files:**
- Modify: `scripts/release.sh`, `scripts/tests/release.test.sh`

**Interfaces:**
- Consumes: Task 3's `built` file and draft. Publishes the newest version in `$out` that has a draft; `publish <version>` names one.

- [ ] **Step 1: Write the failing tests** (stand-ins for `curl` and `sleep`):

| Test | Expected |
|---|---|
| nothing built, or no draft | refused, names `release.sh build` |
| the draft's file differs from the built one | refused, still a draft |
| the draft's commit isn't the built one | refused, still a draft |
| the answer isn't the version | nothing changes |
| the answer is the version | published as latest; version, commit and notes were shown before |
| `main` moved on after `build` | the built commit is published |
| private repository | exit 0, says that nobody else can load it yet |
| public, right file at the third try | exit 0 |
| public, never the right file | exit 1, says it is published but the address doesn't give this file |
| published already | refused |

- [ ] **Step 2: Run it.** Expected: FAIL at the first `publish` test.
- [ ] **Step 3: Implement `publish [version]`.** It asks "Type <version> to publish it:" and reads one line from stdin. Publish with `gh release edit v<version> --draft=false --latest`. Visibility from `gh repo view --json visibility`. Load the address with `curl -fsSL`, without a login, up to 6 times, 5 seconds apart, and compare the sha256.
- [ ] **Step 4: Run the tests and shellcheck.** Expected: all `ok`.
- [ ] **Step 5: Commit** `feat: release.sh publishes the draft (#193)`

### Task 5: How to make a release

**Files:**
- Create: `docs/releases/README.md`
- Modify: `CLAUDE.md`

- [ ] **Step 1: Look up Apple's current steps** for a Developer ID Application certificate and an App Store Connect API key for `notarytool`. Don't write them from memory.
- [ ] **Step 2: Write `docs/releases/README.md`:** once per Mac (certificate, `xcrun notarytool store-credentials cthux …`, how to check both), making a release (`prepare`, notes, merge, `build`, try, `publish`), what to try (the spec's "Trying a release", with the warning that opening it takes over the installed cthux), and the spec's "Going public" list.
- [ ] **Step 3: Update `CLAUDE.md`,** at most ten lines: `scripts/release.sh` under Commands; a section "Releases" that points to the README, says that a release's pull request needs no issue, and that `publish` and opening a release app happen only when the user says so.
- [ ] **Step 4: Commit** `docs: how to make a release (#193)`

### Task 6: The homepage

**Files:**
- Create: `e2e/site/home.ts`, `e2e/site/home.css`, `e2e/site/engraving.css`
- Modify: `e2e/site/build.ts`, `e2e/site/main.ts`, `e2e/site/style.css`, `e2e/site/build.test.ts`, `e2e/site/privacy.md`

**Interfaces:**
- Produces: `homePage(picture: { width: number; height: number }, counted: boolean): string` in `home.ts`. `Source` gets `engraving: string` and `home: string` (CSS). `buildSite` also returns `index.html` and `home.css`. `handbook/style.css` is `engraving` + `style`, `home.css` is `engraving` + `home`.

- [ ] **Step 1: Write the failing tests** in `build.test.ts`. `source()` gets the two CSS texts and the picture `arranged.png`; the list of files gets `index.html`, `home.css` and the picture.

```ts
const home = (contact?: string) => buildSite(source(), "v1", contact).get("index.html") as string;

test("the homepage's button loads the newest release", () => {
  assert.match(home(), /<a class="get" href="https:\/\/github\.com\/idesignz\/cthux\/releases\/latest\/download\/cthux\.dmg">Download for Mac<\/a>/);
  assert.equal(home().match(/class="get"/g)!.length, 1);
  assert.match(home(), /<h1>See which session needs you<\/h1>/);
  assert.match(home(), /For Macs with Apple silicon and macOS 26 or later\./);
});

test("everything the homepage needs is there", () => {
  for (const contact of [undefined, CONTACT]) {
    const files = buildSite(source(), "v1", contact);
    for (const [, link] of home(contact).matchAll(/(?:href|src)="(?!https:)([^"#]+)"/g)) {
      assert.ok(files.has(link!.endsWith("/") ? `${link}index.html` : link!), link);
    }
  }
});

test("the homepage counts and links to privacy only with a contact", () => {
  assert.doesNotMatch(home(), /<script|privacy/i);
  assert.match(home(CONTACT), /<script src="handbook\/count\.js" defer><\/script>/);
  assert.match(home(CONTACT), /<a href="handbook\/privacy\/">Privacy<\/a>/);
});

test("nothing inline, which the security policy would block", () => {
  assert.doesNotMatch(home(CONTACT), /\sstyle=|<style|\son\w+=|<script(?![^>]* src=)/);
});

test("the homepage's picture has to exist", () => {
  assert.throws(() => buildSite(source("Text.", { images: new Map([["shot.png", PICTURE]]) }), "v1"), /arranged\.png/);
});
```

The existing test about reduced motion reads `engraving.css` instead of `style.css`.

- [ ] **Step 2: Run it.** `npm --prefix e2e run test:site`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.** Texts, links and order are the spec's, exactly. `engraving.css` takes over from `style.css` what both pages share: `:root`, `box-sizing`, links, focus, the ink of `.tentacles`, `.hatching` and `.hole`, and the swaying; where the tentacles stand stays with each page. `home.css` starts from the mockup's `#p4` rules. The head has title "cthux", the sentence as description, and `og:title`, `og:description`, `og:image` (`https://cthux.app/handbook/images/arranged.png`), `og:url` (`https://cthux.app/`). The picture has its size and the alt text "cthux with five sessions on its canvas. One of them needs an answer." `main.ts` reads the new files and prints both pages' paths.
- [ ] **Step 4: Change `privacy.md`:** "Visits to these pages are counted, to see which are read." And a paragraph of its own: "The download comes from GitHub. When you click the button, GitHub sees the request, as with every visit there."
- [ ] **Step 5: Run** `npm --prefix e2e run test:site && npm --prefix e2e run typecheck && npm --prefix e2e run site`. Expected: PASS.
- [ ] **Step 6: Look at it** in WebKit and Chromium with Playwright, at 1440×900, 1000×800, 390×844 and 320×568. At each: `document.documentElement.scrollWidth <= innerWidth`, the button is inside the first screen, the tentacles' roots are hidden behind the picture and nothing covers it. Compare with the mockup. Look at a handbook page as well: it is as before.
- [ ] **Step 7: Commit** `feat: a homepage with the download (#193)`

### Task 7: Putting it online, and the handbook

**Files:**
- Modify: `scripts/publish-handbook.sh`, `scripts/tests/publish.test.sh`, `scripts/handbook-server/Caddyfile`, `docs/handbook/01-first-session.md`, `docs/handbook/README.md`

- [ ] **Step 1: Write the failing test** in `publish.test.sh`, after "it publishes": `$ROOT/current/index.html` has `releases/latest/download/cthux.dmg`, and `$ROOT/current/home.css` exists.
- [ ] **Step 2: Run it.** `scripts/tests/publish.test.sh`. Expected: FAIL, no `index.html`.
- [ ] **Step 3: Pack `handbook index.html home.css`** in `publish-handbook.sh`. In the Caddyfile, remove the redirect of `/` and its comment. `receive.sh` stays. Don't change the server and don't publish: that is #195.
- [ ] **Step 4: Add "Install cthux"** as the first section of `01-first-session.md`. Needs a Mac with Apple silicon and macOS 26 or later; download from [cthux.app](https://cthux.app/); open the file and drag cthux to Applications; open it from there. Marks: `untested: only macOS can install an app; try it before a release`. The link goes to the homepage, not to the file, so it leads somewhere before the release, too. How to update isn't written yet: the spec wants it tried first, and that is on #195's list. Add the homepage to the handbook README's line about `run site`.
- [ ] **Step 5: Run** `scripts/tests/publish.test.sh && npm --prefix e2e run check && npm --prefix e2e run test:site`. Expected: PASS.
- [ ] **Step 6: Commit** `feat: the homepage is published with the handbook (#193)`

### Task 8: For real

- [ ] **Step 1:** `scripts/check.sh`. Expected: `All checks passed.`
- [ ] **Step 2: `build --local`.** It builds `origin/main`, which doesn't have Task 1 yet. So run it in a temporary clone of this repository whose `origin/main` is this branch. Expected: `$out/local/cthux.dmg`. Mount it without opening the app: five programs, version 0.1.0, `codesign --verify --deep --strict` passes, the hardened runtime is on.
- [ ] **Step 3: Signoff.** Open `e2e/site/out/index.html` for the user, and name what to try: the look, a narrow window, the links. The button gives a 404 until #195.
- [ ] **Step 4: Update #195:** "how to update" goes into the handbook after it was tried.
- [ ] **Step 5:** Once the user agrees, push and open the pull request as in `CLAUDE.md`, step 7.
