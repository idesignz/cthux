# A homepage with a download, and a script that makes releases

Issue #193, part of #153. Decided with the user on 2026-12-28. What is marked *(our call)* was not discussed one by one; the user sees it here.

## Why

Strangers should be able to get cthux: open a page, press one button, open the app. Today there is no page, no release and no signed build.

It is built as if the repository were already public. The user advertises it only once it is.

## Goals

- A very small homepage on cthux.app. Its focus is the download.
- The button downloads the newest release from GitHub.
- A proper release process that runs on this Mac only: no GitHub Actions, no other build server.
- A downloaded cthux opens without a warning that blocks it: signed and notarized.

## Not goals

- cthux doesn't update itself. That becomes an issue of its own.
- No build for Intel Macs, no Homebrew, no App Store.
- Licence, README, contributions, and the privacy check of files and history stay in #153.

It would be a failure if a half-finished or unsigned build could reach the download button, if a release could break the website, or if making a release touched the user's running cthux.

## Approaches

- **A. A fixed download address (chosen).** The button points to `https://github.com/idesignz/cthux/releases/latest/download/cthux.dmg`. A release never touches the website, so the two can't get out of step. The page shows no version number or file size, only a link to what's new.
- **B. The release also rebuilds the page**, with version, size and date. The page says more, but a release then needs the web server as well, and when that step fails the page offers the old version.
- **GitHub Pages** was dropped: a second host next to the user's own server, which already serves the handbook at the same address.

## The homepage

The user chose the look from mockups: the handbook's engraving style, with the app below. The chosen one is page 4 in `2026-12-28-homepage-mockup.html` beside this file (`#p4` in its styles; `@@…@@` stands for the icon and the tentacles).

    [icon] cthux

    See which                              big tentacles,
    session needs you                      rising from behind
    cthux is a Mac app that puts …         the app's picture
    [ Download for Mac ]
    For Macs with Apple silicon … What's new

    +------------------------------------------------+
    |  picture of the app, full width                |
    +------------------------------------------------+
    Handbook   GitHub   Privacy

- **Text**, as approved:
  - Headline: "See which session needs you"
  - "cthux is a Mac app that puts your terminals and Claude Code sessions on one canvas. Each says whether it is working, idle or waiting for you."
  - Button: "Download for Mac"
  - Below it: "For Macs with Apple silicon and macOS 26 or later." and the link "What's new" to `https://github.com/idesignz/cthux/releases/latest`
- **Links at the bottom:** Handbook (`/handbook/`), GitHub (the repository), Privacy (`/handbook/privacy/`). The download is the only button.
- **Look:** white paper, ink `#0d3b45`, Charter, as in `e2e/site/style.css`. The button is filled with the ink. The tentacles are those of `e2e/site/tentacles.ts`. They stand to the right of the text, and their roots are hidden behind the top edge of the picture. Nothing covers the picture. They sway as in the handbook, and not with reduced motion.
- **Narrow screens:** one column: text, button, tentacles, picture, links. The button is visible without scrolling on a phone.
- **Picture:** `docs/handbook/images/arranged.png`. The handbook's tests take it, so it follows the app.
- **Size of the content:** 1240 px wide at most.

How it is made *(our call)*:

- `e2e/site/build.ts` also writes `index.html` and its own stylesheet to the root, next to `handbook/`. `publish-handbook.sh` uploads both together. The server's `receive.sh` takes such an archive already; the script's `tar` has to include the new files.
- No inline style and no inline script: the server's Content-Security-Policy forbids them. The policy stays as it is.
- The page counts visits with the handbook's `count.js`, only when the site is built with a contact, as today. The privacy page says "these pages" instead of "this handbook", and that the download comes from GitHub, which sees the request. Clicks on the button aren't counted; GitHub counts downloads.
- It has a title, a description, and the tags for a link preview with the app's picture.
- The mark check of the handbook doesn't cover this page. Its text only repeats what `index.md` claims there with a test. `build.test.ts` tests the page: the address of the button, that every local link and file exists, and that there is nothing inline.

**Until the repository is public**, `/` keeps redirecting to `/handbook/`. The page can be online behind the redirect without anyone seeing it. The change of `scripts/handbook-server/Caddyfile` that removes the redirect is part of this work, but it is put on the server only at the end (see "Going public").

## Releases

One script, `scripts/release.sh`, in the style of `signoff.sh` and `publish-handbook.sh`.

    scripts/release.sh prepare 0.2.0    a pull request with the version and what's new
    scripts/release.sh build            build, sign, notarize, test, upload as a draft
    scripts/release.sh publish          make the draft public

### Version

- The version has one home: `[workspace.package]` in the root `Cargo.toml`. The crates inherit it, and `tauri.conf.json` names none, so Tauri takes it from the crate. The number in `app/package.json` is not shown anywhere; it goes, if npm and Tauri allow it.
- Versions are `X.Y.Z`, tags `vX.Y.Z`. The first release is 0.1.0.
- What's new is in `docs/releases/X.Y.Z.md`, for users and in plain English. It is reviewed in the pull request and becomes the text of the release.

### `prepare <version>`

Works in a temporary worktree from `origin/main`, on the branch `workspace/release-<version>`. It sets the version (and `Cargo.lock`), writes `docs/releases/<version>.md` with the titles of the pull requests merged since the last tag as a start, commits, pushes and opens the pull request. Whoever makes the release turns that list into proper text there. The user merges it.

It refuses a version that isn't higher than the last release. If `main` has the version already, as for 0.1.0, only the notes are added. A release needs no issue: `CLAUDE.md` says so.

