# cthux Plan 2: Canvas, Nodes & Workspaces

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace Plan 1's two-pane test layout with the real cthux UI. That means:
- workspaces in a sidebar on the left;
- a pan/zoom canvas of session nodes on the right;
- nodes are cards by default, can open live in place, and ⌘↩ takes one full-size;
- dragging an edge out of a node creates a named child session;
- "needs you" stands out everywhere;
- positions and the session tree persist in `rlyehd`.

**Architecture:** The session tree lives in `rlyehd`, so it survives app restarts and is ready for Plan 4's reboot restore:
- workspaces;
- each session's workspace, parent, canvas position and "done" mark;
- Claude's current folder and a one-line activity.

The control protocol grows **additively** (new requests, fields with defaults, and events). The app renders that model with `@xyflow/react`:
- Only live and full-size nodes attach to holders.
- Cards are pure data, so 20+ sessions stay cheap.
- The holder is not touched (apart from one test).

**Tech Stack:** as in Plan 1, plus `@xyflow/react` 13.1.0, `tauri-plugin-dialog` / `@tauri-apps/plugin-dialog` 2.9.0 (folder picker), `tauri-plugin-notification` / `@tauri-apps/plugin-notification` 2.8.1.

**Spec:** `docs/superpowers/specs/2026-12-16-cthux-v1-design.md`: §7.1–7.4 and §7.6, plus the §10 folder-picker request. Plan 1, `docs/superpowers/plans/2026-12-16-cthux-plan-1-foundation.md`, describes the existing code.

**Scope.**
- **In:**
  - workspaces;
  - canvas, cards, live-in-place, full-size with mini-map, ⌘0;
  - drag-edge → dialog with agent picker, inherited folder, folder picker and Tab completion;
  - ⌘T and double-click roots;
  - ⌘1–⌘9 workspaces;
  - the manual "done" mark;
  - "needs you" badges and a macOS notification;
  - children reattaching to their grandparent;
  - detecting the folder-trust prompt;
  - the Claude activity line.
- **Not in (Plan 3):** messages on edges, the `claude` wrapper for typing it by hand.
- **Not in (Plan 4):** reboot restore and launchd.

## Global Constraints

- macOS only. Claude Code ≥ 2.1.224.
- **Every app shortcut uses ⌘. No bare-key app shortcuts. Esc always goes to the terminal. ⌥ types characters (German layout `@ [ ] { } | ~`).**
- **Protocol stability:**
  - The holder wire protocol v1 stays frozen and the holder binary is not changed in this plan.
  - The control protocol only grows: new requests, responses and events, and new fields with `#[serde(default)]`.
  - A Plan-1 `store.json` and running Plan-1 holders must load with no loss.
- Session names: `^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$`, unique across all sessions. Names reach a shell only via env/argv.
- Claude-specific code lives only in `crates/rlyehd/src/agent/claude.rs` and the files it generates. The app never special-cases Claude beyond the agent label.
- Never edit the user's Claude config.
- Palette: `#0f3b3a`, accent `#39ff9f`, text `#ece6d6`, needs-you amber `#ffb347` with a glow. UI copy uses plain words (session, workspace, needs you).
- **The user lives in cthux while this is built.** Every executor follows these rules:
  - Never write under `target/release/`. Build bundles with `CARGO_TARGET_DIR=<repo>/target-handover`.
  - Never kill processes by name; only kill pids you started.
  - Never touch `~/.local/state/cthux`; use a short temp `CTHUX_HOME` (`/tmp/cx…`).
  - Don't steal focus: use `open -g -n --env CTHUX_HOME=…` for any bundle launch.
  - Replace `~/Applications/cthux.app` only when it isn't running (`rm -rf`, then `ditto`).
- Sizes: card **220×92**, live node **720×460**, layout gap **32**. Startup deadline for the trust prompt: **5 s**. Activity line: first line, trimmed, **≤ 120 chars**.

## Review Focus

