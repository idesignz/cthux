# cthux Plan 5: Tidy Layout ("Arrange")

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An Arrange button turns a workspace's canvas into a tidy tree that reflows around opened cards until you drag one. Connectors become elbows with labels, and a small legend explains the lines.

**Architecture:**
- **Tidy is computed, never saved.** While a workspace is tidy, the app computes every position with a pure function (`tidy.ts`) from the tree, the sibling order and the card sizes. rlyehd stores only a `tidy` flag per workspace, plus a creation time per session for the order. The first drag saves every visible position, then clears the flag.
- **Free placement changes too.** A saved position is a card's home. Room for open terminals is computed on top of the homes (`makeRoom` once per open terminal, in the order they were opened) and is never saved.
- **One place turns state into nodes.** `toFlow` (`graph.ts`) picks tidy or free positions, for both the canvas and the full-size mini-map. The canvas slides nodes from old to new positions and pans the view so one card keeps its place on screen.

**Tech Stack:** as in Plans 1–4 (React 19, @xyflow/react 13.1, vitest, Rust). No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-tidy-layout-design.md` (approved 2026-12-23). It builds on `2026-12-16-cthux-v1-design.md` §7.2 and §7.5. The section numbers below refer to the tidy-layout design.

**The user's decisions:** an Arrange button (2026-12-23), tidy until you drag (2026-12-23), the app computing the layout live (2026-12-23), and the network-map look (2026-12-22). Everything else marked "my call" in the design was approved with it.

**Scope.**
- **In:** the `tidy` flag and `created_at`, the tidy layout, homes and computed room in free workspaces, the Arrange button and legend, leaving by drag, elbow connectors with labels, the slide, and keeping your terminal in place.
- **Not in:** wrapping rows, reordering or re-parenting by drag, routing connectors around cards in free workspaces, workspace management, and the "clicking a choice Claude offers" bug.

## Global Constraints

- macOS only. Claude Code ≥ 2.1.224.
- **Every app shortcut uses ⌘. No bare-key app shortcuts. Esc always goes to the terminal.** This plan adds no shortcut.
- **Core actions have a visible button.** Here that's Arrange, and the legend's `hide` and `legend` links.
- **Protocol stability:**
  - The control protocol only grows: `CONTROL_PROTO_VERSION = 5`, with `#[serde(default)]` on every new field.
  - The holder protocol and `cthux-holder` are not changed.
  - `STORE_VERSION` stays 4. A Plan-4 `store.json` loads with no loss.
- The app never special-cases Claude beyond its agent label, as before.
- **Sizes and timing, exactly:**
  - card 220×112, live 720×460;
  - tidy: 32 px between siblings, 80 px between rows, 96 px between trees, trunk 24 px below the parent's row;
  - slide 200 ms;
  - drag threshold 4 px.
- **Copy, exactly:** `Arrange`, `Arranged`, `Keeps the tree in rows until you drag a card.`, `parent and child`, `messages, fades after a minute`, `hide`, `legend`, and labels like `✉ 3 · 14:03` or `✉ 3 · 22 Dec`.
- Palette: `#0f3b3a`, accent `#39ff9f`, text `#ece6d6`, amber `#ffb347`.
- **The user lives in cthux while this is built.** Every executor follows these rules:
  - Never write under `target/release/`. Bundle with `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`.
  - Never touch `~/.local/state/cthux` in tests. Use a short temp `CTHUX_HOME` (`/tmp/cx…`).
  - Never kill processes by name; only kill pids you started.
  - Never run `launchctl`, never write `~/Library/LaunchAgents`, and no globs over `~/Library`.
  - No osascript or System Events, no screen recording, and no foreground app windows (no `tauri dev`).
  - Installing a build means quitting the user's cthux, so ask first.
- `scripts/check.sh` is the one green check (Rust, vitest, tsc and the vite build).

## Review Focus

