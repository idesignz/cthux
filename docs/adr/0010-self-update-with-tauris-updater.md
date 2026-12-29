# 10. cthux updates itself with Tauri's updater

**Status:** Accepted, 2026-12-29

## Context

Whoever has cthux should stay current without loading a DMG again. An update must not end a session, leave a Mac without a working cthux, or install something that isn't ours.

## Decision

`tauri-plugin-updater` reads `latest.json` from the newest GitHub release, verifies the download and swaps the app. When to check, the badge and the question are our own. cthux never installs or downloads anything without asking.

Turned down: an updater of our own with the DMG, as we would maintain the riskiest part ourselves; and Sparkle, a native framework to bundle and connect, with windows that don't look like cthux.

## Consequences

- There is a second signing key beside Apple's certificate. If it is lost, everybody has to load the DMG once. If it is stolen by somebody who can also change our releases, they can install anything. Its backup is described in `docs/releases/README.md`.
- The signature covers the version (`requireSignedVersion`), so an old release can't be offered as a new one.
- Only release builds in an Applications folder update themselves. Debug and signoff builds never replace the real cthux.
- cthux asks GitHub for a new version at each start and once a day. The privacy page says so.
- Sessions keep running, because the holders do (0002).