1. **Upgrade from Plan 1.** A Plan-1 `store.json` plus live Plan-1 holders (the user's real sessions), started by a Plan-2 `rlyehd`:
   - every session appears in the default workspace "Home" as a root;
   - nothing is dropped, and nothing is rewritten in a way a Plan-1 `rlyehd` couldn't read back.

   Test: Task 2 `plan1_store_and_holders_migrate_to_home`.
2. **The parent exits while the child's name dialog is open.** Create must still succeed and the child becomes a root, rather than failing or attaching to a ghost. Test: Task 2 `create_with_vanished_parent_makes_a_root`.
3. **Mouse and keys inside a live terminal on the canvas.**
   - Dragging selects text and doesn't move the node.
   - The wheel scrolls the terminal and doesn't pan.
   - Keys go to the terminal.

   Test: Task 6 `live_node_marks_terminal_nodrag_nowheel_nopan` (component test).
4. **20+ sessions on the canvas.** Cards must not attach to holders; only live and full-size nodes do. Test: Task 6 `cards_never_attach`.
5. **Odd paths in folder completion:** `~`, spaces, non-existent paths, a permission-denied dir, a symlink loop, a file instead of a dir. Each must give a sane result, never a crash. Test: Task 4 `complete_dir_edge_cases`.

---

## File Structure

```
crates/cthux-proto/src/control.rs        + Pos, WorkspaceInfo, new requests/responses/events, new SessionInfo fields
crates/rlyehd/src/store.rs               + workspaces, new session fields (serde defaults)
crates/rlyehd/src/workspaces.rs          NEW: workspace rules (validate, default "Home")
crates/rlyehd/src/registry.rs            tree ops: create placement, set_position, set_done, reparent, hook cwd/activity, startup deadline
crates/rlyehd/src/api.rs                 route the new requests
crates/rlyehd/src/agent/mod.rs           HookOutcome.cwd / .activity, AgentAdapter::startup_deadline
crates/rlyehd/src/agent/claude.rs        CwdChanged, activity lines, SessionStart source rule, 5 s deadline
app/src-tauri/src/lib.rs                 new commands, plugins, capabilities
app/src-tauri/src/path_complete.rs       NEW: complete_dir()
app/src-tauri/src/rlyeh_client.rs        Shutdown answer timeout (parked from Plan 1)
app/ui/src/protocol.ts                   TS mirror
app/ui/src/graph.ts                      NEW: sessions → flow nodes/edges
app/ui/src/layout.ts                     NEW: sizes, makeRoom, childPosition, rootPosition
app/ui/src/workspaces.ts                 NEW: workspace reducer, counts
app/ui/src/completion.ts                 NEW: Tab-completion state
app/ui/src/notify.ts                     NEW: shouldNotify
app/ui/src/keymap.ts                     new actions (replaces pane actions)
app/ui/src/Canvas.tsx                    NEW: ReactFlow canvas
app/ui/src/SessionNode.tsx               NEW: card / live node
app/ui/src/FullSize.tsx                  NEW: full-size terminal + mini-map
app/ui/src/WorkspaceSidebar.tsx          NEW (replaces Sidebar.tsx)
app/ui/src/WorkspaceDialog.tsx           NEW
app/ui/src/FolderField.tsx               NEW: path input + picker + Tab completion
app/ui/src/NewSessionDialog.tsx          parent, agent default, FolderField
app/ui/src/App.tsx                       rewired; panes.ts + Sidebar.tsx removed
docs/spike/canvas-checklist.md           Task 8
```

---

### Task 1: Protocol and store model

**Files:**
- Modify: `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/store.rs`, `app/ui/src/protocol.ts`
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/src/store.rs` (unit), `app/ui/src/protocol.test.ts` (new, type-level and JSON shape)

**Interfaces — Produces:**
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pos { pub x: i32, pub y: i32 }            // canvas px, rounded

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo { pub id: String, pub name: String, pub folder: PathBuf }

pub const DEFAULT_WORKSPACE_ID: &str = "default";

// SessionInfo gains (all #[serde(default)]):
pub workspace: Option<String>, pub parent: Option<String>, pub position: Option<Pos>,
pub done: bool, pub agent_cwd: Option<PathBuf>, pub activity: Option<String>,

// Request gains:
//   Create { name, agent, cwd, #[serde(default)] workspace: Option<String>,
//            #[serde(default)] parent: Option<String>, #[serde(default)] position: Option<Pos> }
//   ListWorkspaces,
//   CreateWorkspace { name: String, folder: PathBuf },
//   SetPosition { id: String, position: Pos },
//   SetDone { id: String, done: bool },
// Response gains: Workspaces { workspaces: Vec<WorkspaceInfo> }, WorkspaceCreated { workspace: WorkspaceInfo }
// Event gains:    WorkspaceAdded { workspace: WorkspaceInfo }, SessionUpdated { session: SessionInfo }
// CONTROL_PROTO_VERSION = 2
```
- `StoredSession` gains `workspace`, `parent`, `position`, `done`, `agent_cwd` and `activity`, all `#[serde(default)]`.
- `Store` gains `#[serde(default)] workspaces: Vec<WorkspaceInfo>`.
- `protocol.ts` mirrors all of it with the same snake_case names.

- [ ] **Step 1: Write failing tests**
  - `plan1_session_json_still_parses`: the exact Plan-1 `SessionInfo` JSON gives `workspace: None`, `done: false` and so on.
  - `plan1_create_request_still_parses`: `{"op":"create","name":"s1","agent":"shell","cwd":"/tmp"}` parses with all three new fields `None`.
  - `new_shapes`:
    - `Request::SetPosition{id:"ab12cd34",position:Pos{x:10,y:-4}}` → `{"op":"set_position","id":"ab12cd34","position":{"x":10,"y":-4}}`
    - `Event::SessionUpdated{…}` → `"type":"session_updated"`
    - `Response::Workspaces` → `"type":"workspaces"`
  - `store_plan1_file_loads`: a Plan-1 `store.json` (no `workspaces`, no new fields) loads, and saves back with the new fields.
  - `protocol.test.ts`: a fixture of each new JSON shape type-checks and round-trips through `JSON.parse`. Assert `session_updated` and `workspace_added` type tags and `done` defaulting in the TS-side normalizer `normalizeSession` (fills `done: false` and missing optionals with `null`).
- [ ] **Step 2:** `cargo test -p cthux-proto -p rlyehd` and `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. Leave `HolderMeta` unchanged.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(proto): workspaces, session tree fields, additive control v2`.

---

### Task 2: rlyehd: workspaces, tree operations, migration

**Files:**
- Create: `crates/rlyehd/src/workspaces.rs`
- Modify: `crates/rlyehd/src/{registry.rs,api.rs,main.rs,agent/mod.rs}`, `crates/cthux-holder/tests/holder.rs` (parked: strengthen the wrap guard to `!contains(&replay, b"h1\r\n2\r\n")`)
- Test: `crates/rlyehd/tests/service.rs` (new cases), `crates/rlyehd/src/workspaces.rs` (unit)

**Interfaces:**
- Consumes: the Task 1 types.
- Produces:
  ```rust
  // workspaces.rs
  pub fn validate_workspace_name(name: &str) -> Result<String, String>;   // trimmed, 1..=40 chars, any Unicode, no control chars
  pub fn default_workspace(home: &Path) -> WorkspaceInfo;                 // id "default", name "Home", folder = home
  // agent/mod.rs
  pub struct HookOutcome { pub state: Option<SessionState>, pub agent_session_id: Option<String>,
                           pub cwd: Option<PathBuf>, pub activity: Option<String> }
  trait AgentAdapter { …; fn startup_deadline(&self) -> Option<(Duration, SessionState)> { None } }
  ```
- Produces, behaviour:
  - **Startup:** load the store, ensure the default workspace exists, and assign every session whose `workspace` is `None` or unknown to `"default"` (persist the change). Discovery keeps all Plan-1 sessions and merges the new fields from the store by id.
  - **`ListWorkspaces`** → `Workspaces` in creation order (default first).
  - **`CreateWorkspace`:**
    - invalid name → `name_invalid`;
    - case-insensitive duplicate → `name_taken`;
    - folder not a dir → `cwd_missing`;
    - otherwise a new 8-hex id, persist, broadcast `WorkspaceAdded`, respond `WorkspaceCreated`.
  - **`Create`:**
    - If `parent` is given and live, the child's `workspace` is the parent's (any given workspace is ignored).
    - If `parent` is given but not live, create a root (`parent: None`) in the given workspace, or "default".
    - An unknown `workspace` → `bad_request`.
    - `position` is stored as given.
  - **`SetPosition` / `SetDone`:** update, persist, broadcast `SessionUpdated`. An unknown id → `bad_request`.
  - **Removal:** each child of the removed session gets `parent := removed.parent`. Broadcast `SessionUpdated` for each child **before** `SessionRemoved`, and persist once.
  - **Hooks:** if `HookOutcome.cwd` or `.activity` differs from the stored value, update it and broadcast `SessionUpdated` (state changes still emit `StateChanged`).
  - **Startup deadline:** after `add`, if `adapter.startup_deadline()` is `Some((d, s))`, spawn a timer. When it fires, if the session's state is still `Unknown`, set it to `s` and broadcast `StateChanged`.

- [ ] **Step 1: Write failing tests** (hermetic, as in Plan 1: `/tmp/cxt-…`, `CTHUX_SHELL=/bin/zsh`, empty `ZDOTDIR`):
  - `plan1_store_and_holders_migrate_to_home` *(Review Focus 1)*:
    1. Start a Plan-2 rlyehd, create shells `a` and `b`, kill rlyehd.
    2. Overwrite `store.json` with the Plan-1 shape (only `sessions`, without the new fields).
    3. Restart. `ListWorkspaces` → `[Home]`; `List` → `a` and `b` with `workspace:"default"` and `parent:null`, both still attachable.
  - `create_workspace_rules`: `""` → `name_invalid`; `"Shop"` twice (second as `"shop"`) → `name_taken`; folder `/nope` → `cwd_missing`; valid → the subscriber sees `workspace_added`.
  - `child_inherits_parent_workspace`: create `p` in workspace W, then `Create{parent:p, workspace:"default"}` → the child has `workspace:W` and `parent:p`.
  - `create_with_vanished_parent_makes_a_root` *(Review Focus 2)*: `Create{parent:"deadbeef"}` → succeeds with `parent:null`.
  - `set_position_and_done_broadcast_and_persist`: both produce `session_updated`, and both survive an rlyehd restart.
  - `exit_reparents_children_to_grandparent`:
    1. Build the tree `g → p → c1, c2` and exit `p`.
    2. The subscriber sees two `session_updated` events (`parent:g`) before `session_removed{p}`.
    3. Exit `g`: `c1` and `c2` become roots.
  - The startup-deadline timer and the cwd/activity plumbing have no adapter that uses them until Task 3, so their end-to-end tests live there. Here, keep them compiling with the trait default `None` and empty outcomes.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): workspaces, session tree, reparenting, startup deadline`.

---

### Task 3: Claude adapter: folder, activity, start-up rules

Take the field names from `docs/spike/claude-facts.md` and the fixtures (`CwdChanged.json` has `old_cwd` and `new_cwd`; `SessionStart` has `source`; `Stop` has `last_assistant_message`; `PostToolUse` and `PermissionRequest` have `tool_name` and `tool_input`).

**Files:**
- Modify: `crates/rlyehd/src/agent/claude.rs`
- Test: `crates/rlyehd/tests/claude.rs`

**Interfaces — Produces:**
- `HOOK_EVENTS` adds `"CwdChanged"` (9 events).
- `on_hook` additions:

  | Event | `cwd` | `activity` | State change |
  |---|---|---|---|
  | CwdChanged | `new_cwd` | – | – |
  | SessionStart, `source` ∈ {startup, resume} | – | – | → Idle **from any state** (a fresh start can't be mid-turn; this also clears the trust-prompt NeedsYou) |
  | SessionStart, other sources | – | – | unchanged rule (Idle only when at rest) |
  | PostToolUse | – | `"<tool_name> <short target>"` | (as before) |
  | PermissionRequest | – | `"wants to use <tool_name>"` | (as before) |
  | Stop | – | first line of `last_assistant_message` | (as before) |

  Short target: `file_path`, `command` or `pattern` from `tool_input`, whichever exists first, shortened.

- Activity is trimmed to its first line and ≤ 120 chars (ending in `…` when cut).
- `startup_deadline()` → `Some((5 s, NeedsYou))`. `CTHUX_STARTUP_DEADLINE_MS` overrides it, for tests only.

- [ ] **Step 1: Write failing tests:**
  - `cwd_changed_reports_new_cwd` (fixture).
  - `session_start_startup_clears_needs_you`: current NeedsYou + `SessionStart{source:"startup"}` → Idle. `source:"compact"` mid-turn → unchanged (the existing test keeps passing).
  - `activity_lines`:
    - PostToolUse on the Edit fixture → starts with `"Edit "`.
    - PermissionRequest → `"wants to use Write"` (or whatever tool the fixture has).
    - Stop with a 300-char, three-line message → one line of ≤ 120 chars ending in `…`.
  - `settings_file_has_nine_events`.
  - `claude_startup_deadline_is_5s`.
  - `startup_deadline_moves_unknown_to_needs_you` (end-to-end through rlyehd, with a stub `claude` on PATH that never fires hooks and `CTHUX_STARTUP_DEADLINE_MS=200`, a test-only override) → `state_changed{needs_you}`. With a `SessionStart{source:"startup"}` Hook sent before the deadline → it stays `idle` and no `needs_you` arrives.
  - `hook_cwd_and_activity_emit_session_updated` (end-to-end): a `CwdChanged` fixture Hook → `session_updated` with `agent_cwd` set. The same payload again → no new event. A `Stop` fixture → `session_updated` with `activity`.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(claude): cwd tracking, activity line, trust-prompt detection`.

