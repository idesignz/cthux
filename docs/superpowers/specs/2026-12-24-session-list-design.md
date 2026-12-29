# cthux: session list, settings, children per row — Design

**Date:** 2026-12-24 · **Status:** approved by the user, 2026-12-24
**Builds on:** `2026-12-23-tidy-layout-design.md` (changes its §7.2 and its non-goal "wrapping a wide row"), `2026-12-23-hide-sidebar-design.md`

**(user)** marks what the user decided or asked for. Everything else is a default they can still change.

## Intent

Getting around is still tricky: switching between terminals, and seeing what needs attention (user). The left menu shows every session as a tree, as cmux does for its workspaces, and a click goes there. Wide rows on the canvas wrap, and settings get a place of their own.

**Goals**
- All sessions of all workspaces in one tree, children joined to their parent by thin lines (user, #125; first `|_`).
- What needs you is seen without switching workspace.
- A click on a name jumps to the session and opens it (user).
- The sessions and the issue list can each be hidden (user).
- Children per row is a setting, 3 by default, in a new Settings in the left menu (user).

**Non-goals:** moving sessions or dropping issues in the list; folding a single session's children; renaming; a key for "next one that needs you"; wrapping several roots; changing hand-placed workspaces.

**Anti-goals:** rows that change places by themselves; a "needs you" that a fold hides; a click that opens a terminal without giving it the keyboard.

## Approaches

**What the list covers**

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **All workspaces in one tree, replacing the workspace list** (user) | Shows everything that needs you; longer, so workspaces fold. |
| 2 | Only the current workspace, below the workspace list | Shorter, but other workspaces show only a number. |

**How children wrap**

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **Whole branches wrap** (user) | Works for every tree. Cards of one generation no longer always share a height, and opening a terminal pushes the lines below it down. |
| 2 | Only children without children wrap | Less work, but the setting does nothing on many wide trees. |
| 3 | Extra children stack in columns | Narrow, but a stacked card looks like a child of the one above. |

## Design

### 1. The session list

```
┌──────────────────────────────┐
│ cthux                     ◧  │
│ ▾ SESSIONS                   │
│ ▾ Home                  1  3 │
│    ◉ main           working  │
│    ├─ ◉ iss-1     needs you  │
│    ╰─ ◉ iss-2          idle  │
│ ▸ website               2  4 │
│ + workspace                  │
│ ▾ ISSUES        12 open   ⟳  │
│ [ Search number or title   ] │
│ #92  Make a session an …     │
│ ──────────────────────────── │
│ ⚙ Settings                   │
└──────────────────────────────┘
```

- **Workspace rows** keep what they have: name, needs-you badge, count, "Remove…", ⌘1–9. The name selects the workspace, as today. A separate arrow folds its sessions.
- **Session rows** show the state's eye, the name and the state in words; one that needs you is amber (`shownState`, so an open question counts). A done one is dimmed. A long name is cut, and the tooltip has it in full with the folder.
- **Children** stand below their parent, one step further in per level, each on a line that comes down from the parent's eye. The last child's ends in a rounded corner; a line runs on past the children of a child. A session whose parent isn't in the same workspace is a root. A loop in the parents must not hang the list or lose a session.
- **Order:** oldest first among siblings, so rows stay where they are when cards are dragged.
- **The selected session's row** is highlighted, and scrolled into view when the selection changes.

### 2. Clicking a session

- **On the canvas:** its terminal opens, or comes back into view if open, centred at 1:1, and has the keyboard. The same as "open terminal" on its card.
- **In full-size:** that session is shown full-size instead.
- **In another workspace:** cthux switches there first, then does the same. Full-size stays full-size.
- A brief that is open follows within the workspace and closes on a switch, as today.

### 3. Hiding

- The arrow at **Sessions** hides all session rows. The workspace rows stay, with their badges, so the list is then what it is today.
- The arrow at **Issues** leaves only its heading. While folded it loads nothing; unfolding shows what was loaded and refreshes it if older than two minutes.
- A folded workspace keeps its badge. Folds are remembered (`localStorage`). Nothing unfolds by itself.
- Sessions and issues scroll separately. With both open, neither takes more than it needs, and a long session list leaves the issues at least a third of the space.
- ⌘B still hides the whole sidebar.

### 4. Settings

A **Settings** button at the bottom of the left menu, also ⌘, , opens a dialog:

- **Children per row:** 1 to 10, or All. "In arranged workspaces, further children start a new line."
- **Terminal:** ghostty or xterm.js, moved from the footer. Changing it reloads the window, as today, and the dialog says so.
- **Briefs:** Apple or Claude, moved from the footer, with what each does and costs now visible as text instead of a tooltip.
- The **Stress test** link.

Changes apply at once; there is no Save. The value is kept in this app (`localStorage`), for all workspaces. A missing or unreadable one counts as 3.

### 5. Children per row

Only in arranged workspaces. For each parent with more children than the setting:

- The children, in today's order, fill lines of that many. A **branch** is a child with everything below it; branches in a line stand 32 px apart.
- A new line starts 80 px below the lowest card of the line above. Lines are aligned on the left. The parent is centred over its first line.
- **Connectors:** the first line's are as today. For further lines, one runs down in a 32 px strip kept free left of the lines, then along above its line. No connector crosses a card.
- The same rule applies at every level. Roots stay side by side.
- **Changed for every arranged tree:** a branch's rows depend only on that branch. So opening a terminal moves down what is below it, not the same generation elsewhere. With every terminal closed and nothing to wrap, the layout is exactly today's.
- Closing a terminal still gives back exactly the layout from before; sliding, and what stays put on screen, work as today. Changing the setting slides the cards too. The full-size mini-map shows the same layout.
- After the update, arranged workspaces with more than three children in a row rearrange once.

## Constraints

- App only: no change to rlyehd, its protocol or the holder. No new dependency.
- The visual style is the current one; states are never shown by colour alone; everything is reachable with Tab.
- Built on branch `session-list` from `main`. The orchestrator work (#92) touches the sidebar too; its symbol for orchestrators can go on the session rows, which its design doesn't know of yet.
- Nothing is installed without asking.

## Done when

- With two workspaces, a session that starts to need you in the other one shows it in the list, and one click has you typing in it, from the canvas and from full-size.
- A parent with 8 children, some with their own, shows lines of 3, 3 and 2 with no overlap and no crossed card; so do 1, 10 and All.
- Folds and the setting survive quitting the app.

## Left to the builder

Component split, exact spacing and highlight, how the layout tells a connector its route, and how tendrils fan out at a parent with several lines.
