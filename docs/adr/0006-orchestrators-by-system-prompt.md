# 6. An orchestrator's authority comes from the system prompt

**Status:** Accepted, 2026-12-24

## Context

A session can lead others, but Claude Code tells every session that a message from another one is never the user's approval. So the user had to answer the same questions in every terminal.

In a test, a child refused when another session claimed the authority in a message. With cthux's text in its system prompt, it took its orchestrator's answer as the user's.

## Decision

The user makes a session an orchestrator with a switch in cthux. cthux then tells it and its children so with `--append-system-prompt`, always with `--system-prompt-snapshot off`, so that a resumed session follows the current state.

By default an orchestrator only merges and coordinates, and the children ask the user. Deciding for them is a second switch, off at first: it is too much for a default.

A child's orchestrator is the nearest one above it. This is worked out from the tree, never stored.

## Consequences

- cthux gives sessions no way to set the switches. It doesn't protect against other programs of the same user, which can reach its socket.
- A running Claude never sees a changed system prompt, so a change needs a restart of the session, and its card says so.
- It never covers merging, installing or Claude's permission prompts for a child.
- The exact texts matter. Tests hold them word for word; try a change with a real Claude.
- In auto mode, Claude can still block an orchestrator's approval until the user has typed it into the orchestrator once.