---

### Task 4: App backend: commands, folder completion, plugins

**Files:**
- Create: `app/src-tauri/src/path_complete.rs`
- Modify: `app/src-tauri/src/lib.rs`, `app/src-tauri/Cargo.toml`, `app/src-tauri/capabilities/*.json`, `app/src-tauri/src/rlyeh_client.rs`, `app/package.json`, `app/ui/src/bridge.ts`
- Test: `app/src-tauri/src/path_complete.rs` (unit), `app/src-tauri/tests/app.rs`

**Interfaces — Produces:**
```rust
// path_complete.rs
pub struct PathCompletion { pub completions: Vec<String>, pub common_prefix: String }  // Serialize
pub fn complete_dir(input: &str, base: &Path, home: &Path) -> PathCompletion;
```
- **Behaviour of `complete_dir`:**
  - `~` and `~/…` expand against `home`, and results keep the `~/` spelling.
  - A relative input resolves against `base`.
  - Only directories are listed, with a trailing `/`, sorted case-insensitively, at most **50**.
  - Hidden dirs appear only when the typed last segment starts with `.`.
  - `common_prefix` is the longest common prefix of the completions, or the input when there are none.
  - Unreadable or non-existent paths give empty completions; it never panics.
- **Tauri commands (added):** `list_workspaces()`, `create_workspace(name, folder)`, `set_position(id, x, y)`, `set_done(id, done)`, `complete_path(input, base)`. `create_session` gains optional `workspace`, `parent`, `x`, `y`.
- **Errors:** they map to the existing `CreateError{code,message,suggestion}`.
- **Plugins:** `tauri-plugin-dialog` and `tauri-plugin-notification` registered. Capabilities get exactly `dialog:allow-open` and `notification:default`, and nothing broader.
- **`bridge.ts` additions:**
  - the wrappers for the new commands, plus a `PathCompletion` TS type mirroring the Rust struct (`completions: string[]`, `common_prefix: string`);
  - `pickFolder(defaultPath): Promise<string | null>` via `@tauri-apps/plugin-dialog` `open({directory: true, defaultPath})`;
  - `notify(title, body)` via `@tauri-apps/plugin-notification`, asking for permission once.
