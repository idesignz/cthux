# Issues and briefs handover build (plan 6)

**The build:** `~/IdeaProjects/idesignz-org/cthux/target-handover/release/bundle/macos/cthux.app`. It was built on 2026-12-23 from branch `plan-6-issues-and-briefs` (commit `c550fe8`), with `npm --prefix app run bundle`.

**It isn't installed yet.** Installing it means quitting your running cthux, so I ask first. The steps are under [Updating the build](#updating-the-build).

What is new in it is described in [Working on issues](../handbook/06-issues.md), and tested there. This list keeps what only a person can try.

## Before you update

- **Back up your store:** `cp ~/.local/state/cthux/store.json ~/store.json.before-briefs`.
- **The store doesn't change.** Issues and briefs go into a new file, `~/.local/state/cthux/briefs.json`, readable only by you.
- **Sessions that are already running** keep running. Their cards get an issue with the next message, prompt or worktree, or when you drop one on them.

## Updating the build

I do this once you say so.

1. Quit cthux.
2. `launchctl bootout gui/$UID/org.idesignz.cthux.rlyehd`. Your sessions keep running in their holders.
3. Back up `store.json` as above.
4. `rm -rf ~/Applications/cthux.app`, then `ditto` the new bundle to `~/Applications/cthux.app`. Never copy over an existing bundle.
5. `open ~/Applications/cthux.app`. The app registers the launch agent again by itself.

**If macOS shows a prompt** like "… wants to control System Events", or asks for access to Library folders, click **Don't Allow**. cthux doesn't need it.

## Check these first

The tests can't show these, so they're the most likely to be wrong.

| # | Check | What to do |
|---|---|---|
| A | A real drag | Drag an issue onto an idle session that has nothing to lose. It lights up green, `Starting #…` stays at the drop point, and the session gets the text **and starts**. Try it on a card, on an open terminal and in full-size, also zoomed out. |
| B | Leaving a drag | Drag over an open terminal and press Esc: Claude isn't interrupted. Drag again and let go outside the window: nothing happens. |
| C | Apple's briefs in the background | Give a session a task, quit the cthux window for a minute, open it again. The brief is there. |
| D | Main hands out work | Drop a parent issue on main. It reads and waits. Create a child, tell main to give it a sub-issue: the child's card shows that issue by itself. |
| E | ⌘↩ in an open terminal | Click into a terminal and press ⌘↩. It goes to full-size and stays there. Until now it could jump straight back; this build fixes that. |
| F | Opening a terminal again | Open a terminal with Claude's output, close it, open it again, a few times. It opens every time. In the first build of this day the whole window froze here (an older bug in the terminal library, fixed in `c550fe8`). |

## What to try

| # | Check | What to do |
|---|---|---|
| 5 | After a merge | Merge a worker's pull request, then let main give it the next issue. Its card changes to the new issue by itself, with a fresh brief. |
| 8 | Claude's briefs | With the real Claude: switch **Briefs** to Claude and let a session finish a turn. `Done` and `Next` say what the session really did. |
| 9 | A Mac restart | Issues and briefs are still there afterwards. |

## An issue on the empty canvas (#80)

New since the build above. The tests can't show these.

| # | Check | What to do |
|---|---|---|
| G | The drop | Drag an issue onto the empty canvas, also zoomed out and panned. The canvas gets a green border and the drag image says `New session`. After `Starting #…`, a card named like `web-858` is where you let go, its brief opens, and Claude starts on the issue by itself. |
| H | An arranged workspace | The new card takes its place in the tree and comes into view. The workspace stays arranged. |
| I | A folder Claude doesn't trust yet | The card says "needs you". Answer Claude's question: it then starts on the issue. The brief doesn't say `hasn't picked this up yet` while the question is open. |
| J | A sub-issue | While main works on the parent issue, drop one of its sub-issues on the canvas. The new session hangs under main. |
| K | Quitting right away | Quit the window right after a drop. When you open it again, the session is there and at work. |

## Known limits

- **GitHub only.** Linear comes later.
- **No pull requests yet:** that's #1. A session whose pull request waits for its merge still counts as busy; **unlink** frees it. Once the issue is closed on GitHub, the next drop works by itself.
- **A working session refuses a drop.** Claude could open a permission question at that moment, and a digit of the issue's number could answer it. After an Esc, a session can count as working for up to a minute. After an Esc on a question, it refuses drops until its next prompt.
- **An issue belongs to one worker.** If main mentions an issue that another session works on, cthux only suggests it. A drop or `work on #803` always links it.
- **A menu you open in Claude yourself,** like `/model`, isn't seen by cthux. Don't drop an issue on it.
- **Very long issues** are shortened for Apple's model.
- **`So far` quotes the first sentence of each report.** Now and then that says little ("Setting up the workspace").

## What I checked

- **Tests:** `scripts/check.sh` passes (UI tests and every Rust test), among them one that tells the whole story: a parent issue on main, a child with a sub-issue, its worktree, the merge, the next issue.
- **With a real Claude** in a temporary cthux: typing text and Return into an idle and a busy session, a question with choices, background commands. The results are in `briefs-facts.md`.
- **The app's interface in hidden browsers** (Chrome and WebKit, made-up sessions): real drags with the mouse, Esc, the dialogs, ⌘↩.
- **Smoke check of the bundle's own programs** (temporary `CTHUX_HOME`, no window):
  - control protocol 6; a store from the last build loads and stays version 4;
  - issues are listed, and a dropped issue is typed exactly once, with Return;
  - a session that's starting or already has an issue refuses;
  - the bundled helper wrote a real brief with Apple's model;
  - `briefs.json` is readable only by you and survives a restart of rlyehd.

  The window itself wasn't opened, because your installed cthux is running. Checks A–E need it.
