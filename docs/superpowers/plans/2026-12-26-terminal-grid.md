# Terminal Grid Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A button **Grid** next to **Fit to view** that replaces the canvas with all terminals of the workspace, some per row, scrolling, coloured by orchestrator.

**Architecture:** `App` gets a third view beside `Canvas` and `FullSize`: `Grid`. It mounts `TerminalView`s in a CSS grid, each once its tile comes near the visible part. Order comes from `sessionRows`, colours from a new pure function. The canvas is unmounted meanwhile and comes back through the existing `back` view.

**Tech Stack:** React, TypeScript, CSS grid with container units, IntersectionObserver, Vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-26-terminal-grid-design.md`

## Global Constraints

- UI only: no change in `crates/` or the protocol.
- UI texts: **Grid**, **Back to canvas**, **Full-size**, **Terminals per row**.
- Terminals per row: 1 to 6, 3 at first, localStorage `cthux.gridPerRow`; separate from `cthux.perRow`.
- Two rows fit in the window, but a tile is at least 280 px high.
- Six colours, then repeated: `#4da3ff #ff7ac0 #8b8bff #7fd0ff #b57bff #e07bff` (blue to pink, mixed so that neighbours differ). None: `var(--line)`.
- One client per session: never mount `Grid` together with `Canvas` or `FullSize`.
- Comments only for reasons the code can't show. Never raise a time limit.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Two small additions to the spec

- Each tile has a button **Full-size**, because ⌘↩ alone is not visible. A double-click on the tile's header does the same.
- Each tile has the ⓘ for its brief, and the brief opens over the grid's right side as in full-size. The left menu can open briefs, which would otherwise do nothing here.

## Review Focus

1. A card is selected but not open, and you click **Grid**: its terminal must not take the keyboard. (Task 4)
2. ⌘J goes to a session far below, not connected yet: it connects, is scrolled to, and takes the keyboard. (Tasks 3, 4)
3. A scroll that began on the grid passes over the terminal in use: the grid scrolls on. (Task 2)
4. The session shown full-size from the grid ends: you are back in the grid, not on the canvas. (Task 4)
5. A brief is opened from the left menu while no tile is in use: no terminal takes the keyboard. (Task 4)

---

### Task 1: The setting and the colours

**Files:**
- Modify: `app/ui/src/perRow.ts`, `app/ui/src/SettingsDialog.tsx`, `app/ui/src/App.tsx` (state `gridPerRow`, dialog props)
- Create: `app/ui/src/leadColors.ts`
- Test: `app/ui/src/perRow.test.ts`, `app/ui/src/leadColors.test.ts`, `app/ui/src/settings.test.tsx`

**Interfaces:**
- Produces: `DEFAULT_GRID_PER_ROW = 3`, `MAX_GRID_PER_ROW = 6`, `loadGridPerRow(): number`, `saveGridPerRow(n: number): void` in `perRow.ts`
- Produces: `LEAD_COLORS: readonly string[]`; `leadColors(rows: SessionInfo[], sessions: SessionInfo[]): Map<string, { lead: string; color: string }>` — session id → name of its orchestrator (its own name for an orchestrator) and colour; no entry without one
- Produces: `SettingsDialog` props `gridPerRow: number`, `onGridPerRow: (n: number) => void`

- [ ] **Step 1: Write the failing tests**

`perRow.test.ts`, `describe("terminals per row in the grid")`:
- `is_three_when_unset_or_unreadable`: unset, `""`, `"0"`, `"7"`, `"2.5"`, `"all"`, `"x"` → 3
- `reads_one_to_six_and_is_remembered`: `saveGridPerRow(6)` → `loadGridPerRow()` is 6, and `loadPerRow()` is still 3

