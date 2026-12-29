# cthux updates itself

Issue #201, part of #153. Decided with the user on 2026-12-29. What is marked *(our call)* was not discussed one by one; the user sees it here.

## Why

cthux is about to have releases. Whoever downloads it should stay current without loading a DMG again. 0.1.0 waits for this (#195): a version without it can't update itself later.

## Goals

- cthux checks for a new version when it starts, once a day while it runs, and from Settings.
- If there is one, a small badge at the bottom of the window shows it.
- It asks once. After that everything goes by itself: download, replace, open again. The sessions keep running.
- A release brings along what the app needs to find and verify it.

## Not goals

- No update without asking, and no silent download in advance.
- No beta channel, no way back to an older version, no switch that turns the check off.
- No separate update of the background service: it is part of the app.

It would be a failure if an update could end a session, leave a Mac without a working cthux, install something that isn't ours, or if a debug or signoff build replaced the real cthux.

## Approaches

- **A. Tauri's updater plugin (chosen by the user).** `tauri-plugin-updater` reads a small `latest.json` from the newest GitHub release, loads the packed app, verifies its signature, swaps the bundle and lets us restart. We build the timing, the badge and the question. Cost: a second signing key, next to Apple's certificate.
- **B. Our own updater with the DMG.** No second key and hardly any change to `release.sh`, but we would write and maintain the riskiest part ourselves: mounting, verifying, and swapping a running app.
- **C. Sparkle.** Mature, but a native framework to bundle, sign and connect to Tauri, with windows that don't look like cthux, and it needs a key as well.

## What the user sees

### The badge

In the left menu's footer, in the row of **Settings**, at its right end:

    ⚙ Settings            [ Update 0.2.0 ]

With the left menu hidden, the same badge stands in the window's bottom-left corner. It must not cover the canvas's buttons and legend there, nor a terminal's text in full-size or the grid *(our call; the exact place is the builder's)*.

- It is there only while a newer version is known.
- cthux never opens the question by itself: it could land in the middle of typing. A click on the badge opens it *(our call)*.
- It takes no focus from a terminal, as the other buttons there.

### The question

An `AlertDialog`:

    Update cthux to 0.2.0? You have 0.1.0.
    cthux closes and opens again. Your sessions keep running.

    What's new
    | - …  (from the release, scrolls if it is long)

                                   [ Later ]  [ Update ]

- **Later** and Esc close it. The badge stays; nothing asks again until it is clicked.
- **What's new** is the release's text, shown with the existing `Markdown` component. It covers the newest version only, also when several were skipped *(our call)*.
- After **Update**, the same dialog shows the progress: "Loading… 40%", then "Installing…". While it loads, **Cancel** stops it and nothing has changed. While it installs, there is no way out. The dialog covers the app meanwhile, so nobody types into a window that is about to close *(our call)*.
- Then cthux opens again by itself, in front, as the user has just clicked there *(our call)*. No further question.
- If a text is half-written in cthux itself, such as an answer in the panel, the question says that it is lost. What is typed in a terminal is not: it is in the session *(our call)*.
- If it fails, the dialog says why, in a plain sentence, and offers **Close** and **Try again**. The installed version still works.
- If macOS doesn't let this user write to Applications, macOS asks for an administrator's password. Refusing it is a failure as above.

### Settings

A new entry at the end:

    Version      0.1.0            [ Check for updates ]
                 cthux is up to date.

The line below the button says one of: "Checking…", "cthux is up to date.", "0.2.0 is available." (the button is then **Update…** and opens the question), or "Couldn't check: …" with the reason. The version is shown in every build.

A build that doesn't update itself says "This build doesn't update itself." instead of the button.

## When it checks

- Once when the app starts, without delaying the start.
- Then when 24 hours have passed since the last check that got an answer. Time asleep counts: a Mac that wakes after two days checks soon, not a day later. So compare the clock at short intervals instead of one long timer *(our call: every 15 minutes)*. A failed check is tried again at the next interval at the earliest an hour later.
- On the button in Settings, at once.
- Never two checks at the same time. A check that fails by itself shows nothing except in Settings; an update that is already known stays known. A check gives up after 30 seconds.
- Nothing is saved. Each start checks anyway.

The state (what is known, what is under way) is in the Rust side of the app, and the page is told about changes. A reload of the page, as after changing the terminal engine, loses nothing.

## Which builds update themselves

Only a release build in an Applications folder, without `CTHUX_HOME`. #194 brings `launch_agent::must_move`, which knows what an Applications folder is. Take that part out of it and use it for both. `!must_move` itself is the wrong test: it is also true for debug builds and with `CTHUX_HOME`. #194 is being worked on now, and this lands after it.

A **debug build** updates itself only if `CTHUX_UPDATE_URL` names a `latest.json`. It exists to try and test this. A release build ignores the variable; that needs a test.

## How an update runs

1. `check()` of the plugin against `https://github.com/idesignz/cthux/releases/latest/download/latest.json`. A draft isn't served there, so it can't reach anybody.
2. After **Update**: load `cthux.app.tar.gz`, with progress. The plugin verifies the signature with the public key in the app before anything is unpacked.
3. The plugin unpacks into the system's temporary folder, or next to the app if that is another volume, and swaps the two bundles in one step. If that fails, the old one stays or is put back.
4. The app restarts itself. Tauri's `restart` opens a bundle in the background (`open -g`), so this needs a start of our own that brings it to the front.
5. The new app finds the old `rlyehd`, sees that it is another build, and replaces it. This exists (`RlyehClient::stop_if_stale`), as does the promise in the handbook (`restart.service`). The path of the bundle doesn't change, so the launch agent stays as it is.