1. **A click that wobbles.** Pressing a card and moving less than 4 px, or dragging it back to where it started, keeps the workspace tidy and saves nothing. Test: Task 4 `a_wobble_or_a_drag_back_stays_tidy`.
2. **Several terminals in a free workspace,** opened and closed in any order, or one of their sessions ending. Every card ends up home, and none is left under an open terminal. Test: Task 3 `room_is_undone_in_any_order`.
3. **Another session ends while you type in a tidy workspace.** Your terminal's place on screen doesn't change. Test: Task 6 `your_terminal_stays_put_when_a_session_ends`.
4. **A parent that isn't on this canvas, or a loop of parents** (a damaged store). The cards are still laid out, as roots, and nothing hangs. Test: Task 2 `odd_parents_become_roots`.
5. **Siblings made after Arrange, then a Mac restart.** They come back in the same order. Test: Task 1 `reboot_keeps_tidy_and_creation_order`.

---

## File Structure

```
crates/cthux-proto/src/control.rs     WorkspaceInfo.tidy, SessionInfo.created_at, SetTidy, WorkspaceUpdated; proto 5
crates/rlyehd/src/store.rs            StoredSession.created_at
crates/rlyehd/src/registry.rs         set_tidy; created_at kept through discover and restore
crates/rlyehd/src/api.rs              SetTidy; created_at on create
crates/rlyehd/src/workspaces.rs       tidy: false in default_workspace
app/src-tauri/src/{lib,rlyeh_client}.rs   the set_tidy command
app/ui/src/protocol.ts, bridge.ts, workspaces.ts   TS mirror, setTidy, upsert on workspace_updated
app/ui/src/tidy.ts                    NEW: tidyLayout (pure)
app/ui/src/layout.ts                  + roomFor (homes plus open terminals → shown positions)
app/ui/src/graph.ts                   toFlow: tidy or free positions; connector drop per edge
app/ui/src/edgePath.ts                NEW: connector and faint-line paths, label point, label time (pure)
app/ui/src/view.ts                    NEW: slide, keep-in-place, pan-into-view, fit (pure)
app/ui/src/CanvasCorner.tsx           NEW: Arrange button and legend
app/ui/src/{Canvas,App,FullSize,MessageEdge,NewSessionDialog,SessionNode}.tsx, messages.ts, styles.css
docs/spike/tidy-checklist.md          NEW (Task 7)
docs/superpowers/backlog.md           (Task 7)
```

---

### Task 1: The tidy flag and creation times in rlyehd

**Files:**
- Modify: `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/{store.rs,registry.rs,api.rs,workspaces.rs}`, `app/src-tauri/src/{lib.rs,rlyeh_client.rs}`, `app/ui/src/{protocol.ts,bridge.ts,workspaces.ts}`
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/src/{store.rs,registry.rs}` (unit), `crates/rlyehd/tests/{service.rs,restore.rs}`, `app/ui/src/{protocol,workspaces}.test.ts`

**Interfaces — Produces:**
```rust
pub const CONTROL_PROTO_VERSION: u16 = 5;
// WorkspaceInfo gains: #[serde(default)] pub tidy: bool,        // arranged: the app computes the positions
// SessionInfo gains:   #[serde(default)] pub created_at: Option<u64>,  // ms since the epoch; None from before Plan 5
// Request: SetTidy { workspace: String, tidy: bool }
// Event:   WorkspaceUpdated { workspace: WorkspaceInfo }        // declared before Unknown
// registry.rs: pub fn set_tidy(&self, workspace: &str, tidy: bool) -> bool   // false: no such workspace
```
```ts
// protocol.ts: WorkspaceInfo gains tidy: boolean; SessionInfo gains created_at: number | null
export function normalizeWorkspace(w: Omit<WorkspaceInfo, "tidy"> & { tidy?: boolean }): WorkspaceInfo;  // tidy ?? false
// bridge.ts
export const setTidy: (workspace: string, tidy: boolean) => Promise<void>;   // invoke("set_tidy")
```
- **`set_tidy`** saves the store and sends `WorkspaceUpdated` only when the flag changes. `SetTidy` answers `Ok`, or `bad_request` for an unknown workspace, as `SetDone` does.
- **`created_at`:** `api::create` sets `Some(now in ms)`. `StoredSession` carries it (`#[serde(default)]`), and `discover` and `restore` keep it.
- **The app:** the Tauri command `set_tidy(workspace, tidy)` follows `set_done`. `bridge.ts` normalizes workspaces wherever it receives them (`listWorkspaces`, `createWorkspace`, `workspace_added`, `workspace_updated`). `reduceWorkspaces` upserts on `workspace_updated` too. `rlyeh_client::track` ignores `WorkspaceUpdated`.