`leadColors.test.ts` (sessions built as in `settings.test.tsx`):
- `an_orchestrator_and_those_it_leads_share_a_color`: `lead` (orchestrator) → `a` → `b`: all three `{ lead: "lead", color: LEAD_COLORS[0] }`
- `a_nested_orchestrator_has_its_own`: `lead` → `sub` (orchestrator) → `c`: `sub` and `c` have `{ lead: "sub", color: LEAD_COLORS[1] }`
- `no_orchestrator_no_color`: a session alone, and a child of a plain session: `has(id)` is false
- `the_seventh_starts_again`: seven orchestrators: the 7th has `LEAD_COLORS[0]`
- `an_orchestrator_in_another_workspace_counts`: it is in `sessions`, not in `rows`; its child in `rows` has `{ lead: its name, color: LEAD_COLORS[0] }`

`settings.test.tsx`:
- `terminals_per_row_has_its_own_choice`: the combobox **Terminals per row** has the options 1 to 6 and value `"3"`; choosing `5` stores `"5"` under `cthux.gridPerRow` and leaves `cthux.perRow` unset

- [ ] **Step 2: See them fail**

Run: `npm --prefix app test -- perRow leadColors settings`
Expected: FAIL, missing exports and no "Terminals per row"

- [ ] **Step 3: Implement**

`leadColors`: walk `rows` in order; the lead is the session itself if `orchestrator`, else `orchestratorOf(sessions, s)`. A lead not seen before gets the next colour. In the dialog, the new setting stands below **Children per row**, with the hint "In the grid, which shows every terminal of a workspace."

- [ ] **Step 4: See them pass**

Run: `npm --prefix app test -- perRow leadColors settings` → PASS; `npm --prefix app run build` → no type errors

- [ ] **Step 5: Commit** — `feat: a setting for terminals per row, and colours by orchestrator (#184)`

---

### Task 2: Who scrolls in the grid

**Files:**
- Create: `app/ui/src/gridWheel.ts`
- Modify: `app/ui/src/canvasWheel.ts` (export `PAUSE_MS`)
- Test: `app/ui/src/gridWheel.test.ts`

**Interfaces:**
- Produces: `routeGridWheel(scroller: HTMLElement): () => void` — returns how to stop. The terminal in use is the one inside `.nowheel`, as on the canvas.

- [ ] **Step 1: Write the failing tests** (jsdom; dispatch cancelable `WheelEvent`s on elements inside a scroller, with a listener on the terminal that notes what reaches it)

- `over_another_terminal_the_grid_scrolls`: `deltaY: 40` on `.live-body` → `scroller.scrollTop` is 40, `defaultPrevented`, the terminal saw nothing
- `the_terminal_in_use_scrolls_itself`: on `.live-body.nowheel` → `scrollTop` stays 0, the terminal saw it
- `a_scroll_the_grid_began_stays_its_own`: one on `.live-body`, then one within 150 ms on `.nowheel` → `scrollTop` is the sum; after a pause of 150 ms the terminal gets it
- `lines_count_as_lines`: `deltaMode: 1, deltaY: 3` → `scrollTop` 48 (16 px a line)
- `a_pinch_does_nothing`: `ctrlKey: true` over another terminal → `scrollTop` 0, `defaultPrevented`
- `elsewhere_the_browser_scrolls`: on a header → not prevented, but it starts the grid's scroll

- [ ] **Step 2: See them fail** — `npm --prefix app test -- gridWheel` → module not found

- [ ] **Step 3: Implement** — a capture, non-passive listener as in `routeWheel`. xterm's viewport scrolls natively, so stopping the event isn't enough: prevent the default and add the delta to `scrollTop`.

- [ ] **Step 4: See them pass** — `npm --prefix app test -- gridWheel canvas` → PASS

- [ ] **Step 5: Commit** — `feat: the grid scrolls unless the terminal in use does (#184)`

---

### Task 3: The grid

**Files:**
- Create: `app/ui/src/Grid.tsx`
- Modify: `app/ui/src/styles.css` (after the full-size section)
- Test: `app/ui/src/grid.test.tsx`

**Interfaces:**
- Consumes: `leadColors`, `routeGridWheel`, and existing `sessionRows`, `InTurn`, `TerminalView`, `AskedBar`, `BriefPanel`, `briefView`, `InfoButton`, `StatusEye`, `OrchestratorBadge`, `NextButton`, `sessionLabels`, `shownState`
- Produces:

```ts
export interface GridHandle {
  /** Scrolls to a session's tile; its terminal takes the keyboard. */
  show(id: string): void;
}
interface Props {
  ref?: Ref<GridHandle>;
  workspace: WorkspaceInfo;
  sessions: SessionInfo[];
  perRow: number;
  selected: string | null;
  term: NodeActions["term"];
  active: boolean;
  briefs: Briefs;
  briefFor: string | null;
  onBrief: (id: string | null) => void;
  /** How far down the grid is; outlives it while a session is shown full-size. */
  scroll: RefObject<number>;
  waiting: number | null;
  onNext: () => void;
  onSelect: (id: string | null) => void;
  onFull: (id: string) => void;
  onGoTo: (id: string) => void;
  onBack: () => void;
  onAppAction: (a: AppAction) => void;
}
export function Grid(props: Props): ReactNode;
```

- [ ] **Step 1: Write the failing tests** (mock `./bridge` and `./engine` as `settings.test.tsx` does; stub `IntersectionObserver` with one the test triggers; stub `Element.prototype.scrollIntoView`)

- `shows_every_session_of_the_workspace_in_the_menus_order`: roots, a child and one of another workspace → the `role="group"` tiles, named after the sessions, in `sessionRows` order, without the other workspace's
- `puts_so_many_in_a_row`: `perRow={4}` → `--per-row` on `.grid-tiles` is `"4"`
- `a_terminal_connects_when_its_tile_comes_near_and_stays`: no `attach` before the observer reports; one after; still attached (`detach` not called) once it reports the tile gone
- `the_selected_one_connects_at_once`: selected, never reported near → attached, and focused
- `tiles_have_their_orchestrators_color`: `--lead` of lead and child is `LEAD_COLORS[0]`, and the child's header title contains "lead"; a lone session has no `--lead`
- `a_press_selects_and_beside_the_tiles_deselects`: `onSelect("a")`, then `onSelect(null)`
- `full_size_by_button_and_by_double_click`: **Full-size** and a double-click on the header each call `onFull("a")`; a double-click in the terminal doesn't
- `only_the_terminal_in_use_keeps_the_keyboard`: focus in tile a's `.term-host`, then `selected={null}` → it is blurred
- `show_scrolls_and_selects`: `ref.show("c")` → `scrollIntoView({ block: "nearest" })` on c's tile, `onSelect("c")`; if c is selected already, its terminal is focused again
- `comes_back_where_it_was`: mounted with `scroll.current = 300` → `scrollTop` 300; scrolling to 500 sets `scroll.current` to 500
- `done_is_dimmed_and_needs_you_marked`: tile classes contain `done` and `needs_you`
- `a_brief_opens_beside_the_tiles`: `briefFor="a"` → complementary "Brief" is shown
- `says_when_there_is_nothing`: no sessions → "No sessions in this workspace." and **Back to canvas** still there

- [ ] **Step 2: See them fail** — `npm --prefix app test -- src/grid.test.tsx` → module not found

- [ ] **Step 3: Implement `Grid.tsx`**

- `<section className="grid-view" aria-label="{workspace}, all terminals">`: a `header.full-header` (so it keeps clear of the button of a hidden left menu) with the workspace's name, the number of sessions, `NextButton` if `waiting !== null`, and **Back to canvas**; then `.grid-scroll` with `.grid-tiles`; then the `BriefPanel`.
- A tile is a component of its own, `memo`: `session-node session-live grid-tile {state}` plus `orchestrator`, `selected`, `done`. These classes bring the borders, the dimming and the marks for a dropped issue. It has `role="group"`, `aria-label={name}` and `data-session-drop={id}`.
- Tile header (`live-header`): eye, name, `OrchestratorBadge short` for an orchestrator, `agent · state`, ⓘ, **Full-size**. Its title is the folder, and "Led by {lead}" for a session that isn't the lead itself.
- A press on ⓘ, **Full-size** or the `AskedBar` doesn't select. `live-body` gets `nowheel` only on the tile in use.
- One `IntersectionObserver` for all tiles, `root` the scroller, `rootMargin: "50% 0px"`. A tile once near stays so, kept by session id in the grid's state. The terminal shows inside `InTurn first={selected}` if near or selected.
- On mount: restore `scrollTop`, then bring the selected tile into view (`nearest`), both in a layout effect.
- The blur effect is that of `Canvas.tsx` ("Only the active terminal may keep the keyboard"), with the tile instead of the node.