- **Parked from Plan 1:** `rlyeh_client.rs`: wrap the `Shutdown` send/read in `VERSION_TIMEOUT`.

- [ ] **Step 1: Write failing tests:**
  - `complete_dir_basic`: in a temp tree `a/`, `ab/`, `b.txt`, `.hid/`:
    - `"a"` → `["a/","ab/"]`, prefix `"a"`;
    - `"ab"` → `["ab/"]`, prefix `"ab/"`;
    - `"."` → includes `".hid/"`.
  - `complete_dir_edge_cases` *(Review Focus 5)*:
    - `"~"` / `"~/"` with a temp `home` → `~/`-prefixed entries;
    - a path with spaces → completes;
    - `"/nope/x"` → empty;
    - a chmod-000 dir → empty, no panic;
    - a symlink loop `l -> l` → not listed as a dir, no hang;
    - `"b.txt"` → empty;
    - 60 dirs → 50 results.
  - `app.rs`: `create_workspace` then `create_session` with a parent, against a real rlyehd (temp home) → the returned session has `workspace` and `parent` set; `set_position` round-trips.
- [ ] **Step 2:** `cargo test -p cthux-app` → FAIL.
- [ ] **Step 3:** Implement. Add the plugin crates and npm packages at the versions in the Tech Stack.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): workspace/tree commands, folder completion, dialog + notification plugins`.

---

### Task 5: UI model: graph, layout, workspaces, keys, completion, notify (pure modules)

**Files:**
- Create: `app/ui/src/{graph,layout,workspaces,completion,notify}.ts` with `*.test.ts`
- Modify: `app/ui/src/keymap.ts`, `app/ui/src/keymap.test.ts`, `app/ui/src/sessions.ts` (handle `session_updated`)

**Interfaces — Produces:**
```ts
// layout.ts
export const CARD = { w: 220, h: 92 }, LIVE = { w: 720, h: 460 }, GAP = 32;
export type Rect = { id: string; x: number; y: number; w: number; h: number };
export function makeRoom(rects: Rect[], grownId: string): Map<string, { x: number; y: number }>;
  // pushes rects overlapping the grown rect, deterministically, by the smaller of right/down shift
  // + GAP, repeating until nothing overlaps; returns only the moved ids
