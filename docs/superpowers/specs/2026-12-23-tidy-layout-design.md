# cthux: tidy layout ("Arrange") — Design

**Date:** 2026-12-23 · **Status:** approved by the user, 2026-12-23
**Builds on:** `2026-12-16-cthux-v1-design.md` (§7.2 nodes, §7.5 messages on edges), and the backlog item "Structured layout". It is meant for Plan 5.

**(user)** marks what the user decided or asked for. **(my call)** marks a default the user hasn't confirmed. **(builder)** marks what's left to whoever plans and builds it.

## 1. Intent and why

The canvas should read like a network map (user, 2026-12-22, from a reference picture): a tidy top-down tree, elbow connectors that share a trunk, short labels on them, and line styles with a legend. Today cards sit wherever they were dragged or first placed, connectors are curves, and a card opened live pushes its neighbours away for good.

The user also wants the canvas to "behave like a flex grid, so when I enlarge one, the others rearrange around it" (user, 2026-12-23).

**Audience:** the user, who watches a main session and 5–10 workers per workspace all day.

## 2. Goals

- One press of **Arrange** turns a workspace into a tidy tree.
- An arranged workspace **stays** tidy (user: "tidy until you drag"): opening, closing and adding cards reflows it. The first drag of a card ends it, keeping what you see.
- Connectors are elbows with short labels, and a small legend explains the line styles.
- The arranged state survives quitting the app and restarting the Mac.

## 3. Non-goals

- Arranging automatically, or arranging new workspaces from the start. A workspace is free until the user presses Arrange (user: the button, "keeps manual positions until it's pressed").
- Reordering siblings, or moving a card to another parent, by dragging. A drag ends the tidy state.
- Wrapping a wide row into several lines (my call): a row just gets wider, and fit-to-view zooms out.
- Routing connectors around cards in a free (hand-placed) workspace.
- Workspace rename, delete and move, and the unconfirmed "clicking a choice Claude offers" bug.

## 4. Anti-goals: failure even if it technically works

- **Cards jump while you work.** A terminal you're typing in must not move on screen because of something you didn't do, like another session ending.
- **Arrange scrambles your order.** Siblings keep the left-to-right order you had.
- **Leaving is a surprise.** When a drag ends the tidy state, every other card stays exactly where it was.
- **Reflow feels sluggish**, or makes live terminals re-render or flicker.

## 5. Constraints

- The v1 rules hold: every shortcut uses ⌘, core actions have a visible button, UI copy uses plain words, and the palette is `#0f3b3a` / `#39ff9f` / `#ece6d6` / amber `#ffb347`.
- Card sizes stay: card 220×112, live 720×460.
- The control protocol only grows, with `#[serde(default)]` on new fields. An existing `store.json` loads with no loss.
- No new dependencies (my call: the layout is small enough to write and test ourselves).
- cthux is in daily use while this is built. The executor rules from Plan 4 apply (hermetic tests, no install without asking).

## 6. Approaches

| | Approach | Trade-off |
|---|---|---|
| **A ✔** | **The app computes the layout live.** In a tidy workspace, positions are a pure function of the tree, the sibling order and the card sizes. Nothing is saved while tidy. A drag saves every visible position and ends the tidy state. The tidy flag is stored with the workspace in rlyehd. | Reflow is just a size change, so it's instant and easy to animate. Closing a card gives back exactly the layout from before. It costs a small protocol addition. |
| B | Compute the same layout, but save the new positions at every reflow. | No new flag. But opening and closing cards all day rewrites every position in `store.json`, and after a restart nothing says the workspace was arranged. |
| C | A layout library (dagre, elkjs). | Handles large, messy graphs. But it adds a heavy dependency, and small size changes can reorder or shift nodes unpredictably. |

**Picked: A** (user). The user picked it on 2026-12-23.

## 7. Design

### 7.1 The Arrange button