- [ ] **Step 1: Write failing tests:**
  - `proto.rs` `v5_shapes`:
    - `SetTidy{workspace:"w",tidy:true}` → `{"op":"set_tidy","workspace":"w","tidy":true}`;
    - `WorkspaceUpdated` → `"type":"workspace_updated"`;
    - a Plan-4 workspace JSON parses with `tidy: false`, and a Plan-4 session JSON with `created_at: None`.
  - `store.rs` `store_plan4_file_loads`: neither new field present → `false` and `None`; saving writes both. Update the shape test.
  - `registry.rs` `set_tidy_is_saved_and_announced_once`: true → one `WorkspaceUpdated` with `tidy: true`, and the store has it; true again → no event; an unknown id → false.
  - `service.rs` `create_sets_created_at`: two creates give two increasing times, both within 5 s of now.
  - `restore.rs` `reboot_keeps_tidy_and_creation_order` *(Review Focus 5)*. Make a tidy workspace with `p` and children `c1`, `c2`, `c3`, created in that order without positions. Exit `c1` first and then `c2`, so the store order changes (`CTHUX_END_GRACE_MS=60000`), and call `reboot()`. Then `ListWorkspaces` has `tidy: true`, and each session's `created_at` is the one from before.
  - `workspaces.test.ts`: `workspace_updated` replaces by id. `protocol.test.ts`: `normalizeWorkspace` fills `tidy: false`, and `normalizeSession` fills `created_at: null`.
- [ ] **Step 2:** `cargo test -p cthux-proto -p rlyehd` and `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. Fix every `WorkspaceInfo { … }` and `SessionInfo { … }` literal the new fields break.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): tidy flag per workspace; creation time per session; control v5`.

---

### Task 2: The tidy layout function

**Files:**
- Create: `app/ui/src/tidy.ts`, `app/ui/src/tidy.test.ts`

**Interfaces — Produces:**
```ts
export const ROW_GAP = 80, TREE_GAP = 96, TRUNK_DROP = 24;   // siblings: GAP (32) from layout.ts
/** One card, in list order (the order of last resort). `parent`: null for a root or a parent not on this canvas. */
export type TidyItem = { id: string; parent: string | null; w: number; h: number; position: Pos | null; createdAt: number | null };
export type Tidy = {
  at: Map<string, Pos>;      // each card's top-left
  drop: Map<string, number>; // per parent: from its bottom edge down to its children's trunk
};
export function tidyLayout(items: TidyItem[]): Tidy;
```
- **Tree.** A card whose parent isn't in `items` is a root. In a loop of parents, the first card of the loop in list order is a root (design 7.2).
- **Order** of siblings and of roots:
  1. cards with a position, by x, then y;
  2. then cards without one;
  3. in both groups, ties go by `createdAt` ascending with `null` first, then by list order.
