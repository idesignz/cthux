# cthux: collision radar — Design

**Date:** 2026-12-25 · **Issue:** #134 · **Status:** approved by the user, 2026-12-25

**(user)** marks what the user decided. Everything else is Claude's call and can still be changed.

**Why:** sessions work on one repository at once, each in its own worktree. That two of them change the same place shows only at the merge, when both are done.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| 1 | Warn when two sessions edit the same file | Simple, but mostly noise: of 23 pairs of branches worked on at once, 14 shared a file and none conflicted in the end. |
| **2 ✔ (user)** | **Try the merge of each pair, with uncommitted work** | Exact. Costs a few git calls per round. |
| 3 | Let a model judge the changes | Apple's costs nothing, but got 4 of 30 points wrong in our test on simpler text (`docs/spike/briefs-facts.md`). git's answer is exact. |

Replaying the last 18 merges, 3 had conflicts, one of them (#114) in 7 files.

## What

**Finding it**
- rlyehd looks every 30 seconds at the live sessions that run an agent, by the folder they work in. Two are compared if they are in different worktrees of one repository. Orchestrators are left out, as they visit their sessions' worktrees.
- Each worktree's present state, with uncommitted and new files but without ignored ones, becomes a snapshot; `git merge-tree` tries the merge. If neither snapshot changed, the pair isn't tried again.
- **Nothing of the user's changes:** a copy of the index and a separate object folder in cthux's state folder, deleted afterwards. No branch, index, stash or file is touched. Tried out: git finds the conflict of two uncommitted changes, and the repository gets no new objects.
- A git call that fails or hangs is skipped until the next round; the last known result stays.

**Showing it**
- A red line between the two cards with `⚡ 7 files`. A click lists the files. It goes away once the two no longer conflict, or one of the sessions or worktrees is gone.
- If the other session is in another workspace, no line can be drawn. The card then has a `⚡` that names it.
- Files that are only shared show nothing (user). No notification.

**Telling the orchestrator** (user), to keep tokens low:
- The nearest orchestrator of each of the two gets one line: `cthux: gh-114 and gh-83 would conflict in control.rs and 6 more files. Decide who goes first, and tell them.`
- Only once a conflict has lasted 5 minutes. Once per pair, not again when it grows; again only if it was gone for 5 minutes and came back. This is remembered across a restart.
- Several that wait go out as one message.
- It is typed under the rules of a signoff verdict: only into an idle Claude without a dialog or unsent text, and also not while the user is in that terminal. Until then it waits, and it is dropped if the conflict is gone. The app sends it, since only the app knows of unsent text; with the app closed, it waits.
- It starts with `cthux:`, and the orchestrator's instructions say that such a line comes from cthux, is not the user's word and approves nothing.
- This is the first text cthux types without the user pressing anything.
- Sessions without an orchestrator only get the line on the canvas.

**Known limits:** two changes that merge cleanly can still break each other. Two sessions in the same worktree aren't compared. Uncommitted files over 5 MB are left out, and new ones beyond 50 MB or 5000 files together, as each look reads them anew. In a partial clone, a pair isn't compared while an object it needs isn't there, as cthux fetches nothing.

**Not built:** conflicts with `main` itself, resolving anything, a switch to turn it off.

## Constraints

The control protocol only grows, and old `store.json` files load. `cthux-holder` doesn't change. Tests use temporary repositories and no real Claude.

## Done when

- Two sessions that change the same line, uncommitted, get the line within a minute; undoing one change removes it.
- Two that change different places of one file get none.
- `git status`, the index and the object count of both worktrees are the same before and after.
- The orchestrator gets exactly one message, not while it works or has unsent text, and none for a conflict shorter than 5 minutes.