```
┌──────────────────────────────────────────────┐
│                  ┌──────┐                    │
│                  │ main │                    │
│                  └──┬───┘                    │
│          ┌──────────┼──────────┐             │
│       ┌──┴───┐   ┌──┴───┐   ┌──┴───┐         │
│       │iss-1 │   │iss-2 │   │iss-3 │         │
│       └──────┘   └──────┘   └──────┘         │
│                                              │
│ ── parent and child                          │
│ ╌╌ messages, fades after a minute      hide  │
│ [ Arrange ]                                  │
└──────────────────────────────────────────────┘
```

- **Where:** the bottom-left corner of the canvas, with the legend above it (my call). It's hidden on an empty canvas and in full-size.
- **Free workspace:** the button reads **Arrange**. Pressing it makes the workspace tidy, slides the cards into place, and fits the whole tree in view.
- **Tidy workspace:** the button reads **Arranged** and is highlighted in the accent green (`aria-pressed="true"`). Its tooltip: `Keeps the tree in rows until you drag a card.` Pressing it again fits the tree in view (my call).
- No keyboard shortcut (my call). ⌘0 fits the tree as before.

### 7.2 The tidy layout

All numbers are canvas pixels (my calls).

- **Rows.** A card's row is its depth: roots are in row 0, their children in row 1, and so on. Rows are aligned across all trees of the workspace. Each row is as tall as its tallest card, and cards sit at the top of their row. Between rows there are **80** px, enough for the connector and its label.
- **Columns.** Siblings stand side by side, **32** px apart, in their order (below). A subtree is as wide as its children side by side, or as wide as its own card if that is wider. A parent is centred over the middle of its first and last child, but never sticks out of its subtree. Several roots stand side by side, their trees **96** px apart.
- **Order.** Siblings and roots are ordered by their saved position, left to right (ties: top to bottom, then oldest first). Cards without a saved position (made while tidy) come last, oldest first. So arranging a hand-placed canvas keeps the order you had, and a new card appears at the right end of its row.
- **Origin.** The leftmost tree starts at x = 0 and row 0 at y = 0. The view moves to follow (7.4), not the layout.
- **A parent outside the workspace** (or not listed, like a session that couldn't be restored) makes its child a root, as today. A loop in the parent links must not hang the layout: one card in it counts as a root.

When a card opens live, its row grows to 460 px and its subtree widens. Rows below move down, cards to its right move right, and its parents re-centre:

```
                       ┌──────┐
                       │ main │
                       └──┬───┘
      ┌───────────────────┼───────────────────┐
   ┌──┴───┐   ┌───────────┴───────────┐   ┌───┴──┐
   │iss-1 │   │ iss-2 (live)          │   │iss-3 │
   └──────┘   │                       │   └──────┘
              │                       │
              └───────────┬───────────┘
                      ┌───┴──┐
                      │sub-2a│
                      └──────┘
```

Closing it gives back exactly the layout from before.

### 7.3 Leaving the tidy state

- **A drag ends it.** On drop, if the card moved, every card's current position is saved. The dragged card gets its drop point, and all others stay where they are. Then the workspace becomes free. A press that moves less than 4 px is a click, not a drag (my call).
- **What doesn't end it:** opening or closing a card, creating a session (a child by dragging a connector out, a root with ⌘T or a double-click, as today), marking done, or a session ending.
- **Positions while tidy:** nothing is saved, so the saved positions from before Arrange stay as they were. They provide the sibling order (7.2).
- **Creating while tidy:** the new session gets no saved position. A child appears at the right end of its siblings, a root at the right end of the first row. The drop point of a dragged connector is ignored.

### 7.4 Movement and the view

- **Everything slides** to its new place over about **200 ms**, connectors included, so lines never point at a card that isn't there yet. With "reduce motion" on, it jumps at once (my call).
- **What stays put on screen.** Whatever caused the reflow, one card keeps its place on screen, and the view pans to follow it:
  - the card you just closed;
  - the parent of a card you just created;
  - for any other change (a session ended, or a root was created), the live card you're typing in, or otherwise the first root.

  A card you just created is always in view: if it wouldn't be, the view pans by just enough to show it, even if the parent then moves (my call). A card you open is centred at 1:1, as today.
- **Live terminals** don't re-render or lose focus when they move.

### 7.5 Free workspaces

Positions stay yours, but cards now make room for open terminals and come back afterwards. This is my call, because it's what "rearrange around it" suggests for a hand-placed canvas.

- **A card's saved position is its home:** where you put it. Only your drag changes it. Making room is computed from the terminals that are open right now, in the order they were opened, and is never saved.
- **Closing a terminal** therefore puts the neighbours it pushed back home, and with every terminal closed, every card is home. It works the same after an app restart, because the open terminals are remembered.
- **Dragging a card onto an open terminal** makes room too: the card lands beside it, not under it. Dragging the open terminal itself moves the room it takes along with it.
- **Leaving the tidy state with a terminal open:** the positions you see become the homes. When you close that terminal later, its gap stays until you press Arrange again.

### 7.6 Connectors, labels, legend

- **Parent and child:** a solid elbow line in the accent green, in tidy and free workspaces alike. It runs from the parent's bottom centre down to a trunk, along the trunk, and down to the child's top centre, with slightly rounded corners.
  - **Tidy:** the trunk of a parent is at one height for all its children: 24 px below the bottom of the parent's row. So siblings share one line that splits only above each child, and no connector crosses a card.
  - **Free:** the trunk is halfway between the parent's bottom and the child's top. If the child isn't below the parent, the line takes a stepped route that fits their positions (builder).
- **Messages without a connector (the faint line):** a dashed curve, as today. Between two cards in the same row it dips below them instead of crossing them (my call).
- **Labels.** A connector or faint line with messages shows `✉ 3 · 14:03`: the count, and the time of the pair's latest message. A message that isn't from today shows its date instead, like `22 Dec` (my call). On a connector to a card below, the label sits on the last vertical piece, just above the child, so siblings' labels never overlap. Clicking the label opens the history, as today.
- **Pulses** run along the new lines as they do along the curves.
- **Legend.** Two small rows above the button: `── parent and child` and `╌╌ messages, fades after a minute`. A **hide** link collapses it to a small `legend` link, and the app remembers this (my call).

### 7.7 Full-size and the mini-map

The mini-map in full-size shows the same layout as the canvas: tidy when the workspace is tidy. Leaving full-size returns to the same view.

### 7.8 Where the state lives

- **rlyehd** stores `tidy` per workspace, in `store.json`, and tells the app when it changes. The contract:
  - `WorkspaceInfo` gains `tidy: bool` (`#[serde(default)]`, false).
  - `SetTidy { workspace, tidy }` → `Ok`, or `bad_request` for an unknown workspace. It is saved, and announced with `WorkspaceUpdated { workspace }`.
  - `CONTROL_PROTO_VERSION = 5`. The store version stays 4 (my call): losing the flag to an older build is harmless, and raising the version would stop that build from saving anything.
  - `SessionInfo` (and the store) gain `created_at` (`#[serde(default)]`): when the session was made, in milliseconds. A restore keeps it. It makes "oldest first" (7.2) survive a Mac restart, because the store's own order doesn't. Sessions from before this build have none: they count as older than all others, in the store's order.
- **The app** keeps the legend's hidden state.
- When a drag ends the tidy state, the positions are saved before the flag is cleared, so a crash in between leaves a tidy workspace, never a scrambled one (builder: the exact order of requests).

## 8. Done when

- Arrange on a canvas with a main session and 8 workers, some with children, gives aligned rows, a centred root, no overlapping cards and no connector crossing a card. Siblings are in their old left-to-right order.
- Opening and closing any card gives back the exact arrangement from before.
- Dragging one card moves only that card, and the workspace is free afterwards.
- Quitting the app, and restarting the Mac, bring the workspace back still arranged, with siblings in the same order, including ones made after Arrange.
- In a free workspace, opening and closing any number of terminals, in any order, leaves every card where it was before.
- Typing in a live terminal, its position on screen doesn't change when another session ends.

## 9. Left to the builder

- The layout function's code and where it lives (it must be pure and unit-tested), and how the slide is animated.
- The exact stepped route for connectors in free placement, and the curve of same-row faint lines.
- Tests: the layout, the reflow around open cards, the order, leaving by drag, the state across an rlyehd restart, and the connector and label positions.