export function childPosition(parent: Rect, siblings: Rect[]): { x: number; y: number }; // below parent, right of last sibling
export function rootPosition(center: { x: number; y: number }, rects: Rect[]): { x: number; y: number }; // nearest free CARD slot to center
// graph.ts
export type FlowNode = { id: string; type: "session"; position: { x: number; y: number };
                         data: { session: SessionInfo; live: boolean; selected: boolean }; width: number; height: number };
export type FlowEdge = { id: string; source: string; target: string };
export function toFlow(sessions: SessionInfo[], workspace: string, live: ReadonlySet<string>, selected: string | null)
  : { nodes: FlowNode[]; edges: FlowEdge[] };   // sessions without position get childPosition/rootPosition placement
// workspaces.ts
export function reduceWorkspaces(ws: WorkspaceInfo[], ev: Event): WorkspaceInfo[];
export function counts(sessions: SessionInfo[], workspace: string): { sessions: number; needsYou: number };
// completion.ts
export function onTab(value: string, result: PathCompletion): { value: string; candidates: string[] };
// notify.ts
export function shouldNotify(prev: SessionState | undefined, next: SessionState, appFocused: boolean): boolean; // only → needs_you, only unfocused
// keymap.ts: AppAction becomes
//   "new-session" | "toggle-fullsize" | "fit-view" | "copy" | "paste" | `workspace-${1|2|3|4|5|6|7|8|9}`
//   ⌘T new-session · ⌘↩ toggle-fullsize · ⌘0 fit-view · ⌘1…⌘9 workspace-N · ⌘C/⌘V as before; the pane actions are removed
```

- [ ] **Step 1: Write failing tests:**
  - `layout.test.ts`:
    - Growing A (220×92 → 720×460) next to B at `x = A.x + 252` moves B right to `A.x + 720 + 32`.
    - A chain A → B → C pushes both.
    - Non-overlapping rects don't move.
    - The result is deterministic across input order.
    - `rootPosition` avoids an occupied center.
  - `graph.test.ts`:
    - Only the workspace's sessions are included.
    - Edges come from `parent`, and an edge to a parent in another workspace or a missing parent is dropped.
    - Live nodes get `LIVE` size.
    - A session with no position is placed and never at (0,0) on top of another node.
  - `workspaces.test.ts`: `workspace_added` appends without duplicates; `counts` counts `needs_you`.
  - `completion.test.ts`:
    - One candidate → the value becomes that candidate.
    - Several → the value becomes the common prefix, and the candidates are listed.
    - None → unchanged.
  - `notify.test.ts`:
    - idle → needs_you while unfocused → true;
    - needs_you → needs_you → false;
    - focused → false.
  - `keymap.test.ts`:
    - ⌘↩ → toggle-fullsize; ⌘0 → fit-view; ⌘3 → workspace-3.
    - ⌘1 is no longer focus-pane.
    - Shift+Enter, Esc and ⌥L still go to the terminal, as before.
  - `sessions.test.ts`: `session_updated` replaces that session.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(ui): canvas model, layout, keys, completion, notify`.