- **Placement:**
  1. A card's row is its depth. Row 0 starts at y = 0. Each row is as tall as its tallest card, and the next row starts 80 px below it. A card's y is its row's top.
  2. `width(n) = max(n.w, Σ width(child) + 32 × (children − 1))`.
  3. Trees stand side by side from x = 0, 96 px apart.
  4. Inside its span `[x0, x0 + width(n)]`, the children block is centred, and children are placed left to right 32 px apart, each in its own span.
  5. A leaf is centred in its span. A parent is centred over the midpoint between its first and last child's card centres, then clamped so that it stays inside its span.
  6. All coordinates are rounded.
- **`drop(p)`** = (bottom of `p`'s row + 24) − (`p`'s own bottom edge).

- [ ] **Step 1: Write failing tests** (C = card 220×112, L = live 720×460):
  - `three_children_under_a_centred_root`: `main` with children `a`, `b`, `c` (all C) → main (252, 0), a (0, 192), b (252, 192), c (504, 192), and `drop(main) = 24`.
  - `an_open_card_makes_room`: the same with `b` as L, `b` having child `d` (C) and `a` having child `e` (C) → main (502, 0), a (0, 192), b (252, 192), c (1004, 192), e (0, 732), d (502, 732); `drop(main) = 24`, `drop(b) = 24`, `drop(a) = 372`.
  - `closing_restores_exactly`: the layout with `b` as C is `toEqual` before and after a run with `b` as L.
  - `a_parent_never_leaves_its_span`: root `p` (L) with children `a` (C) and `b` (C, with two C children) → p at x = 0.
  - `trees_stand_side_by_side`: roots `r1` and `r2` (C), `r1` with two C children → r1 (126, 0), r2 (568, 0).
  - `keeps_the_order_you_had`: siblings saved at x 500, 0, 250 → in the order 0, 250, 500. Equal x → by y. Ones without a position come last, by `createdAt`, with `null` before any time.
  - `odd_parents_become_roots` *(Review Focus 4)*: a parent id not in `items`, and `a ↔ b` as each other's parents → every card has a finite position, and the call returns.
  - `random_trees_never_overlap`: 200 trees from a seeded generator (2–30 cards, about a third live) → no two cards overlap, same-row cards share their y, siblings are in order, and each parent's card is inside its subtree's span.
- [ ] **Step 2:** `npm --prefix app test -- tidy` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): tidy tree layout`.

---

### Task 3: Free workspaces: homes and computed room

**Files:**
- Modify: `app/ui/src/{layout.ts,graph.ts,Canvas.tsx}`
- Test: `app/ui/src/{layout,graph}.test.ts`, `app/ui/src/canvas.test.tsx`

**Interfaces — Produces:**
```ts
// layout.ts
/** Shown positions of cards at their homes once `open` terminals (in the order opened) have made room. */
export function roomFor(homes: ReadonlyMap<string, Pos>, open: Iterable<string>): Map<string, Pos>;
// graph.ts: toFlow takes the whole workspace
export function toFlow(sessions: SessionInfo[], workspace: WorkspaceInfo, live: ReadonlySet<string>, selected: string | null): { nodes: FlowNode[]; edges: FlowEdge[] };
// FlowNode.data gains `home: Pos` — in a free workspace the saved (or first) position, before room is made
```
- **`roomFor`** starts with every card at its home and 220×112. For each open id in order, it grows that card to 720×460 and applies `makeRoom` with it as the grown one. `live` is a `Set`, and its insertion order is the order the terminals were opened.
- **`toFlow`** (free): a session's home is its saved position, or a first place from `childPosition`/`rootPosition` computed from homes, as today. `node.position` = `roomFor(…)`.
- **Canvas (design 7.5):**
  - `toggleLive` no longer saves anyone's position. Opening still centres the terminal at 1:1 at its shown position.
  - The effect that saves an unplaced session's first position saves its `home`.
  - A drag saves the dropped card's shown position as its home. It compares with where the drag started (`onNodeDragStart`), not with the saved position.
  - `<ReactFlow nodeDragThreshold={4}>`.

- [ ] **Step 1: Write failing tests:**
  - `layout.test.ts`:
    - `an_open_terminal_pushes_its_neighbour`: homes a (0, 0), b (252, 0), open `a` → b shown at (752, 0), a at (0, 0).
    - `room_is_undone_in_any_order` *(Review Focus 2)*: for 100 seeded sets of 2–10 non-overlapping homes with up to 3 open, removing any id from the list gives exactly what opening the rest from scratch gives. An empty list gives the homes. No card overlaps an open terminal.
    - `a_card_dropped_on_a_terminal_lands_beside_it`: a home inside an open terminal's area → shown outside it.
  - `graph.test.ts`: the existing free-placement cases, with a `WorkspaceInfo` argument. New: `position` includes room, and `data.home` doesn't.
  - `canvas.test.tsx`:
    - `cmd_click_live_makes_room_and_centres_without_saving` replaces `cmd_click_live_makes_room_saves_only_moved_and_centres_at_zoom_1`: opening shows the neighbour pushed aside, centres at zoom 1 and calls `setPosition` for no one; closing shows it home again.
    - `drag_stop_sends_rounded_position` still passes.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. `FullSize` passes its workspace to `toFlow`.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): cards make room for open terminals and come back`.

