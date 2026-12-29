# Session List, Settings and Children per Row — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One tree of all sessions in the left menu that takes you to any of them with a click, a Settings dialog, and arranged rows that wrap after a chosen number of children.

**Architecture:** App only. `tidyLayout` becomes a recursive block layout with a `perRow` limit and tells which connectors run down a rail; `tendril` draws those. A pure `sessionTree.ts` orders the list and `SessionList.tsx` shows it in place of the workspace list. `App` owns the setting and one function, `goToSession`, that every row click calls.

**Tech Stack:** React 19, TypeScript, @xyflow/react, vitest with testing-library (jsdom).

**Spec:** `docs/superpowers/specs/2026-12-24-session-list-design.md`

## Global Constraints

- No change to rlyehd, its protocol or the holder; no new dependency.
- Children per row: 1 to 10 or All; default 3; a missing or unreadable value counts as 3. Only arranged workspaces.
- States are never shown by colour alone; everything is reachable with Tab.
- UI copy in plain words, English, as quoted here.
- Presses in the sidebar move no focus out of a terminal in use (`onMouseDown` → `preventDefault`), as its buttons do today.
- Work in the worktree `.claude/worktrees/session-list`. cthux is in daily use: no install, no running of the bundled app, without asking the user.
- Before the first task: `npm --prefix app ci --no-audit --no-fund`, then `npm --prefix app test` must pass.
- Per task: `npm --prefix app test && npm --prefix app run build` before the commit. Commits end with the session's attribution lines.

## Review Focus

- **A click on a session whose terminal is already shown full-size, with the focus in the issue search:** the terminal gets the keyboard back. (Task 5)
- **A session that ends, or a workspace that is removed, between render and click:** nothing happens, no error. (Task 5)
- **A parent loop or a parent in another workspace:** every session is listed exactly once. (Task 3)
- **Cards still sliding while a connector uses the rail:** its path stays finite and runs downwards, no loops. (Task 2)
- **A hand-edited or old value in `localStorage`** (`"0"`, `"11"`, `"2.5"`, `"{"`): treated as unset. (Tasks 1, 4)

## Files

| File | Responsibility |
|---|---|
| `perRow.ts` (new) | the setting: load, save, default |
| `tidy.ts`, `graph.ts`, `tendril.ts`, `edgePath.ts`, `MessageEdge.tsx`, `minimap.ts`, `FullSize.tsx`, `Canvas.tsx` | wrapped layout and its connectors |
| `sessionTree.ts` (new) | order and depth of the rows, pure |
| `SessionList.tsx` (new) | workspaces with their sessions; folds |
| `folds.ts` (new) | fold state in `localStorage` |
| `SettingsDialog.tsx` (new) | the dialog |
| `WorkspaceSidebar.tsx`, `IssueList.tsx`, `App.tsx`, `keymap.ts`, `styles.css` | wiring |

All in `app/ui/src/`; tests stand beside them.

---

### Task 1: The wrapped layout

**Files:** Create `perRow.ts`, `perRow.test.ts`. Modify `tidy.ts`, `graph.ts`, `tidy.test.ts`, `graph.test.ts`.

**Interfaces — produces:**
- `perRow.ts`: `DEFAULT_PER_ROW = 3`; `MAX_PER_ROW = 10`; `loadPerRow(): number` and `savePerRow(n: number): void`; All is `Infinity`, stored as `"all"`; key `cthux.perRow`.
- `tidyLayout(items: TidyItem[], perRow = Infinity): { at: Map<string, Pos>; rail: Map<string, number> }`. `rail`: for each child in its parent's second or later line, the rail's x minus the parent's centre x. `drop` and `TRUNK_DROP` go away: a trunk is now always right below its own parent.
- `toFlow(sessions, workspace, live, selected, perRow = Infinity)`; `FlowEdge` has `rail: number | null` instead of `drop`.