- [ ] **Step 4: Styles**

- `.grid-view`: as `.fullsize`. `.grid-scroll`: `flex: 1; min-height: 0; overflow-y: auto; container-type: size`.
- `.grid-tiles`: `display: grid; gap: 8px; padding: 8px; grid-template-columns: repeat(var(--per-row), minmax(0, 1fr)); grid-auto-rows: max(280px, calc((100cqh - 24px) / 2))`.
- `.grid-tile`: `position: relative; height: 100%; min-width: 0; padding-left: 5px`, and a `::before` of 5px over the full height on the left, `background: var(--lead, var(--line))`. Header: `cursor: default`, and only the name may shrink.
- The section's name in the comment is "Grid: every terminal of a workspace".

- [ ] **Step 5: See them pass** — `npm --prefix app test -- src/grid.test.tsx` → PASS; `npm --prefix app run build` → no errors

- [ ] **Step 6: Commit** — `feat: a grid of every terminal in a workspace (#184)`

---

### Task 4: In and out

**Files:**
- Modify: `app/ui/src/CanvasCorner.tsx` (prop `onGrid`), `app/ui/src/Canvas.tsx` (prop `onGrid: () => void`, passed on), `app/ui/src/App.tsx`, `app/ui/src/FullSize.tsx` (prop `backTo: "canvas" | "grid"` for the hint "back to …")
- Test: `app/ui/src/grid-app.test.tsx`; adapt props in `app/ui/src/canvas.test.tsx`

**Interfaces:**
- Consumes: `Grid`, `GridHandle` (Task 3); `gridPerRow` (Task 1)
- Produces: in `App`, `grid: boolean`, `gridRef`, `gridScroll`, `openGrid()`

- [ ] **Step 1: Write the failing tests** (render `App` as `hide-sidebar.test.tsx` does)

- `the_button_replaces_the_canvas_and_back_returns_to_it`: **Grid** → no `.react-flow`, every session has a tile; **Back to canvas** → the canvas; `cthux.live.default` is unchanged
- `the_canvas_comes_back_at_its_view`: `Canvas` gets the `back` view that was saved when the grid opened, also after a session was shown full-size from the grid
- `a_selected_card_does_not_get_the_keyboard`: select a closed card, **Grid** → no terminal focused; with an open, selected terminal → that one is focused
- `cmd_enter_goes_full_size_and_back_to_the_grid`: select a tile, ⌘↩ → full-size with "back to grid"; ⌘↩ → the grid
- `a_session_that_ends_full_size_leads_back_to_the_grid`: emit `session_removed` for it → the grid
- `the_left_menu_goes_to_a_tile`: click a session of this workspace in the menu → its tile is selected, still the grid
- `next_goes_to_the_tile_that_waits`: ⌘J with one session in `needs_you` → its tile is selected and focused
- `another_workspace_leaves_the_grid`: ⌘2 → the canvas; ⌘1 → still the canvas
- `a_brief_from_the_menu_takes_no_keyboard`: nothing selected, open a brief from the menu's waiting or session list → the brief shows, no terminal is focused
- `a_notice_is_not_typed_into_the_tile_in_use`: the selected tile's session has `notice: true` and is idle, `document.hasFocus()` is true → `sendNotice` isn't called; deselected → it is
- `cmd_0_and_cmd_t_do_nothing`: still the grid, no dialog

- [ ] **Step 2: See them fail** — `npm --prefix app test -- grid-app` → no button "Grid"