---

### Task 4: Arranged workspaces on the canvas

**Files:**
- Create: `app/ui/src/CanvasCorner.tsx`
- Modify: `app/ui/src/{graph.ts,Canvas.tsx,App.tsx,NewSessionDialog.tsx,styles.css}`
- Test: `app/ui/src/{graph.test.ts,canvas.test.tsx}`

**Interfaces:**
- Consumes: Task 1 (`WorkspaceInfo.tidy`, `created_at`, `setTidy`), Task 2 (`tidyLayout`), Task 3 (`toFlow`, `data.home`).
- Produces:
  ```ts
  // graph.ts: FlowEdge gains `drop: number | null` (tidyLayout's drop for the source; null in a free workspace)
  // NewSessionDialog.tsx: position: Pos | null   // null: created without a position (arranged workspace)
  // Canvas props gain: onTidy: (tidy: boolean) => void   // App: shows it at once, then setTidy
  // CanvasCorner.tsx
  export const LEGEND_KEY = "cthux.legend";   // localStorage; "hidden" when hidden
  export function CanvasCorner(p: { tidy: boolean; onArrange: () => void }): ReactNode;
  ```
- **`toFlow` (tidy):** `node.position` = `tidyLayout(…).at`, with live cards at 720×460 and a parent on another canvas passed as `null`.
- **Arrange** in a free workspace → `onTidy(true)`. In an arranged one it fits the tree in view, as ⌘0 does.
- **Leaving by drag:** when a drag ends more than 4 px (`nodeDragThreshold`) from where it started, on an arranged workspace:
  1. Show every card at its current position at once (`onMoved` with all of them), with the workspace free.
  2. Save all of them with `setPosition`.
  3. Then call `setTidy(ws, false)`, only once every save has succeeded. If one fails, log it and leave the flag set.
- **While arranged:** nothing else saves positions. ⌘T, double-click and a dropped connector create with `position: null`.
- **`CanvasCorner`:** bottom-left in `.canvas`, over the canvas, hidden when the workspace has no sessions.
  - The button (`aria-pressed` = tidy) reads `Arrange`, or `Arranged` in the accent colour with the title `Keeps the tree in rows until you drag a card.`
  - The legend above it has two rows: a solid line sample with `parent and child`, and a dashed one with `messages, fades after a minute`. It ends with a `hide` link. When hidden, only a `legend` link remains, which shows it again.