**The algorithm.** Keep `link` and `byOrder`. A node's **block** holds its card and everything below it. Bottom-up, with the existing explicit `order` array (a deep chain must not overflow the stack):
- Split the sorted kids into lines of `perRow`. Line width = sum of block widths + `GAP` between them. Line height = tallest block.
- `gutter = lines > 1 ? GAP : 0`. `inner = gutter + widest line`. Block width = `max(card.w, inner)`. Block height = `card.h + Σ (ROW_GAP + line height)`.

Top-down, from each block's top-left:
- Lines start at `x = block.x + (block.w - inner) / 2 + gutter`, all of them. The first line's y is `block.y + card.h + ROW_GAP`; each next one is the line height + `ROW_GAP` further down. Blocks in a line share its top.
- The card is at `block.y`, centred over the middle of the first line's first and last **card** centres, clamped into the block (as today). Without kids, it is centred in the block.
- Rail x = `block.x + (block.w - inner) / 2 + GAP / 2`.

Roots stand side by side, `TREE_GAP` apart, at y 0. Round at the end, as today.

- [ ] **Step 1: Tests.** `perRow.test.ts`: `null, "0", "11", "2.5", "-1", "x", "{"` → 3; `"1"` → 1; `"10"` → 10; `"all"` → `Infinity`; save then load gives back 5 and `Infinity`.

  `tidy.test.ts` (cards 220×112, terminals 720×460):
  - `four_children_make_two_lines`, `perRow` 3, kids a–d of main: a `{32,192}`, b `{284,192}`, c `{536,192}`, d `{32,384}`, main `{284,0}`; `rail` is exactly `{d: 16 - 394}`.
  - `a_line_starts_below_the_tallest_branch`: the same, with b having a child b1: b1 `{284,384}`, d `{32,576}`.
  - `an_open_terminal_moves_only_what_is_below_it`: the same with b live: `a` keeps y 192 and `c` too; a child of `a` is at y 384, not 732; d is below b1.
  - `one_per_row`: kids a, b with `perRow` 1: both at x 32, y 192 and 384; rail only for b.
  - `nothing_to_wrap_changes_nothing`: with no more than 3 kids each and all cards closed, `perRow` 3 equals `perRow` Infinity, and y is `depth * 192`.
  - Change `an_open_card_makes_room`: e is now at y 384. Remove all assertions on `drop`.
  - `random_trees_never_overlap` runs for `perRow` 1, 2, 3 and Infinity. Its "one y per depth" check becomes: siblings in one line share a y. New: for each railed child, no card meets the vertical segment at the rail's x from the parent's bottom + 80 to the child's top − 80.

  `graph.test.ts`: the two `drop` tests become: `rail` is null in a free workspace whatever `perRow` is, and null / a number for a tidy parent's 3rd / 4th child at `perRow` 3.
- [ ] **Step 2:** `npm --prefix app test -- perRow tidy graph` → FAIL.
- [ ] **Step 3:** Implement. In `rootsOf`, kids are sorted so that railed ones come first, the last line leftmost (by y descending), then the first line by centre as today; so tendrils don't cross at the parent.
- [ ] **Step 4:** The same command → PASS. The build fails until Task 2 where `drop` is still read; to keep this commit green, do Task 2's signature change (`drop` → `rail`) in `MessageEdge.tsx` and `Canvas.tsx` here, passing `null` to `tendril`.
- [ ] **Step 5: Commit** `feat(app): arranged children wrap into lines`.

---

### Task 2: Connectors along the rail

**Files:** Modify `tendril.ts`, `edgePath.ts`, `MessageEdge.tsx`, `minimap.ts`, `FullSize.tsx`, `Canvas.tsx`; tests `tendril.test.ts`, `edgePath.test.ts`, `minimap.test.ts`.

**Interfaces:**
- Consumes: `FlowEdge.rail`, `toFlow(…, perRow)`.
- Produces: `tendril(from: Pos, to: Pos, rail: number | null, root: number): Tendril`; `miniEdge(edge: FlowEdge, nodes: FlowNode[], rects: MiniRect[]): string` in `minimap.ts` (an SVG `points` list); `Canvas` and `FullSize` take a prop `perRow: number`.

