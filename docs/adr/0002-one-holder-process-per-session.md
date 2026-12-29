# 2. One holder process per session

**Status:** Accepted, 2026-12-16

## Context

Sessions run for hours, and cthux is updated often. Quitting, a crash or an update must not end anybody's work.

## Decision

Each session's terminal belongs to a small process of its own, `cthux-holder`, which also keeps the recent output. `rlyehd` connects to the holders and finds them again after its own restart. The app is only a client of `rlyehd`.

## Consequences

- The app and the service can be replaced while sessions run. Self-update (0010) builds on this.
- A changed holder reaches only new sessions, or ends the running ones. So it stays minimal and changes rarely, and everything else goes into `rlyehd`.
- Holders don't survive a restart of the Mac. `rlyehd` then rebuilds the sessions from what it saved, and resumes Claude's conversations.
- Different versions run side by side, so the control protocol only grows, and old state files have to load.