- [ ] **Step 3: Implement**

- `openGrid`: `setBack({ ws, view: canvasRef.current.view(selected ?? "") })`, `gridScroll.current = 0`, deselect unless the selected session is in `live`, `setGrid(true)`.
- `toggleFull`: from the grid it must leave `back` alone. There is no canvas then, and `setBack(null)` would lose the view.
- `inUse`: full-size, else in the grid the selected session if it is in this workspace, else as today.
- `showSession`: in the grid it opens the brief and selects nothing.
- `goToSession` and `openTerminal`: in the grid, for a session of this workspace, `gridRef.current?.show(id)`. For another workspace, `enterWorkspaceOf` leaves the grid through `selectWorkspace`, which also does `setGrid(false)`.
- Render: full-size, else grid, else canvas.
- The button in `CanvasCorner` stands right of **Fit to view**, with the title "Show every terminal of this workspace side by side".

- [ ] **Step 4: See them pass** — `npm --prefix app test` → all PASS; `npm --prefix app run build` → no errors

- [ ] **Step 5: Commit** — `feat: the button Grid opens it in place of the canvas (#184)`

---

### Task 5: Handbook

**Files:**
- Modify: `docs/handbook/03-canvas.md` (new section "See all terminals side by side" after "See everything"), `docs/handbook/09-settings-and-shortcuts.md` (the setting; ⌘↩ also goes back to the grid)
- Modify: `e2e/handbook/03-canvas.spec.ts`, `e2e/handbook/09-settings-and-shortcuts.spec.ts`
- Create: `docs/handbook/images/grid.png` (by `capture(page, "grid")`)

**Interfaces:**
- Consumes: the UI texts and classes of Tasks 1 to 4

- [ ] **Step 1: Write the chapter's text, each fact with its claim**

| Claim | Fact |
|---|---|
| `grid.open` | **Grid** shows the terminals of all sessions of the workspace instead of the canvas |
| `grid.scroll` | three stand side by side; scroll for the rest |
| `grid.color` | an orchestrator and the sessions it leads have the same colour at the left edge |
| `grid.type` | click a terminal and type |
| `grid.full-size` | **Full-size** or ⌘↩ shows one alone, ⌘↩ goes back to the grid |
| `grid.menu` | a click on a session in the left menu goes to its terminal |
| `grid.back` | **Back to canvas**: the canvas is as you left it |
| `settings.grid-per-row`, `settings.grid-per-row-default` | **Terminals per row**, 1 to 6, at first 3 |

- [ ] **Step 2: Write their tests**, with seven sessions, two of them orchestrators (`e2e/support/orchestrators.ts`). `grid.type` types into a real shell and reads the result. `grid.scroll` compares the tiles' boxes (3, 3, 1) and scrolls with the mouse over a terminal that isn't in use. `grid.color` compares the computed `::before` background of lead, child and a lone session. Turn each expectation wrong once and see it fail.

- [ ] **Step 3: Run the chapters** — first `npm --prefix app run build`, then `npm --prefix e2e test -- e2e/handbook/03 e2e/handbook/09` (one call: Playwright already runs 4 tests at once) → PASS. `npm --prefix e2e run check` → no claim without a test

- [ ] **Step 4: Retake the pictures** — `npm --prefix e2e run screenshots`. The new button is in every picture that shows the canvas's corner, and the settings' picture has a new line. Look at each changed one.

- [ ] **Step 5: Commit** — `docs: the handbook explains the grid (#184)`

---

### Task 6: Full check and signoff

- [ ] **Step 1:** `scripts/check.sh` in the background (it takes the lock itself) → passes
- [ ] **Step 2:** `scripts/signoff.sh up`, then ask the user to try it with an orchestrator and at least seven sessions: open the grid (does the window stay smooth?), read at 3 per row, scroll over terminals, type in one, ⌘↩ there and back, change **Terminals per row**, go back to the canvas
- [ ] **Step 3:** Once they agree: push, open the PR with `Closes #184`, and try the merge with `origin/main`