**Route with a rail.** `railX = from.x + rail`. Three pieces: a cubic from the start (with its `root` offset) to `(railX, top)`; a straight line to `(railX, bottom)`; a cubic to `to`. `top = from.y + 72`, `bottom = to.y - 72` (72: `ROW_GAP` less the 8 px that the ports stick out). Both cubics leave and arrive vertically, with control points at half their height. If `top > bottom` (cards on their way), both are the middle of `from.y` and `to.y`. Width, suckers and outline go by the share of the whole length, as now, so `sample` takes a list of pieces. The label sits at `LABEL_AT` of the last cubic.

- [ ] **Step 1: Tests.** `tendril.test.ts`:
  - `without_a_rail_nothing_changed`: the existing cases with `null`.
  - `a_railed_line_stays_in_its_strip`: from `{394,112}` to `{142,384}`, rail −378: every centre-line sample with y between 192 and 304 has x within 16 of 16; the path starts at `from` and ends at `to`; the label is within 80 px above `to`.
  - `a_railed_line_stays_whole_while_cards_slide`: `to.y` from `from.y - 50` to `from.y + 300` in steps of 10: no `NaN` in `path` and `outline`; for `to.y > from.y`, y never decreases along the centre line.

  `minimap.test.ts`: `miniEdge` gives 2 points without a rail and 4 with one, the middle two at the same x, left of every sibling's rect.
- [ ] **Step 2:** `npm --prefix app test -- tendril minimap` → FAIL.
- [ ] **Step 3:** Implement. Remove `trunkOnTheWay`, `TRUNK_RISE` and their tests, which nothing uses any more. `FullSize` draws `<polyline className="mini-edge" fill="none">`. `App` passes `perRow={Infinity}` for now, so the canvas doesn't change yet.
- [ ] **Step 4:** Full tests and build → PASS.
- [ ] **Step 5: Commit** `feat(app): connectors to further lines run beside the cards`.

---

### Task 3: The session list

**Files:** Create `sessionTree.ts`, `sessionTree.test.ts`, `folds.ts`, `SessionList.tsx`, `session-list.test.tsx`. Modify `WorkspaceSidebar.tsx`, `App.tsx`, `styles.css`, `sidebar.test.tsx`.

**Interfaces — produces:**
- `sessionRows(sessions: SessionInfo[], workspace: string): { session: SessionInfo; depth: number }[]`: parents before children, siblings by `created_at` (null first), ties in list order. A parent not in this workspace makes a root; of a loop, the first in list order is the root. Iterative.
- `folds.ts`: `loadFold(key: string): boolean`, `saveFold(key: string, folded: boolean): void` (stores `"folded"`, or removes the key). Keys: `cthux.fold.sessions`, `cthux.fold.issues`, `cthux.fold.ws.<id>`.
- `SessionList` props: `workspaces`, `sessions`, `selected: string | null` (workspace), `session: string | null` (selected session), `onSelect(workspaceId)`, `onRemove(workspaceId)`, `onGoTo(sessionId)`.
- `WorkspaceSidebar` gets `session` and `onGoTo` and passes them on; `App` passes `session={selected}` and, until Task 5, `onGoTo={showSession}`.

**Markup.** The heading is a button "Sessions" with `aria-expanded`, replacing the "Workspaces" label. Inside `<nav aria-label="Workspaces and sessions">`, each workspace `<li>` holds the existing `.ws-row` with a fold button before it (`aria-label="Sessions of <name>"`, `aria-expanded`; an empty space of the same width if it has none), then a `<ul>` of session buttons. A session button: `|_` (`aria-hidden`, monospace, only at depth > 0), `<StatusEye>`, name, state word; so its accessible name is like `iss-1 needs you`. `aria-current="true"` on the selected one; `title` is name, newline, `agent_cwd ?? cwd`; class `done` when done, `needs-you` by `shownState`. Indent by depth, capped at 6 levels so that names stay readable.