---

### Task 6: Canvas, nodes, creating sessions, workspaces sidebar

**Files:**
- Create: `app/ui/src/{Canvas,SessionNode,WorkspaceSidebar,WorkspaceDialog,FolderField}.tsx`; `app/ui/src/canvas.test.tsx` (component tests with `@testing-library/react` + jsdom; add as dev deps)
- Modify: `app/ui/src/App.tsx`, `app/ui/src/NewSessionDialog.tsx`, `app/ui/src/styles.css`
- Delete: `app/ui/src/panes.ts`, `panes.test.ts`, `Sidebar.tsx`

**Interfaces — Produces (behaviour):**
- **Layout:**
  - Left: `WorkspaceSidebar` lists the workspaces in order, each with its name, session count and an amber needs-you badge (hidden at 0), plus "+ workspace". Clicking selects one, and so do ⌘1–⌘9.
  - Right: the `Canvas` for the selected workspace.
  - The selected workspace persists in `localStorage['cthux.workspace']`.
- **Canvas** (`@xyflow/react`):
  - Node type `session` → `SessionNode`.
  - Edges are bezier curves, stroke `#39ff9f` at 50%, 1.5 px.
  - Pan with two-finger scroll; zoom by pinch.
  - `zoomOnDoubleClick` is off. A double-click on the empty pane opens the new-session dialog at that point.
  - Each source handle sits at the bottom centre of its node.
