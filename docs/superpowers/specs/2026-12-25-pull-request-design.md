# cthux: a session's pull request on its card — Design

**Date:** 2026-12-25 · **Issue:** #1 · **Status:** approved by the user, 2026-12-25
**Changes:** the non-goal "pull requests in the brief" of `2026-12-23-issues-and-briefs-design.md` stays; this is the card only.

**Why (user):** with several sessions running, the cards should show which ones have a pull request waiting and which are merged, without opening a terminal.

**Finding it** (user: both ways)
- **By the command:** Claude ran `gh pr create`, and its output has the address on a line of its own. Linked at once. An address that is only mentioned doesn't count.
- **By the branch** of the folder the session works in, in that folder's repository: the newest pull request from it, if it is open: an older one may be of other work on a branch of that name. Only between turns, as a session may visit another folder during one. Not for `main`, `master` or the default branch, not from a fork, and not for an orchestrator, which visits its sessions' worktrees.
- Not by the linked issue: one issue can have several.

**Showing it:** a button on cards (on the issue's line, where only the title gets shorter), open terminals and in full-size: `PR #943`, with `draft`, `merged` or `closed` as a word. A click opens it in the browser. With several, the one with the highest number; the tooltip lists all.

**Noticing a merge:** rlyehd asks GitHub every two minutes, one request per repository for all branches and open pull requests, and after a session's turn. A merged one is never asked about again. If the app runs but isn't in front, a notification says `web-920: PR #943 is merged`. One notice for each merge, also of one that happened while cthux was closed. The session isn't marked as done (user): cleanup often comes after the merge.

**It stays** with the session: after the worktree and branch are gone, after a restart of the app, the service or the Mac, and after `/clear`. At most ten. Known limits: a session that ends its turn in another one's worktree gets that pull request, and there is no way to take it off; one that was closed and is opened again is noticed only by its branch.

**Not built:** checks, reviews, merging from the card, other trackers than GitHub.