- [ ] **Step 1: Tests.** `sessionTree.test.ts`: order with children and grandchildren and their depths; null `created_at` first; a parent in another workspace; a loop of two and a session that is its own parent, each session listed once; a chain of 5000 without an overflow.

  `session-list.test.tsx` (component, then `App` with the fakes of `sidebar.test.tsx`):
  - `lists_every_workspaces_sessions_as_a_tree`: rows in order; `|_` only on children.
  - `an_open_question_reads_needs_you`: `state: "idle"` with a question → name ends in `needs you`.
  - `folding_a_workspace_keeps_its_badge`, `folding_sessions_leaves_the_workspaces`: rows gone, badge and workspace button still there; after a remount still folded.
  - `a_state_change_unfolds_nothing`.
  - `a_removed_workspace_leaves_no_fold_behind`: its key is gone from `localStorage`.
  - `a_press_moves_no_focus`: `mouseDown` on a row and on both fold buttons is default-prevented.
  - `the_selected_row_scrolls_into_view`: `scrollIntoView` called with `{ block: "nearest" }` when `session` changes, not when a state does.
- [ ] **Step 2:** `npm --prefix app test -- sessionTree session-list` → FAIL.
- [ ] **Step 3:** Implement. jsdom has no `scrollIntoView`: call it as `el.scrollIntoView?.(…)`. In `dropWorkspace`, remove the fold key beside `liveKey`. Styles: the list scrolls by itself (`flex: 0 1 auto; min-height: 0`, no `40vh`), the issue section gets `min-height: 33%` of the sidebar while open; a done row is dimmed; needs-you words are amber. Adjust queries in `sidebar.test.tsx` and `hide-sidebar.test.tsx` that now also match rows, without weakening what they check.
- [ ] **Step 4:** Full tests and build → PASS.
- [ ] **Step 5: Commit** `feat(app): every session in the left menu, as a tree`.

---

### Task 4: Fold the issues; Settings

**Files:** Create `SettingsDialog.tsx`, `settings.test.tsx`. Modify `IssueList.tsx`, `WorkspaceSidebar.tsx`, `App.tsx`, `keymap.ts`, `styles.css`, `sidebar.test.tsx`, `keymap.test.ts`.

**Interfaces:**
- Consumes: `loadFold`/`saveFold`, `loadPerRow`/`savePerRow`, `perRow` props.
- Produces: `AppAction` `"settings"` for ⌘, ; `SettingsDialog` props `perRow`, `onPerRow(n)`, `engine`, `onEngine(e)`, `settings: BriefSettings | null`, `onWriter(w)`, `onClose()`. `WorkspaceSidebar` loses `engine`, `onEngine`, `settings`, `onWriter` and gets `onSettings()`.

**Dialog.** `.overlay` and `.dialog` as `WorkspaceDialog`, `role="dialog"`, `aria-modal`, title "Settings", a "Close" button; Esc and a click beside it close it. Rows:
- "Children per row": a `<select>` with 1–10 and All. Hint: "In arranged workspaces, further children start a new line."
- "Terminal": the existing segmented control. Hint: "Changing it reloads the window. Your sessions keep running."
- "Briefs": the existing one, with `WRITER_HINTS` moved here. Both hints show as text; Apple's is replaced by `apple_problem` when there is one.
- The "Stress test" link.

- [ ] **Step 1: Tests.** `settings.test.tsx`:
  - `the_button_and_cmd_comma_open_it`, and Esc closes it; ⌘, inside another dialog does nothing.
  - `children_per_row_applies_at_once_and_is_remembered`: `App` with a tidy workspace, a parent and 4 children: by default the 4th card's y is greater than the 3rd's; after choosing All they are equal; `localStorage["cthux.perRow"]` is `"all"`.
  - Move the writer-switch assertions here from `sidebar.test.tsx`, with the hints now found as text; `brief_settings_changed` still moves the switch.
  - `a_terminal_keeps_quiet_behind_it`: with a live selected terminal, the dialog has the focus, and keys typed there send nothing (`termInput` not called).

  `sidebar.test.tsx`: `folded_issues_load_nothing`: folded from `localStorage`, `listIssues` isn't called on mount, on a workspace switch or after 2 minutes; unfolding calls it once; folding and unfolding within 2 minutes doesn't call it again and keeps the rows and the search.

  `keymap.test.ts`: ⌘, → `settings`; `,` alone → terminal.
