# 5. Issues through the user's `gh`, behind a tracker

**Status:** Accepted, 2026-12-23. For Linear, see [0011](0011-linear-with-a-key-in-the-keychain.md)

## Context

The menu lists a project's issues, and dropping one on a session starts work on it. The first projects are on GitHub; Linear and others should be possible.

## Decision

Everything about a tracker is behind one interface, `Tracker` (`crates/rlyehd/src/issues`): list and read issues, the text typed on a drop, finding issues in a text or a folder name. Keys are text, not numbers, so that `ABC-12` fits.

GitHub goes through the `gh` that the user has installed and logged in.

cthux doesn't create, change or close issues. The sessions do, by the project's own rules.

## Consequences

- cthux never sees or stores a token.
- Without `gh`, there are no issues. `rlyehd` has to find it through the login shell, as launchd's `PATH` lacks it.
- An issue is only typed into an idle session: in a working one, a permission question could open at that moment, and a digit of the number could answer it.