- **Card:**
  - Shows the name, the agent label, a state dot (green working, amber needs-you with glow, dim idle), the `activity` line (ellipsis), and a ✓ toggle (`set_done`; done cards are dimmed with a ✓ badge).
  - A click selects it. **⌘-click** toggles live, and the live set persists per workspace in `localStorage['cthux.live.<ws>']`.
  - Opening live applies `makeRoom` (moved positions are sent with `set_position`) and then centres the node at zoom 1.0 (`setCenter`), so its text is crisp.
- **Live node:**
  - A header bar is the drag handle: name, state, ✓ and ⌘-click to close.
  - The body is the existing `TerminalView`, with class `nodrag nowheel nopan`.
  - Cards never mount a `TerminalView`.
- **Drag to create:**
  - `onConnectEnd` on empty pane → `NewSessionDialog` with `parent`, the drop position (flow coordinates), the agent default = the parent's agent, and the folder default = `parent.agent_cwd ?? parent.cwd`.
  - Dropping on a node does nothing, since edges are parent → child only.
  - **Cancel** creates nothing.
  - **Create** calls `create_session` with workspace, parent and position.
  - `name_taken` shows the suggestion as a one-click fill.
- **⌘T:** the dialog with no parent, positioned at `rootPosition(viewport centre)`, folder default = the workspace folder, agent default = Claude.
- **Dragging nodes:** on drag stop → `set_position`, rounded, for each moved node. No calls during the drag.
- **FolderField** (used in both dialogs):
  - a text input;
  - **Tab** → `complete_path(value, base)` → `onTab`, with candidates shown below (max 8 visible); Tab doesn't leave the field while candidates exist;
  - a "Choose…" button → `pickFolder`.
- **WorkspaceDialog:** name + FolderField → `create_workspace`.
- **Removal:** when a session disappears, its node goes with it, and its children's edges follow the `session_updated` events.

- [ ] **Step 1: Write failing component tests** (`canvas.test.tsx`; mock `bridge.ts`):
  - `cards_never_attach` *(Review Focus 4)*: render 25 sessions, none live → `attach` is never called. Then mark 1 live → exactly 1 call.
  - `live_node_marks_terminal_nodrag_nowheel_nopan` *(Review Focus 3)*: the live node's terminal container has all three classes, and the header doesn't.
  - `connect_end_on_pane_opens_dialog_with_parent_defaults`: simulate `onConnectEnd` from a Claude parent with `agent_cwd:"/w/x"` → the dialog shows "New session from <parent>", agent Claude, folder `/w/x`. Cancel → `createSession` is not called.
  - `drag_stop_sends_rounded_position`: one `setPosition` call with integers.
  - `sidebar_badges_and_cmd_digits`: two workspaces, one session needs you in the second → its badge shows 1; ⌘2 selects it.
  - `tab_completes_in_folder_field`: mock `complete_path` → a single candidate fills the field; Tab keeps focus.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. Remove the two-pane UI.
- [ ] **Step 4:** `scripts/check.sh` → pass. Do a dev smoke run under the safety rules (temp `CTHUX_HOME`; `tauri dev` window in the background; no focus stealing; screenshots of the cthux window only, otherwise none):
  - create a workspace;
  - ⌘T a Claude root;
  - drag out two shell children;
  - ⌘-click one live and type in it;
  - drag a node and restart the app → the position is kept.