- [ ] **Step 2:** `npm --prefix app test -- settings sidebar keymap` → FAIL.
- [ ] **Step 3:** Implement. The Issues heading becomes a fold button like Sessions; folded, count, refresh, search and rows aren't rendered, but `IssueList` stays mounted. The footer is one button "⚙ Settings" (`title="Settings (⌘,)"`). `App` holds `perRow` in state from `loadPerRow()`, passes it to `Canvas` and `FullSize`, and an open dialog makes `active` false.
- [ ] **Step 4:** Full tests and build → PASS.
- [ ] **Step 5: Commit** `feat(app): settings in the left menu, and the issue list folds`.

---

### Task 5: A click goes to the session

**Files:** Modify `App.tsx`, `FullSize.tsx`; test `session-list.test.tsx`.

**Interfaces — produces:** `goToSession(id: string): void` in `App`, passed as `onGoTo`; `FullSize` prop `focusAsked: number` (added to its own `focusRequest`).

**Behaviour.** Look the session up in `sessionsRef`; gone → return. Note whether a session is shown full-size (`fullRef`). If the session is in another workspace: `flushSync` a `selectWorkspace`, and unless in full-size `setBack({ ws, view: { viewport: { x: 0, y: 0, zoom: 1 }, card: null } })`, as `leaveDialogTo` does; share that code. Then:
- in full-size, another session: `showFull(id)`;
- in full-size, the same one: close its brief and raise `focusAsked`;
- else `canvasRef.current?.openTerminal(id)`.

- [ ] **Step 1: Tests** (`App`, fakes with two workspaces; `termFocus` as in `sidebar.test.tsx`):
  - `a_click_opens_the_terminal_and_gives_it_the_keyboard`: the card is live, selected, `termFocus` called; a second click leaves it open.
  - `a_click_in_another_workspace_switches_first`: that workspace's row is current, the session's terminal is live, and only that workspace's `cthux.live.*` key contains the id.
  - `in_full_size_it_shows_that_session_full_size`, in the same and in another workspace.
  - `the_shown_one_gets_the_keyboard_back`: full-size, focus in the issue search, click its row → `termFocus` called again.
  - `an_open_brief_follows_and_closes_on_a_switch`.
  - `a_click_on_a_session_that_just_ended_does_nothing`: call the row's handler after `session_removed` (keep the handler from before the event) → no throw, selection unchanged.
- [ ] **Step 2:** `npm --prefix app test -- session-list` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Full tests and build → PASS.
- [ ] **Step 5: Commit** `feat(app): a click in the list opens the session`.

---

### Task 6: Look at it, check the whole, write the checklist

**Files:** Create `docs/spike/session-list-checklist.md`.

- [ ] **Step 1:** `scripts/check.sh` → passes.
- [ ] **Step 2: Look at it in a browser** with a throwaway, uncommitted Vite page that fakes the bridge as the tests do. Screenshots: 3 workspaces with 25 sessions beside a long issue list; long names at depth 4; a parent with 8 children, two of them with children of their own, one terminal open, at 3, 1 and All per row; the Settings dialog; full-size with its mini-map; a window 700 px high. Check that no connector crosses a card, both lists scroll, and "needs you" stands out. Fix what's wrong, with a test where one can catch it.
- [ ] **Step 3: Write the checklist** in the form of `docs/spike/look-checklist.md`, for the user to run in the real app: click between sessions on the canvas, in full-size and across workspaces, and type at once; a session that starts to need you in another workspace; folds and the setting after quitting; ⌘, from inside a terminal; arranged workspaces after the update; sliding with 10 or more sessions. Say what was checked here and what wasn't.
- [ ] **Step 4: Commit** `docs: checklist for the session list`.
