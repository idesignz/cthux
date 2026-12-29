# 3. Agents behind an adapter, set up per session

**Status:** Accepted, 2026-12-16

## Context

cthux needs to know what Claude Code is doing: working, waiting, writing to another session. It should not be tied to Claude, and people have settings of their own.

## Decision

Everything `rlyehd` knows about a kind of agent goes through `AgentAdapter` (`crates/rlyehd/src/agent`). Nothing else may know about Claude.

The Claude adapter learns the state from Claude's hooks. It passes them with `--settings` when a session starts, and a wrapper on the `PATH` does the same for a `claude` typed by hand. cthux never edits the user's own Claude settings.

cthux only observes messages between sessions. Claude delivers them.

## Consequences

- Another agent means another adapter.
- Session names are unique in all of cthux, because Claude's messages reach every session on the Mac by name.
- We depend on how Claude's hooks behave. What was measured is in `docs/spike/claude-facts.md`; the tests use a stand-in and don't notice when Claude changes.