### `build`

Always builds `origin/main` in a detached worktree of its own, never what is checked out. In order:

1. **Before anything slow:** the version has notes and no published release; the certificate and the notarization key are there; `gh` is logged in. Anything missing is named, with what to do.
2. **Check:** `scripts/check.sh` in that worktree. It can't be skipped.
3. **Build:** the release build of the app with its helper programs, under the build lock. `check.sh` takes that lock itself, so it runs outside it.
4. **Sign:** every program and the bundle, with the Developer ID certificate, the hardened runtime and a timestamp.
5. **Notarize:** the app, then staple it. Pack it into `cthux.dmg` with a link to Applications, sign, notarize and staple that, too. So the app also opens offline.
6. **Test the DMG as a download:** mark it as downloaded from the internet, mount it, and have macOS assess both the DMG and the app (`spctl`, `codesign --verify --strict`, `stapler validate`). Compare the version, and check that all five programs are inside and signed by the same team.
7. **Upload** as a draft release for exactly that commit. A draft has no tag yet and nobody else sees it.

Running it again replaces the draft of the same version. It never changes a published release. A failure leaves no draft behind that looks complete, and says at which step it stopped; Apple's log is shown when notarizing fails.

`build --local` *(our call)* does steps 2 to 6 without Apple: signed only for this Mac, not notarized, the assessment left out, nothing uploaded. With it the script can be tried before the certificate exists.

### `publish`

Shows version, commit and notes, and asks. Then it downloads the draft's DMG, compares it with the one that was built, and publishes it as the latest release; GitHub makes the tag. Finally it loads the button's address without a login and checks that it gives this file. While the repository is private that can't work: the script says so and doesn't fail.

Publishing is the user's step. Claude runs it only when they say so.

### Trying a release

The user tries the draft's DMG before `publish`: it opens without a blocking warning, a session starts, and an update over an older version keeps the sessions. It has the real cthux's identifier, so opening it on this Mac takes over the installed one. That is an install, and only happens when the user says so. Another Mac or another user account is better for the first try.

### Signing details *(our call)*

- **Nothing secret is in the repository.** The certificate and the notarization login (`xcrun notarytool store-credentials cthux`) are in the keychain. The script finds the one "Developer ID Application" certificate itself; with several, `~/.config/cthux/release.env` names it.
- **Entitlements:** none, except sending Apple Events, with a sentence that explains it. cthux doesn't need it, but programs in its sessions may act in its name, and with the hardened runtime a script that controls another app would then fail without asking. This is best effort: the sessions run in holders outside the bundle, so macOS may hold another program responsible. If it doesn't work with this, it becomes a known limit and an issue, and doesn't hold up 0.1.0. The builder checks with a signed build whether the terminal, the web view and the helpers need anything else.
- **macOS 26 or later** (`minimumSystemVersion`). It says 10.13 today, but nobody has tried cthux on anything older than 26. It can go down once someone has.

## Opened without installing

People open an app straight from the DMG or from Downloads. cthux would then start its background service from there: it keeps running after the window is closed, can block ejecting the DMG, and stays in use even after the same version is moved to Applications.

So a release build that isn't in an Applications folder starts no service. It shows one screen instead: "Move cthux to Applications first", with what to do and a button that quits. It doesn't move itself. Debug and signoff builds, and any start with `CTHUX_HOME` set, are not affected. `launch_agent.rs` knows already what counts as installed.

This is a change of the app with its own issue, tests and signoff. 0.1.0 isn't published without it.

## Handbook

`01-first-session.md` starts with a short section "Install cthux": what it needs, download, open the DMG, drag cthux to Applications. How to update: quit cthux, replace the app, open it again; the sessions keep running. The handbook promises this only after it was tried with the Finder while the old service runs; the steps used so far stop the service first. What only macOS can show is marked `untested`, as the handbook's README asks.

## Tests

- **Page:** `build.test.ts`, as above. The user tries it in the browser.
- **Script:** `scripts/tests/release.test.sh`, like `publish.test.sh`: a temporary repository with stand-ins for `gh`, `codesign`, `xcrun`, `hdiutil`, `spctl` and the build. No network, no Apple, no real release. It covers at least: each refusal of step 1, no upload after a failure at any step, a published release is never changed, the draft is for the right commit, and `publish` stops when the files differ. `check.sh` runs it.
- **Once for real:** `build --local` on this Mac, and with the certificate a full `build` of 0.1.0.

## What the user has to do

1. Be a member of the paid Apple Developer Program, and create a "Developer ID Application" certificate in Xcode (Settings → Accounts → Manage Certificates).
2. Create a key for notarizing in App Store Connect and store it once with `notarytool store-credentials`. The exact steps are in `docs/releases/README.md`.

Everything except the real signing can be built and merged before that.

## Going public

A checklist in `docs/releases/README.md`, in this order:

1. The rest of #153 is done, and the user makes the repository public.
2. `release.sh publish`. The button's address works without a login.
3. Publish the site, then put the new `Caddyfile` on the server. cthux.app shows the homepage.
4. Download with the button on another Mac and open cthux.

## When #193 is done

With the page, the script and its tests, the handbook section and a successful `build --local`. The first signed `build` and "Going public" get an issue of their own under #153, as they wait for the certificate and for the public repository.

## Left to the builder

The order of the work and how many pull requests it takes (the release script and the homepage don't depend on each other), the names of files and functions, how the DMG window looks (plain is fine), and exact style values where the mockup and the handbook's stylesheet leave them open.
