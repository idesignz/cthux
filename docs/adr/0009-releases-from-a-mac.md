# 9. Releases are made on a Mac, and the download address is fixed

**Status:** Accepted, 2026-12-28

## Context

Anybody should be able to download cthux with one button and open it without a warning. A half-finished or unsigned build must never reach that button, and a release must not break the website.

## Decision

`scripts/release.sh` makes a release on a Mac, without GitHub Actions or another build server. It always builds `origin/main`, after the full check, signs and notarizes the app, and uploads a draft. Publishing is a separate step that the user decides on.

The button on the homepage points to `releases/latest/download/cthux.dmg` on GitHub.

Turned down: rebuilding the page with each release, which would need the web server as well; and GitHub Pages, a second host beside the one that serves the handbook.

## Consequences

- No build service gets the certificate or the keys. Without such a Mac there is no release.
- A release never touches the website. The page therefore shows no version number.
- A published release never changes. A mistake needs a higher version.
- Only for Apple silicon, and for macOS 26 or later, as nobody has tried an older one.

How to do it: `docs/releases/README.md`.