- [ ] **Step 1: Write failing tests:**
  - `graph.test.ts`: `tidy_workspace_uses_the_tidy_layout`: a tidy workspace with `main` and children `a`, `b`, `c` → main (252, 0), a (0, 192), b (252, 192), c (504, 192), and `drop: 24` on each edge. The same sessions in a free workspace → their saved positions and `drop: null`.
  - `canvas.test.tsx`:
    - `arrange_makes_the_workspace_tidy`: click `Arrange` → `setTidy("default", true)`, the cards sit at the tidy positions, and the button reads `Arranged` with `aria-pressed="true"`. Click again → `fitView`, and no second `setTidy`.
    - `opening_a_card_reflows_an_arranged_tree`: opening `b` moves `c` to x 1004 and `main` to x 502; closing puts them back. `setPosition` is never called.
    - `dragging_leaves_the_tidy_state`: drag `c` 200 px down → `setPosition` for every card (c at its drop point, the others at their tidy positions), and only then `setTidy("default", false)`. No other card moves on screen, also with `b` open as a terminal. The button reads `Arrange`.
    - `a_wobble_or_a_drag_back_stays_tidy` *(Review Focus 1)*: a drag start and stop at the same position, and one that ends 3 px away → no `setPosition`, no `setTidy`.
    - `new_sessions_in_an_arranged_workspace_have_no_position`: ⌘T, double-click, and a dropped connector each call `createSession` without `x`/`y`, and the new child appears at the right end of its siblings.
    - `the_legend_hides_and_comes_back`: `hide` → only the `legend` link remains; after a re-mount it's still hidden; `legend` brings it back.
    - `an_empty_canvas_has_no_arrange_button`.
    - Full-size: `the_minimap_is_tidy_too`: in an arranged workspace, the mini-map's rects follow the tidy layout.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): arrange a workspace into a tidy tree until you drag a card`.

---

### Task 5: Elbow connectors with labels

**Files:**
- Create: `app/ui/src/edgePath.ts`, `app/ui/src/edgePath.test.ts`
- Modify: `app/ui/src/{MessageEdge.tsx,Canvas.tsx,messages.ts,styles.css}`
- Test: `app/ui/src/{messages.test.ts,canvas.test.tsx}`

**Interfaces:**
- Consumes: Task 4 (`FlowEdge.drop`).
- Produces:
  ```ts
  // edgePath.ts (pure)
  export const CORNER = 6;       // corner radius
  export const ARC_DIP = 40;     // how far a same-row faint line dips below the cards
  export type EdgeShape = { path: string; label: Pos };
  /** From a parent's bottom centre to a child's top centre. `drop`: the trunk's distance below `from` (tidy), else null. */
  export function connectorPath(from: Pos, to: Pos, drop: number | null): EdgeShape;
  /** A faint line between two cards: below them when their vertical ranges overlap, else React Flow's bezier. */
  export function faintPath(a: Rect, b: Rect): EdgeShape;
  /** `14:03` for a time today (local), else `22 Dec`. */
  export function labelTime(at: number, now: number): string;
  // messages.ts: EdgeDecor gains `last: number | null` — when the pair's newest message was first seen
  // MessageEdgeData gains `drop: number | null`
  ```
