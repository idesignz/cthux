# cthux: removing a workspace — Design

**Date:** 2026-12-23 · **Status:** approved (the user let the orchestrator session decide on #45) · **Issue:** #45, first part

**(user)** marks what the user decided, **(orchestrator)** what the orchestrator session decided for them, **(my call)** a default that can still change.

## Intent

A workspace can only be created. An unwanted one keeps its place in the list and shifts ⌘1 to ⌘9.

**Goals:** remove a workspace and end every session in it, Claude and shell alike (user).

**Non-goals:** renaming a workspace and moving sessions; both stay open in #45. Ending a single session.

**Anti-goals:** a single click that ends sessions (user); a removed session that comes back; a signal that hits a process that isn't the session's.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **rlyehd removes the workspace in one saved step, then ends the processes** | Survives a closed window and a restart; works with holders that run already. |
| 2 | The app ends the sessions one by one | Closing the window leaves half of them. |
| 3 | A new holder frame that ends the child | Sessions that run already have an older holder and wouldn't understand it. |

## Design

**In the app.** The selected workspace shows "Remove…" in its row; Home never does (user). A dialog names the workspace, says how many sessions will end, and lists those that need you or are working. Cancel has the focus. Afterwards the next workspace in the list is shown, or the previous one if it was the last (user; "previous" is my call).

**What goes and what stays** (user). The sessions, their cards, and cthux's own files for them (saved output, briefs) go. Folders, git branches, worktrees, files and Claude's saved conversations stay.

**In rlyehd.** One save of `store.json` takes out the workspace and all its sessions: live ones, those in their end grace, and saved ones that couldn't be restored. The same save notes those that may still run in a new list, `removing`: each one's id, its own process and the terminal's foreground group, as a program can outlive both the shell and the holder. If it can't be saved, nothing is ended and the app says so. After that the app is told, and the processes are ended in the background. A note goes once the session's processes are gone. At startup rlyehd goes on with the notes it finds and never lists or restores those sessions.

**Ending a session.** Hang-up (SIGHUP) to the session's own process and the terminal's foreground process group. After 3 s, SIGKILL to those two only; other background jobs are left alone, as a `nohup` job can't be told from a leftover (orchestrator). A holder that is still there after that is killed too, but only if its command line says `--id <this session>` right before the signal (orchestrator).

**Sessions being created there.** One whose holder is just starting is noted too, ended as soon as it is up, and its request is answered with an error. One whose issue is still being read never starts. New requests find no such workspace.

## Constraints

- The control protocol only grows: version 8. Older `store.json` files load.
- `cthux-holder` doesn't change.
- Known limit: a `nohup` job started by a script that is itself in the foreground shares its process group, and ends with it.
- A pid from a file may belong to another program by now: every signal is preceded by a check of whose it is.
