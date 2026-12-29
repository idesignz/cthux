---
name: after-merge
description: Use as soon as a cthux pull request is merged on GitHub (the user says "merged", or you see that it is) to sync main, comment on the issue, and remove the signoff build and the worktree.
---

# After a PR is merged

Step 8 of "Working on an issue" in `CLAUDE.md`. Run everything from the main checkout (the first line of `git worktree list`), in this order. This is the one exception to "never work in the main checkout": sync and clean up there, change nothing else.

With an orchestrator, it does this for its children, and closes the child's session on the way: `cthux done <child>` after step 1, `cthux close <child>` at the start of step 6. If cthux refuses to close it, stop there and tell the user why; don't end it another way.

1. **Check the merge:** `gh pr view <PR> --json state,mergedAt`. If it isn't `MERGED`, stop.
2. **Sync main:** `git fetch origin`. If the main checkout has `main` checked out (`git branch --show-current`) and is clean (`git status --porcelain` prints nothing), `git merge --ff-only origin/main`. Otherwise leave it as it is and say so; another session may be using it. If the merge is refused, don't force it: ask.
3. **Comment on the issue:** `gh issue comment <N>` with what was built or fixed, in a few sentences, and anything that was left out. `Closes #<N>` explains nothing.
4. **Check that it is closed:** `gh issue view <N> --json state`. If not, `gh issue close <N>`.
5. **Remove the signoff build:** `scripts/signoff.sh status`, then `scripts/signoff.sh destroy gh-<N>`. This ends the sessions in it. A build of several branches has the name of the first one and lists the others: destroy it only when all of them are merged. Until then, leave step 6 for the issue it is named after, as `remove` destroys that build too.
6. **Remove the worktree:** `scripts/worktree.sh remove <N>`. It moves the worktree's `.superpowers/` (briefs, reports) to `.superpowers/archive/gh-<N>/` in the main checkout. If you just closed the child and it names a helper of that session, try once more after a few seconds. If it refuses, it names why: work that isn't merged, ignored files that no build makes, or a program that still works in there. Show the user what it names, and don't delete it another way.
   If your own session was started in that worktree, its helpers (MCP servers, `caffeinate`) work in there too, and the script refuses. Leave this step to the user, or to a session started elsewhere: tell them the command. Never end those programs yourself.
7. **Ask the user** whether to install the new version. Never do it unasked. The steps are under "Updating the build" in `docs/spike/briefs-checklist.md`.