- **`connectorPath`:**
  - The trunk is at `from.y + drop` when tidy, or halfway between `from.y` and `to.y` when free and `to.y > from.y + 2 × CORNER`.
  - The path goes down to the trunk, along it, and down to `to`, with corners of radius 6, or less where a piece is shorter. With `from.x == to.x` it's a straight line.
  - The label is at `(to.x, halfway between the trunk and to.y)`.
  - Otherwise (free, and the child isn't below): React Flow's `getSmoothStepPath` (bottom → top, `borderRadius: 6`), with its label point.
- **`faintPath`** for cards whose vertical ranges overlap: a curve from `a`'s bottom centre to `b`'s bottom centre that dips 40 px below the lower of the two bottoms. The label sits at its lowest point.
- **`MessageEdge`** draws the connector solid, as now, and the faint line dashed (`6 4`, opacity 0.25) at `faintPath` of its two nodes' rects (`useInternalNode`). The pulse runs along the new path. The label button reads `✉ {count} · {labelTime(last, now)}`, and its `aria-label` and click stay as they are.

- [ ] **Step 1: Write failing tests:**
  - `edgePath.test.ts`:
    - `siblings_share_one_trunk`: from (362, 112) with `drop` 24 to (110, 192) and to (614, 192) → both paths have a horizontal piece at y = 136, and the labels are at (110, 164) and (614, 164).
    - `a_child_straight_below_is_a_line`: from (110, 112) to (110, 192), drop 24 → the path has no corner, and the label is at (110, 164).
    - `short_pieces_get_smaller_corners`: a trunk 4 px above the child → no path point outside the box of `from` and `to`.
    - `free_connectors_split_halfway`: `drop: null`, from (100, 100) to (400, 300) → the trunk is at y = 200.
    - `free_connectors_find_a_way_up`: a child above its parent → the path starts at `from`, ends at `to`, and the label is a finite point.
    - `faint_lines_dip_below_a_row`: two C cards at (0, 192) and (252, 192) → the path starts at (110, 304), ends at (362, 304), and its lowest point is y = 344. Two cards in different rows → a bezier, as `getBezierPath` gives.
    - `label_time_is_a_clock_today_and_a_date_before`: 14:03 today → `14:03`; yesterday 23:59 → `22 Dec` (with now = 23 Dec).
  - `messages.test.ts`: `edgeDecor` gives `last` = the newest `at`, or `null` with no messages.
  - `canvas.test.tsx`: `connector_labels_show_count_and_time`: two messages today at 14:03 → the button reads `✉ 2 · 14:03`, and clicking it still opens the pair's history.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): elbow connectors with a shared trunk; labels with the last message's time`.

---

### Task 6: Sliding, and what stays in place

**Files:**
- Create: `app/ui/src/view.ts`, `app/ui/src/view.test.ts`
- Modify: `app/ui/src/{Canvas.tsx,SessionNode.tsx}`
- Test: `app/ui/src/canvas.test.tsx`

**Interfaces — Produces:**
```ts
// view.ts (pure)
export const SLIDE_MS = 200;
/** Positions `t` (0..1, eased out) of the way from `from` to `to`. Ids missing from `from` are at `to`. */
export function slideAt(from: ReadonlyMap<string, Pos>, to: ReadonlyMap<string, Pos>, t: number): Map<string, Pos>;
/** The viewport that keeps a point that moved from `was` to `is` at the same place on screen. */
export function keepInPlace(v: Viewport, was: Pos, is: Pos): Viewport;
/** The smallest pan that brings `r` (canvas px) into a `view` of that size with a 24 px margin; `r` larger than the view aligns its top left. */
export function panIntoView(v: Viewport, r: Rect, view: { w: number; h: number }): Viewport;
/** All of `rects` in view, 15 % padding, at most 1:1 (what fitView does). */
export function fitViewport(rects: Rect[], view: { w: number; h: number }): Viewport;
```
- **Sliding (design 7.4).** Whenever shown positions change without a drag, nodes move from where they are now to their new places over 200 ms. Positions are interpolated per animation frame, so the connectors follow. A dragged card is never slid. With `prefers-reduced-motion: reduce` (or no `matchMedia`), it jumps.
- **What stays in place.** In the same frames, the view pans with `keepInPlace` so that one card holds its place on screen:
  1. a card just closed;
  2. else the parent of a card that has just appeared;
  3. else the selected card, if it is live;
  4. else, when arranged, the first root.

  A dragged card never counts. A pan or zoom by the user during a slide stops the view from following.
- **Exceptions:**
  - Arrange slides the cards and moves the view to `fitViewport` of their new places, over the same 200 ms.
  - A card just opened is centred at 1:1, as today.
  - A card this window created is brought into view with `panIntoView` once it's on the canvas.
- **`SessionNode`** is memoized on its data, not its position, so live terminals don't re-render during a slide.

- [ ] **Step 1: Write failing tests:**
  - `view.test.ts`:
    - `slide_starts_and_ends_exactly`: t 0 → `from`, t 1 → `to`; t 0.5 is past halfway (eased out).
    - `keep_in_place`: at zoom 0.5, a point moving (0, 0) → (100, 40) pans the view by (−50, −20).
    - `pan_into_view_moves_as_little_as_needed`: a card already inside → the same viewport; one 100 px past the right edge at zoom 1 → x −124; a 720×460 one in a 600×400 view → its top left at (24, 24).
    - `fit_never_zooms_past_1`.
  - `canvas.test.tsx`, with reduced motion so that each step is immediate:
    - `your_terminal_stays_put_when_a_session_ends` *(Review Focus 3)*. An arranged `main` with children `a` (live and selected), `b` and `c`. End `b` → `a`'s position on screen (its position × zoom + viewport offset) is the same before and after.
    - `the_closed_card_stays_put`: the same check for a card you close.
    - `a_new_card_comes_into_view`: create a child under a parent at the right edge → the new card's rect is inside the view.
    - `arrange_fits_the_tree`: the viewport after Arrange equals `fitViewport` of the tidy rects.
  - `canvas.test.tsx`, with fake timers and motion on: `cards_slide_over_200_ms`: 100 ms after opening `b`, `c` is strictly between its old and new x; after 200 ms it's at its new x. `attach` was called once for the open terminal.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): cards slide to their places; your terminal keeps its place on screen`.

---

### Task 7: Whole-branch review, handover build, checklist

**Files:**
- Create: `docs/spike/tidy-checklist.md`
- Modify: `docs/superpowers/backlog.md`

- [ ] **Step 1: Whole-branch review.** A fresh reviewer reads the design, this plan and `git diff main...HEAD`, then reports findings. Fix them, then run `scripts/check.sh` → pass.
- [ ] **Step 2: Build:** `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`. Don't install it.
- [ ] **Step 3: Hermetic smoke check** of the bundle's own `Contents/MacOS/rlyehd`, with `CTHUX_HOME=/tmp/cx…` and no window. Check:
  - `version` reports proto 5;
  - `set_tidy` answers `Ok`, `list_workspaces` shows it, and it survives an rlyehd restart;
  - a created session has `created_at`;
  - a Plan-4-shaped `store.json` loads.

  Stop only the pids you started, and remove the temp home.
- [ ] **Step 4: `tidy-checklist.md`**, for the user, in the style of `restart-checklist.md`. It covers:
  - **What to try:**
    - Arrange with a main session and several children: aligned rows, your order kept, and elbows that share a trunk;
    - opening and closing cards while arranged, and while free (neighbours come back);
    - dragging a card out of the tree: nothing else moves, and the button reads Arrange again;
    - a new child, and a ⌘T root, while arranged;
    - typing in a terminal while another session ends;
    - the labels with a time, the faint dashed line between siblings, and hiding the legend;
    - full-size's mini-map;
    - a Mac restart with an arranged workspace.
  - **Known limits:** wide rows don't wrap; dragging leaves the arranged state rather than reordering; a gap stays when you leave with a terminal open.
  - **"Updating the build,"** as in `restart-checklist.md`: quit the app, `launchctl bootout gui/$UID/org.idesignz.cthux.rlyehd`, `rm -rf`, `ditto`, `open`.
- [ ] **Step 5: `backlog.md`:** remove "Structured layout" and the "Order in the store" item. Add what the reviews deferred.
- [ ] **Step 6: Commit** `chore: tidy layout handover build and checklist; backlog after plan 5`.
- [ ] **Step 7: STOP** and hand over to the user: the bundle path and `docs/spike/tidy-checklist.md`. Ask before installing; installing quits the running cthux.

---

## Later plans

- **Workspace management:** move sessions between workspaces; rename and delete workspaces.
- **Clicking a choice Claude offers** (unconfirmed bug, see the backlog).
- **Verify with a real restart:** the actual shutdown order (from Plan 4).