The plugin's setting `requireSignedVersion` is on, so the signature also covers the version number. Otherwise somebody who can change `latest.json` could offer an old release under a new number.

The page doesn't get the plugin's own commands. It calls commands of ours, like for everything else, so the capabilities stay as small as they are. The commands also run in `cthux-test-bridge`, with a stand-in for the plugin.

To check early, on a signed build: that all goes well while the old service still runs from the old bundle, which the plugin deletes from the temporary folder after the swap, and that macOS doesn't ask for permission to change apps ("App Management") when a version signed by the same team replaces the other. If it does ask, the question says so in advance.

## The key

- Made once with `tauri signer generate`, with a password. The public key is in `tauri.conf.json`.
- The private key is in `~/.config/cthux/update.key`, its password in the keychain. Neither is ever in the repository, and the script never prints them.
- **It needs a backup in a safe place.** If it is lost, installed copies can't be updated any more, and everybody has to load the DMG once. If it is stolen, somebody who can also change our releases can install anything.
- `docs/releases/README.md` says how, under "Once per Mac". Making the key and its backup is the user's step.
- The real public key has to be in the app before 0.1.0 is built. Until the user has made the key, the app can be built and merged with a placeholder; `check_ready` refuses to build a release with it *(our call)*.

## Releases

`release.sh build` also makes, after the app is notarized and stapled:

- `cthux.app.tar.gz`, the same app as in the DMG, without the extra files that macOS's `tar` adds for attributes,
- its signature, bound to the version (`tauri signer sign --app-version`),
- `latest.json`: version, date, the text of `docs/releases/<version>.md`, and for `darwin-aarch64` the signature and the address of the archive **in this release** (`releases/download/v<version>/…`), not under `latest`.

And:

- `check_ready` refuses early if the key or its password is missing, or if the key doesn't belong to the public key in the app. A release signed with the wrong key would look fine and update nobody.
- The archive is unpacked again and tested like the app in the DMG: signature, team, version, all five programs, and Apple's assessment.
- The draft gets `cthux.dmg`, `cthux.app.tar.gz` and `latest.json`, or none of them.
- `publish` compares all three with what was built, and afterwards loads `latest.json` and the archive from their public addresses, as it does with the DMG.
- `build --local` makes the files, too. Without the real key it uses one made for that run.

## Trying it

### In a signoff build

It has to show the real thing, not a picture of it. `signoff.sh up --update` also makes a second build with a higher version, and the signoff build then really replaces itself, in its own folder, with its own service and sessions. The real cthux isn't touched. *(our call, with all that follows)*

- The higher version is set in `Cargo.toml` of a temporary worktree, and the helper programs are built again. Otherwise `rlyehd` would be the same file, and the old service would stay.
- Both builds have the signoff launcher. Without it, the updated one would start without its `CTHUX_HOME` and take over the real cthux's service. The launcher removes every `CTHUX_*` variable, so the address of the update is compiled into it, like the state folder.
- The update is signed with a key made for this purpose. Its public half is in the signoff build's configuration.
- A small server program in the build's folder serves the update on this Mac only. `up` starts it, and `destroy` ends it. It has to be in that folder, as `signoff.sh` only ever ends programs from there.

To try there: the badge, with the left menu shown and hidden; Later; Cancel; Update with a running shell and a running Claude; Settings; and a check that gets no answer, with the server stopped.

### With real signatures

Whether macOS accepts the swap shows only between two builds signed with the real certificate. Neither drafts nor a private repository can serve an update, so `scripts/release.sh trial` makes a folder with two signed and notarized builds of `origin/main`, or of a branch: the current version and a higher one. Their configuration names an address on the same Mac instead of GitHub's, and the folder has a script that serves the files there. Nothing of it is uploaded, and `publish` can't take it. *(our call)*

They are the real cthux by their identifier. So this is tried on another Mac or in another user account, by the user, once early in the work and before 0.1.0 is published. `docs/releases/README.md` describes it.

## Handbook

- `09-settings-and-shortcuts.md`: the entry in Settings.
- `08-restarts.md`: a section "Update cthux": badge, question, what happens to the sessions. It replaces "How to update" with the Finder, which #195 still lists.
- Claims are tested against the stand-in. That the app really replaces itself is `untested`, as only the Mac app can.
- The privacy page (`e2e/site/privacy.md`) says that cthux asks GitHub for a new version at each start and once a day, that GitHub sees the request with the IP address and that it comes from an updater, and that cthux sends nothing else.

## Tests

- **Rust:** when a check is due (start, a day, after sleep, after a failure, never two at once), which builds update themselves, that a release ignores `CTHUX_UPDATE_URL`, and one test with the real plugin against a local server: right signature, wrong signature, wrong version in the signature, no answer. In all but the first, the old app is unchanged.
- **UI:** badge, question, progress, cancel, failure, Settings.
- **Handbook:** as above.
- **`release.test.sh`:** each new refusal, the content of `latest.json`, nothing uploaded after a failure at any new step, `publish` stops when one of the files differs.

No test reaches GitHub or uses the real key.

## Left to the builder

The order of the work and how many pull requests it takes (the app and the release script can be separate), names, how the page is told about changes, exact styles, and the wording of error sentences.
