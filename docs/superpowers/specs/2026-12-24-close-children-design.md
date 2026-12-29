# cthux: an orchestrator closes its finished children — Design

**Date:** 2026-12-24 · **Status:** approved by the user, 2026-12-24 · **Issue:** #114
**Builds on:** `2026-12-24-orchestrator-design.md`

**(user)** marks what the user decided. **(my call)** marks a default they can still change.

## Intent

A child whose pull request is merged looks just like one that is idle: nothing shows that its job is done (user). Only the user can mark it, and only the user can end it, by typing `/exit` in its terminal. Until then the cleanup waits, as a worktree can't be removed while a session works in it.

**Goals**
- A finished child gets the ✓, and its orchestrator closes it as part of the cleanup (user).
- The whole cleanup runs as the project's workflow says: worktree, migrations in other projects, and so on (user).

**Non-goals:** noticing a merge without an orchestrator, or showing the pull request on the card (#1); a close button for the user; cleanup steps built into cthux.

**Anti-goals:** a child that is gone while a step still needed it; lost unsent text; a session that closes one it doesn't decide for.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **A command for orchestrators, checked by rlyehd** (user) | Works with any project's workflow. Relies on the orchestrator following its instructions; no automatic ✓ without one. |
| 2 | cthux notices the merge and starts the cleanup | Reliable ✓, but much more work, still needs 1 for closing, and nothing may be typed into an orchestrator's prompt (#92). |
| 3 | The child cleans up and closes itself | It can't remove the worktree it runs in, and nobody with the context is left if a later step fails. |

## Design

### 1. The commands

    cthux done <name>          marks it ✓
    cthux done --off <name>    takes the ✓ off
    cthux close <name>         ends it; its card goes

- They work in sessions of cthux, for a session whose nearest orchestrator is the caller (#92, §1). The caller is known by its `CTHUX_SESSION_ID`.
- They print one line, and exit with 0 only if it was done. `close` answers once the session's processes have ended, so that the next step can remove the worktree.
- `done` is refused while the child has an open question: the ✓ would hide it.
- `close` is refused, with the reason, unless the child (my call, except where the user agreed to it with option B):
  - has the ✓, so that closing always takes two steps, and the user can hold it by taking the ✓ off
  - is idle, with no open dialog or question (user)
  - has no unsent text in its prompt (user)
  - has no children of its own (user)
  - isn't just being given an issue or restarted
- There is no `--force`. When refused, the orchestrator tells the user why.
- Commands the child still runs in the background end with it, as with a restart.

### 2. The ✓

- It is the one there is today: dimmed card and row, saved, and the user can click it.
- It comes off by itself when somebody chooses a new issue for the session: by a drop, by accepting a suggestion, or with a prompt like "work on #130" (my call). A message from another session doesn't take it off, also when it names an issue, as the orchestrator may still ask the child to run a cleanup step.

### 3. Unsent text

Only the app knows of it today. It now tells rlyehd whenever that changes for a session, and for all of them when it connects. rlyehd keeps it in memory; the app remembers it when it is closed, as the text stays in the session.

### 4. What the orchestrator is told

In cthux's fixed part, so that orchestrators with edited instructions know the commands too:

> For a session below you, run `cthux done NAME` to mark it as finished, and `cthux close NAME` to end it. cthux refuses to close one that isn't marked, is busy, needs the user, has unsent text or has sessions below it; then tell the user why, and don't end it another way.

In the prefilled instructions, which the user can edit:

> When a session's pull request is merged, mark the session as finished. Then do the whole cleanup that the project's workflow asks for after a merge, in its order. Let the session itself run a step that needs what it knows. Close it when no step needs it any more, but before its worktree is removed. If a step fails, stop, leave the session open and tell the user.

For an orchestrator below another one, the same, but it starts when the one above says that the pull request is merged.

An orchestrator that runs already learns this at its next restart; cthux doesn't ask for one (my call).

### 5. This repository's workflow

- `after-merge` skill: the ✓ after step 1 (the merge is checked); `cthux close` right before step 6 (the worktree).
- `CLAUDE.md`, "With an orchestrator": one sentence that it closes the child as part of `after-merge`.

## Constraints

- The control protocol only grows. `cthux-holder` doesn't change.
- Ending uses what removing a workspace uses, so that a stop of rlyehd in between doesn't bring the session back.
- Tests use no real Claude or `gh`.
- Known limit, as in #92: every program of the user can reach rlyehd's socket.
- Known limit: Claude Code's permission prompts and auto mode can hold the command back. The user allows it there.
- #109 and #112 are being worked on and touch the same texts: expect a merge conflict there.

## To verify with the finished build

- `cthux` is found by the commands that Claude runs in a session (its folder is first on `PATH` when Claude starts, but the user's dotfiles may change that).
- The child's helpers (MCP servers, `caffeinate`) are gone soon enough for the worktree's removal.
- One real run: merged, ✓, cleanup, closed, worktree removed.

**Tried by the user in the signoff build, 2026-12-24:** works. Still open until the first real merge: the helpers being gone in time, and the removal of the worktree.

## Left to the builder

Shape of the requests, which program answers to `cthux`, and the wording of the refusals.