- [ ] **Step 5: Commit** `feat(app): canvas with cards, live nodes, drag-to-create, workspaces`.

---

### Task 7: Full-size, mini-map, fit view, notifications

**Files:**
- Create: `app/ui/src/FullSize.tsx`, `app/ui/src/minimap.ts` + test
- Modify: `app/ui/src/App.tsx`, `app/ui/src/Canvas.tsx`, `app/ui/src/styles.css`

**Interfaces — Produces:**
```ts
// minimap.ts
export function minimapRects(nodes: FlowNode[], box: { w: number; h: number }): { id: string; x: number; y: number; w: number; h: number; state: SessionState }[];
  // scales the node bounding box into box (160×100) preserving aspect ratio
```
- **⌘↩** toggles full-size for the selected node, or the focused live node if none is selected:
  - The canvas is **unmounted** while full-size is shown, so live nodes detach and each session has exactly one client.
  - The full-size `TerminalView` fills the canvas area.
  - A 160×100 mini-map sits in the bottom-right corner, with state colours and the current node outlined. Clicking a mini-map node switches the full-size session.
  - A header line shows `workspace › parent › name`, the state and "⌘↩ back to canvas".
- **⌘0:** `fitView({ padding: 0.15 })` on the canvas; a no-op in full-size.
- **Notifications:** on every `state_changed`, if `shouldNotify(prev, next, document.hasFocus())`, call `notify("<name> needs you", activity ?? "Waiting for your answer")`.

- [ ] **Step 1: Write failing tests:**
  - `minimap.test.ts`: the aspect ratio is preserved; a single node is centred; an empty list gives `[]`.
  - `canvas.test.tsx`:
    - `fullsize_unmounts_canvas_single_client`: ⌘↩ on a live node → `attach` calls are exactly 1 active. ⌘↩ again → the canvas returns.
    - `minimap_click_switches_session`.
    - `needs_you_while_unfocused_notifies_once`.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): full-size view with mini-map, fit view, needs-you notifications`.

---

### Task 8: Handover build and canvas checklist

**Files:**
- Create: `docs/spike/canvas-checklist.md`

- [ ] **Step 1:** Build with `CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`. Install to `~/Applications/cthux.app`, but only if it isn't running (`rm -rf`, then `ditto`). If it is running, keep the bundle in `target-handover` and say so.
- [ ] **Step 2: Hermetic smoke check** of the bundle (`open -g -n --env CTHUX_HOME=/tmp/cx…`):
  - `version` reports proto 2;
  - creating workspace, root and child through the control socket works;
  - a Plan-1-shaped store migrates;
  - clean up the pids you started.
- [ ] **Step 3:** Write `canvas-checklist.md`, a list for the user to try:
  - workspaces and ⌘1–9;
  - ⌘T, double-click, drag-to-create with folder Tab completion and the picker;
  - ⌘-click live and typing in it; neighbours make room; zoom to 100% on open;
  - drag positions surviving a restart;
  - ⌘↩ full-size + mini-map; ⌘0;
  - the done mark;
  - needs-you badge + notification;
  - the trust prompt in a new folder showing "needs you";
  - an exiting parent → children reattach;
  - the user's existing sessions appear under "Home".

  It also lists the known gaps (Plan 3: messages on edges, the `claude` wrapper; Plan 4: reboot restore) and the "Updating the build" steps from Plan 1's sign-off doc.
- [ ] **Step 4:** **Commit** `chore: canvas handover build and checklist`.
- [ ] **Step 5: STOP:** hand over to the user. The paths are `~/Applications/cthux.app` and `docs/spike/canvas-checklist.md`. Collect their feedback before Plan 3.

---

## Later plans

- **Plan 3: Messages & typed-by-hand Claude.**
  - `PreToolUse(SendMessage)` and receiver `UserPromptSubmit` capture;
  - messages on edges: per-edge history, animation, and faint lines for pairs with no edge;
  - a "latest report" on cards;
  - the `claude` wrapper via ZDOTDIR shell integration.
- **Plan 4: Restart restore.**
  - a launchd agent;
  - after a reboot: the canvas comes back, shells reopen in their folder with scrollback, and Claude resumes via `--resume`;
  - fsync in the store;
  - pruning old `cthux-holder-<hash>` copies.
