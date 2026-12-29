# cthux Plan 4: Restart Restore

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** After a Mac restart, cthux comes back as it was. That means:
- a launchd agent starts `rlyehd` at login, before the app window opens;
- every workspace, node, edge, name, position and done mark comes back;
- each shell reopens in its last folder, with its saved output above a fresh prompt;
- wherever Claude was running, it resumes with `claude --resume <id> --name <name>` in the folder its session started in. In a Claude node it is the main program again; in a shell node it runs inside that shell;
- sessions the user ended stay gone. Sessions the shutdown killed come back, whatever order it kills processes in;
- the backlog's Plan 4 items are folded in.

**Architecture:**
- **Saving output.** The holder gains one frame, `Watch`. It streams the replay and then the output, as `Attach` does, but it never resizes the PTY or signals the child. rlyehd's watcher connection (so far it only waited for `Exited`) sends `Watch` to holders of proto 2. It writes what arrives to `sessions/<id>/scrollback`, rotating at 2 MiB.
- **Ending late.** When a session ends, its node goes at once. Its store entry, its files and its children's links stay for 10 s (`END_GRACE`). A shutdown kills rlyehd within that time, so the store still lists every session the shutdown killed, in its old tree.
- **Restoring.** At startup, a stored session without a live holder is restored when its `run/` files are older than the current boot. Otherwise it ended in this boot and is dropped. A restored session keeps its id. Its holder runs the agent-agnostic `restore.zsh`, which prints `restore.bin` (the saved output, a reset of terminal modes, a separator line) and then execs what the adapters decide.
- **Agents.** `AgentAdapter` gains two methods:
  - `relaunch(ctx, resume)`, for a Claude node: `launch-claude.zsh` with `CTHUX_RESUME`;
  - `resume_command(id)`, for Claude typed by hand in a shell node: the zsh integration runs it once before the first prompt (`CTHUX_RUN_ONCE`).

  The Claude adapter records the folder a Claude session started in (`agent_session_cwd`).
- **Login.** The installed app writes `~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist` and bootstraps it. The app still starts rlyehd itself when none answers.
- **Warnings.** rlyehd keeps a list of plain-words warnings: the canvas isn't saved, entries are kept unread, sessions aren't restored. `status` and the `warnings` event serve it, and the app shows it in a banner.

**Tech Stack:** as in Plans 1–3. No new dependencies. `libc` covers `sysctlbyname`, `localtime_r`, `getpwuid_r` and `proc_pidpath`; `std::fs::File::set_modified` covers the tests' mtimes.

**Spec:** `docs/superpowers/specs/2026-12-16-cthux-v1-design.md`: §7.6, §8.1 (holders), §8.2 (resume, persisted info), §8.3 (resume), §4 (a restart loses nothing), §7.3 (a node the user closed is not restored). The facts are in `docs/spike/claude-facts.md`: F3 (resume keeps the name) and F4 (exit codes). The deferred items are in `docs/superpowers/backlog.md` § Plan 4. Plans 1–3 describe the existing code.

**The user's decision (2026-12-22):** saved output comes through the holder's new `Watch` frame, not by attaching like the app does. Sessions started before this build keep their old holder. After the first restart they come back without saved output, though their Claude still resumes.

**My calls (defaults):**
- **What comes back.** A session whose holder died before the current boot comes back. One that ended in this boot doesn't. This holds whether rlyehd was running or not, and with or without an exit file.
- **End grace: 10 s.** A session closed less than 10 s before a restart may come back.
- **When.** All sessions are restored at rlyehd start, concurrently, before it serves requests. A restored session's startup deadline is 30 s, because login is busy.
- **Folders.** Each session gets the first folder that still exists from its chain (Task 7). A session whose resume folder is gone opens as a shell, with a note on how to resume it.
- **Failed restores** stay in the store with their name taken, and are tried again at the next start.
- **Separator,** dim: `── restored after a restart · output above is from 2026-12-22 14:03 ──`.
- **Launch agent.** It is installed only by the app bundle, and only with the default state folder. It sets `RunAtLoad`. launchd restarts rlyehd only after a crash. `ProcessType` is `Interactive`, so sessions never run throttled.
- **Saved output** files are `0600`, and they are deleted when the session's end is committed.
- **Folded in from other backlog sections:** the O(n) frame decoder (the holder changes anyway), rlyehd's cwd, a corrupt `messages.json` being overwritten, and the watcher's missing liveness check.

**Scope.**
- **In:** the `Watch` frame, saved output, the end grace, restore, adapter resume, the zsh run-once, the launch agent, warnings, and all of backlog § Plan 4.
- **Not in:**
  - bash/fish: there, Claude typed by hand isn't resumed, and a note shows the command;
  - a holder that saves its ring at SIGTERM;
  - restoring sessions lazily, on first open;
  - turning the launch agent off from the UI (the checklist gives the command);
  - names shared with cmux.

## Global Constraints

- macOS only. Claude Code ≥ 2.1.224.
- **Every app shortcut uses ⌘. No bare-key app shortcuts. Esc always goes to the terminal. ⌥ types characters (German layout `@ [ ] { } | ~`).**
- **Core actions have a visible button or a double-click.** ⌘ shortcuts are extras only. Here that covers dismissing a warning (a "dismiss" button).
- **Protocol stability:**
  - The holder protocol grows by exactly one frame (`Watch`, kind 9), and `HOLDER_PROTO_VERSION = 2`. Nothing else in the holder's behaviour changes. Holders of proto 1 keep working: they get no `Watch` and save no output.
  - The control protocol only grows: new requests, responses and events, and new fields with `#[serde(default)]`. `CONTROL_PROTO_VERSION = 4`.
  - A Plan-3 `store.json` loads with no loss.
  - Running Plan-3 sessions keep running and reporting through the upgrade.
- Claude-specific code lives only in `crates/rlyehd/src/agent/claude.rs` and its assets (`launch-claude.zsh`, `claude-shim.zsh`). These hold no Claude-specific logic: `restore.rs`, `scrollback.rs`, `restore.zsh`, `zshenv.zsh` and `cthux-holder`. The app special-cases Claude only in its agent label, as before.
- Never edit the user's Claude config or dotfiles. cthux's files live under `$CTHUX_HOME`. The one file outside it is `~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist`, and only the installed app writes it.
- Palette: `#0f3b3a`, accent `#39ff9f`, text `#ece6d6`, needs-you and warnings amber `#ffb347`. UI copy uses plain words (session, restart, canvas).
- **The user lives in cthux while this is built.** Every executor follows these rules:
  - Never write under `target/release/`. Bundle with `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`.
  - Never touch `~/.local/state/cthux` in tests. Use a short temp `CTHUX_HOME` (`/tmp/cx…`).
  - Never kill processes by name; only kill pids you started. A simulated reboot kills only the pids in its own temp home's `run/*.json` metas.
  - **Never run `launchctl` and never write `~/Library/LaunchAgents`.** Tests use a fake `Launchctl` and a temp folder.
  - No osascript or System Events, no screen recording, and no globs over `~/Library`.
  - No foreground app windows (no `tauri dev`). A background smoke run is allowed only via `open -g -n --env CTHUX_HOME=…` with a separate bundle identifier; otherwise run the bundle's `rlyehd` directly.
  - Installing a build means quitting the user's cthux, so ask first.
- `scripts/check.sh` is the one green check (Rust, vitest, tsc and the vite build).
- **Sizes and limits:**
  - `scrollback` rotates to `scrollback.1` past **2 MiB** (at most about 4 MiB per session on disk);
  - a restore shows at most the last **2 MiB**;
  - `END_GRACE` **10 s**; restored startup deadline **30 s**;
  - watcher re-probe: **10 tries, 200 ms apart**;
  - store read retries: **3, 50 ms apart**; `STORE_VERSION` **4**.
- **Test-only env:** `CTHUX_BOOT_TIME` (unix seconds; replaces `kern.boottime`) and `CTHUX_END_GRACE_MS`. The rlyehd test helpers start rlyehd with `CTHUX_END_GRACE_MS=0` unless a test sets it. With a grace of 0 the end is committed inline, before `SessionRemoved`, as today, so the existing tests keep their timing.

## Review Focus

1. **The folder is gone after the restart,** for example a deleted worktree or an unmounted disk. The session still comes back, in the workspace folder or home. A note says where it was and, for Claude, how to resume it. Test: Task 7 `restore_falls_back_when_the_folder_is_gone`.
2. **The shutdown kills things in any order.** A holder's child exits, or the holder vanishes, seconds before rlyehd dies. That session comes back, with its children under it. Test: Task 7 `ended_during_shutdown_comes_back_with_its_children`.
3. **Sessions the user ended stay gone.** Two cases: a session ended and rlyehd restarted in the same boot, or a session ended more than the grace before a restart. Test: Task 7 `ended_this_boot_stays_gone`.
4. **A name reused during the grace.** `a` ends, a new `a` is created, and the Mac restarts. One `a` comes back: the new one. Test: Task 7 `name_reused_during_the_grace_comes_back_once`.
5. **Saved output leaves the terminal in a bad state:** alternate screen, mouse reporting, a hidden cursor, or a cut mid-sequence. The restored terminal is still usable. Test: Task 4 `restore_dump_resets_terminal_modes`.

---

## File Structure

```
crates/cthux-proto/src/frame.rs          + FrameKind::Watch, HOLDER_PROTO_VERSION 2, linear FrameDecoder
crates/cthux-proto/src/control.rs        + SessionInfo.agent_session_cwd, Status, Warnings; proto 4
crates/cthux-proto/src/paths.rs          + scrollback_file, restore_dump
crates/cthux-holder/src/server.rs        Watch
crates/rlyehd/src/store.rs               version, per-entry parsing, kept entries, durable writes, retries, Loaded
crates/rlyehd/src/messages.rs            corrupt file set aside, durable save
crates/rlyehd/src/scrollback.rs          NEW: Scrollback, saved_tail, ends_in_alt_screen, restore_dump, local_minute
crates/rlyehd/src/restore.rs             NEW: boot_time, ended_before_boot, plan, install (agent-agnostic)
crates/rlyehd/src/spawn.rs               HolderConn.proto, watch with output, remove_run_files, session_shell, prune_bin
crates/rlyehd/src/registry.rs            warnings, endings, unrestored, watch loop, discover with restore
crates/rlyehd/src/agent/{mod,claude,shell}.rs   label, relaunch, resume_command, agent_session_cwd
crates/rlyehd/src/{api,main,lib}.rs      Status; boot time, chdir, pruning
crates/rlyehd/assets/restore.zsh         NEW: installed as bin/restore.zsh
crates/rlyehd/assets/launch-claude.zsh   CTHUX_RESUME
crates/rlyehd/assets/zshenv.zsh          CTHUX_RUN_ONCE
crates/rlyehd/tests/restore.rs           NEW: simulated reboots
app/src-tauri/src/launch_agent.rs        NEW: plist, ensure, wanted
app/src-tauri/src/{lib,rlyeh_client}.rs  agent at start; Status replay
app/ui/src/protocol.ts                   TS mirror
app/ui/src/WarningsBanner.tsx            NEW
app/ui/src/{App.tsx,styles.css}
docs/spike/restart-checklist.md          NEW (Task 10)
docs/superpowers/backlog.md              prune done items (Task 10)
```

---

### Task 1: Holder `Watch` frame

**Files:**
- Modify: `crates/cthux-proto/src/frame.rs`, `crates/cthux-holder/src/server.rs`
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/cthux-holder/tests/holder.rs`. Update the tests that pin version 1 (`parse_hello(...) == 1`, `m.proto == 1`) to 2.

**Interfaces — Produces:**
```rust
pub const HOLDER_PROTO_VERSION: u16 = 2;
// FrameKind::Watch = 9: client → holder, empty payload.
```
- **`Watch`** on a client that isn't streaming yet: `Replay` with the ring snapshot, then every `Output`. The snapshot and the subscription happen under one lock, as in `attach`. No resize and no `sigwinch`.
- On a client already streaming (after `Attach` or `Watch`): nothing.
- `Attach` after `Watch` resizes and signals as always, but sends no second `Replay`.
- `Hello` answers `hello_payload()`, now 2, and the meta has `proto: 2`.
- **`FrameDecoder`** (backlog): it keeps a read offset and compacts the buffer only when the offset passes half of it, instead of a `drain` per frame. Its behaviour is unchanged.

- [ ] **Step 1: Write failing tests:**
  - `proto.rs`:
    - `watch_kind`: `FrameKind::from_u8(9)` is `Watch`.
    - `unknown_kind_is_skipped`: a kind-10 frame, then a `Hello`, gives only the `Hello`.
    - `parse_hello(&hello_payload()) == 2`.
    - `many_frames_in_one_push`: 10 000 `Output` frames in one push decode in order, byte for byte.
  - `holder.rs` `watch_streams_without_resize_or_signal`. The child is `sh -c 'trap "echo WINCH" WINCH; echo ready; while read l; do echo "got $l"; stty size; done'`.
    1. Client A sends Hello and Attach 100×30 → A's stream shows `WINCH`.
    2. Client B sends Hello and Watch → B's first frame after Hello is a Replay containing `ready`.
    3. After 300 ms, A's stream holds exactly one `WINCH`.
    4. A sends Input `x\n` → A and B both see `got x`, then `30 100`.
    5. B sends Watch again → no second Replay within 200 ms.
  - `holder.rs` `watch_then_exit`: B watches, and the child exits → B gets `Exited` with the code.
- [ ] **Step 2:** `cargo test -p cthux-proto -p cthux-holder` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(holder): watch frame, output without resize or redraw; holder proto 2`.

---

### Task 2: Control protocol and store model

**Files:**
- Modify: `crates/cthux-proto/src/{control.rs,paths.rs}`, `crates/rlyehd/src/store.rs`, `app/ui/src/protocol.ts`
- Compile fixes only:
  - `crates/rlyehd/src/api.rs`: `Status` → `Response::Status { warnings: vec![] }` until Task 3;
  - `crates/rlyehd/src/registry.rs`: `agent_session_cwd: None` in literals, and `discover` copies it from the store;
  - `app/src-tauri/src/rlyeh_client.rs`: `track` ignores `Warnings`.
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/src/store.rs` (unit), `app/ui/src/protocol.test.ts`

**Interfaces — Produces:**
```rust
pub const CONTROL_PROTO_VERSION: u16 = 4;
// SessionInfo gains:
/// The folder the agent session `agent_session_id` started in: it resumes there.
#[serde(default)] pub agent_session_cwd: Option<PathBuf>,
// Request:  Status
// Response: Status { warnings: Vec<String> }
// Event:    Warnings { warnings: Vec<String> }   // the whole current list; declared before Unknown
// Layout:
pub fn scrollback_file(&self, id: &str) -> PathBuf;  // <home>/sessions/<id>/scrollback
pub fn restore_dump(&self, id: &str) -> PathBuf;     // <home>/sessions/<id>/restore.bin
```
- `StoredSession` gains two fields, both `#[serde(default)]`:
  - `agent_session_cwd: Option<PathBuf>`, carried by `From<&SessionInfo>`;
  - `ended_at: Option<u64>`: ms since the epoch, set only on entries pending removal (Task 5).
- `protocol.ts` mirrors it all: `agent_session_cwd: string | null` (filled by `normalizeSession`), the `status` request and response, and the `warnings` event.

- [ ] **Step 1: Write failing tests:**
  - `proto.rs` `v4_shapes`:
    - `Request::Status` → `{"op":"status"}`;
    - `Response::Status{warnings:["a"]}` → `{"type":"status","warnings":["a"]}`;
    - `Event::Warnings{warnings:[]}` → `{"type":"warnings","warnings":[]}`.
  - `proto.rs` `plan3_session_json_parses`: no `agent_session_cwd` gives `None`.
  - `store.rs` `store_plan3_file_loads`: no new fields gives `None`, and saving writes both. Update `roundtrip_and_shape` for the two fields.
  - `protocol.test.ts`: fixtures of the new shapes type-check, and `normalizeSession` fills `agent_session_cwd: null`.
- [ ] **Step 2:** `cargo test -p cthux-proto -p rlyehd` and `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(proto): status and warnings, agent session folder; control v4`.

---

### Task 3: Store durability, downgrade guard, warnings (backlog)

**Files:**
- Modify: `crates/rlyehd/src/{store.rs,messages.rs,registry.rs,api.rs}`
- Test: `crates/rlyehd/src/store.rs`, `messages.rs` and `registry.rs` (unit), `crates/rlyehd/tests/service.rs`

**Interfaces — Produces:**
```rust
// store.rs
pub const STORE_VERSION: u32 = 4;
pub struct Store {
    pub sessions: Vec<StoredSession>,
    pub workspaces: Vec<WorkspaceInfo>,
    /// Entries this build can't read: written back as they are, after the others.
    pub kept_sessions: Vec<serde_json::Value>,
    pub kept_workspaces: Vec<serde_json::Value>,
}
// Saved as {"version": 4, "sessions": [..sessions, ..kept_sessions], "workspaces": [..workspaces, ..kept_workspaces]}
pub struct Loaded { pub store: Store, pub writable: bool, pub warnings: Vec<(String, String)> } // (key, text)
pub fn load(path: &Path) -> Loaded;
pub(crate) fn load_with(path: &Path, read: impl FnMut() -> std::io::Result<Vec<u8>>) -> Loaded;  // test seam
pub fn save(path: &Path, store: &Store) -> std::io::Result<()>;
/// Temp file, fsync it, rename, fsync the folder.
pub(crate) fn write_durable(path: &Path, bytes: &[u8]) -> std::io::Result<()>;
/// Renames `path` aside to `<name>.unreadable-<unix secs>[-n]`, as store.json is now; the new path.
pub(crate) fn set_aside(path: &Path) -> Result<PathBuf, String>;
// messages.rs
impl MessageLog { pub fn load(path: &Path) -> (MessageLog, Option<String>) }  // the warning text, if any
// registry.rs
pub fn set_warning(&self, key: &str, text: Option<String>);  // a change is broadcast as Event::Warnings
pub fn warnings(&self) -> Vec<String>;                       // in key order
```
- **Load rules, in order:**
  1. `NotFound` → empty and writable.
  2. Any other read error except `PermissionDenied` is retried 3 times, 50 ms apart. If it still fails, the file is set aside, as now.
  3. Not JSON, or not an object with a `sessions` array → set aside.
  4. Each entry of `sessions` and of `workspaces` parses on its own. One that doesn't parse goes to `kept_*` and is logged.
  5. A `version` above `STORE_VERSION` → `writable: false`.
  6. A file set aside that couldn't be renamed → `writable: false`. This was the old `Err`.
- **Warnings (key: text):**
  - `store`, one of:
    - set aside: `The saved canvas couldn't be read ({why}). It was moved to {file name}, and the canvas started empty.`
    - not movable: `The saved canvas couldn't be read ({why}) and was left as it is. Nothing is saved until cthux restarts.`
    - newer: `The saved canvas is from a newer cthux. This one doesn't save over it.`
  - `store-kept`: `{n} saved entries couldn't be read by this cthux. They are kept as they are.`
  - `store-write`: `Can't save the canvas: {error}.` A failed save sets it; the next good one clears it.
  - `messages`: `The message history couldn't be read ({why}). It was moved to {file name}, and the history started empty.`
- **`messages.rs`:** an unreadable or corrupt `messages.json` is set aside and never overwritten. `save` uses `write_durable`.
- **Registry:**
  - `store_stuck` becomes `!writable`;
  - `discover` adds the load warnings;
  - a failed `persist` sets `store-write`, and a good one clears it;
  - `set_warning` broadcasts only on a change;
  - `Status` → `Response::Status { warnings: warnings() }`.
- fsync can't be observed in a test. The reviewer checks `sync_all` on the temp file and on the folder.

- [ ] **Step 1: Write failing tests:**
  - `store.rs`:
    - `one_bad_entry_is_kept_not_fatal`:
      - the input: `sessions` = `[good, {"id":"x1","agent":"codex","name":"x"}]` and `workspaces` = `[good, {"id":7}]`;
      - the two good entries parse, and the two bad ones are kept;
      - `store-kept` says `2 saved entries`;
      - a save holds both bad entries as equal JSON values, and `"version": 4`.
    - `newer_store_is_never_written`: `{"version":5,…}` → `writable: false` and the `store` text.
    - `transient_read_error_is_retried`:
      - a `load_with` reader that fails twice with `ErrorKind::Other`, then reads → the store loads, and nothing is set aside;
      - one that always fails → set aside after 4 reads.
    - The existing set-aside tests are adapted: `Err` becomes `writable: false`.
  - `messages.rs` `corrupt_messages_file_is_set_aside`:
    - `{oops` loads empty with the warning;
    - `messages.json.unreadable-*` holds `{oops`;
    - a later `save` writes a fresh file beside it.
  - `registry.rs` `warnings_are_announced_once`:
    - `set_warning("a", Some("x"))` → `Event::Warnings{["x"]}`;
    - the same call again → no event;
    - `None` → `Event::Warnings{[]}`.
  - `service.rs` `status_lists_warnings`: a `store.json` with `"version": 99` → `Status` lists the newer-cthux text. After `SetPosition`, the file is byte-identical.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `fix(rlyehd): durable store, per-entry parsing, newer-store guard; warnings`.

---

### Task 4: Saved output

**Files:**
- Create: `crates/rlyehd/src/scrollback.rs`
- Modify: `crates/rlyehd/src/{spawn.rs,registry.rs,lib.rs}`
- Test: `crates/rlyehd/src/scrollback.rs` (unit), `crates/rlyehd/tests/service.rs`

**Interfaces — Produces:**
```rust
// scrollback.rs (agent-agnostic)
pub const FILE_CAP: usize = 2 * 1024 * 1024;     // `scrollback` rotates to `scrollback.1` past this
pub const RESTORE_CAP: usize = 2 * 1024 * 1024;  // most saved output a restore shows
pub struct Scrollback { /* path, open file (mode 0600), its length, cap */ }
impl Scrollback {
    pub fn new(path: PathBuf) -> Scrollback;                  // cap FILE_CAP; opens on first write
    pub fn with_cap(path: PathBuf, cap: usize) -> Scrollback;
    /// `scrollback` = the last `cap` bytes (from the first `\n` when cut); `scrollback.1` removed.
    pub fn reset(&mut self, replay: &[u8]) -> std::io::Result<()>;
    /// Past `cap`: the file becomes `scrollback.1` (replacing it), and a new one starts.
    pub fn append(&mut self, out: &[u8]) -> std::io::Result<()>;
}
/// `scrollback.1` then `scrollback`: the last `max` bytes (from the first `\n` when cut), and the newest mtime. None: neither file exists.
pub fn saved_tail(path: &Path, max: usize) -> Option<(Vec<u8>, SystemTime)>;
pub fn ends_in_alt_screen(bytes: &[u8]) -> bool;
pub fn restore_dump(tail: Option<(&[u8], SystemTime)>, notes: &[String]) -> Vec<u8>;
pub fn local_minute(t: SystemTime) -> String;   // "YYYY-MM-DD HH:MM" in local time (localtime_r)
// spawn.rs
pub struct HolderConn { /* … */ pub proto: u16 }  // from the holder's Hello; 0 until one is read (a Slow probe)
/// Sends `Watch` when `proto >= 2` (reading a pending Hello first). Replay → `reset`, Output → `append`.
/// `Some(code)` on Exited, `None` on EOF. A write error is logged once and never ends the watch.
pub async fn watch(conn: HolderConn, out: &mut Scrollback) -> Option<i32>;
```
- **`restore_dump` bytes, in order:**
  1. the tail, if any;
  2. `\x1b[?1049l` if `ends_in_alt_screen(tail)`;
  3. `RESET`, exactly: `\x1b[0m\x1b(B\x1b[?1l\x1b>\x1b[?7h\x1b[?25h\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\x1b[?1004l\x1b[?2004l\x1b[?2026l\x1b[=0;1u\x1b[>4m`;
  4. `\r\n`, if there was a tail;
  5. the separator, one of:
     - with a tail: `\x1b[2m── restored after a restart · output above is from {local_minute(mtime)} ──\x1b[0m\r\n`;
     - without one: `\x1b[2m── restored after a restart ──\x1b[0m\r\n`;
  6. each note: `\x1b[2m[cthux] {note}\x1b[0m\r\n`.
- **`ends_in_alt_screen`:** the last complete `CSI ? Pm h` or `CSI ? Pm l` whose `;`-separated params include 47, 1047 or 1049 decides it. With none, false. A sequence cut off at the end counts as absent.
- **`Registry::watch(id, conn)`** writes to `Scrollback::new(layout.scrollback_file(id))`. On `None`:
  - it probes again, up to 10 times, 200 ms apart;
  - it stops early when `kill(holder_pid, 0)` (pid from the meta) says the holder is gone;
  - an answer resumes the watch, and the fresh Replay resets the file;
  - only after that has the session ended, with the exit file's code as now.

- [ ] **Step 1: Write failing tests:**
  - `scrollback.rs`:
    - `append_rotates_past_the_cap` (cap 10): appends of 6 bytes, then 6 → `.1` holds the first 6, the file the second 6, and `saved_tail(max 100)` gives all 12 bytes in order.
    - `tail_is_cut_after_the_first_newline`: the file holds `aaa\nbbb\nccc`; max 6 gives `ccc`.
    - `reset_replaces_both_files`.
    - `alt_screen`:
      - `\e[?1049h` → true;
      - `\e[?1049hx\e[?1049l` → false;
      - `\e[?25;1049h` → true;
      - `\e[?47h` → true;
      - `\e[?1047l` → false;
      - `""` → false;
      - `\e[?1049` (cut) → false;
      - `\e[?10490h` → false.
    - `restore_dump_resets_terminal_modes` *(Review Focus 5)*:
      - with the tail `old\n\e[?1049h\e[?1000h\e[?25lscreen` and the note `note-1`, the dump is the tail, then exactly `\e[?1049l`, `RESET` and `\r\n`, then a separator containing `output above is from `, then `[cthux] note-1`;
      - with no tail, it is `RESET`, then `── restored after a restart ──`.
    - `local_minute_shape`: matches `^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$`.
  - `service.rs`:
    - `output_is_saved_while_running`:
      1. Create a shell session and type `echo marker-1` → `scrollback` holds `marker-1` within 2 s, with mode `0600`.
      2. SIGKILL rlyehd and start it again → the file still holds `marker-1`.
      3. Type `echo marker-2` → it holds both.
    - `an_old_holder_gets_no_watch_frame`. A fake holder is a `UnixListener` on `run/<id>.sock`, plus a meta. It answers Hello with version 1 and records the frame kinds it gets.
      - rlyehd registers the session, and the fake saw only Hello;
      - the fake sends `Exited(0)` → `session_removed`.
    - `a_dropped_watch_reconnects`: a version-2 fake closes its first connection right after the Watch and keeps accepting → a second Hello and Watch arrive, and `List` still has the session.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): save each session's output through the holder's watch frame`.

---

### Task 5: The end grace

**Files:**
- Modify: `crates/rlyehd/src/registry.rs`, the rlyehd test helpers (`CTHUX_END_GRACE_MS=0` by default)
- Test: `crates/rlyehd/src/registry.rs` (unit), `crates/rlyehd/tests/service.rs`

**Interfaces — Produces:**
```rust
/// How long an ended session stays in the store. A shutdown that killed it
/// kills rlyehd within this time, so the session comes back.
pub const END_GRACE: Duration = Duration::from_secs(10);   // $CTHUX_END_GRACE_MS overrides
struct Ending { session: StoredSession /* ended_at: Some(now ms) */, children: Vec<String> /* its children's ids */ }
// Registry gains `ending: Vec<Ending>`, in end order.
```
- **`remove(id)`:**
  - The live view changes as today: the session leaves `sessions`, its children move up, and the `SessionUpdated`s go out, then `SessionRemoved`.
  - The session becomes an `Ending` that lists its children, and its files stay.
  - The store is saved with it.
  - After `END_GRACE` it is committed: the entry goes, the store is saved, and then its files go (`remove_files`). A grace of 0 commits inline, before `SessionRemoved`.
- **`to_store`:**
  1. The live sessions. A child that an `Ending` names is written with that ending's id as `parent`. If several do, the first in end order wins.
  2. Then every `Ending`'s session.

  So the saved tree stays the one from before the end until the end is committed.
- `name_taken` ignores endings. `id_taken` counts them, since their files are still on disk.
- **`discover`:** an entry with `ended_at` whose holder answers is live again, and its `ended_at` is cleared.

- [ ] **Step 1: Write failing tests:**
  - Unit tests with `#[tokio::test(start_paused = true)]`:
    - `an_ended_session_stays_saved_until_the_grace_ends`. Set up `p` with child `c`, then `remove(p)`:
      1. Events: `c` updated with `parent: null`, then `p` removed.
      2. The store has `p` with `ended_at`, and `c.parent == p`.
      3. Advance 10 s → the store lacks `p`, `c.parent` is null, and `p`'s run files are gone.
    - `nested_endings_keep_the_old_tree`: `g → p → c`. `remove(p)`, then `remove(g)` → the store has `c.parent == p` and `p.parent == g`, both ending. Advance 10 s → both are committed, and `c` is a root.
    - `an_ended_name_is_free_at_once`: `reserve(p.name)` right after `remove(p)` → Ok.
  - `service.rs` `exit_keeps_files_for_the_grace` (with `CTHUX_END_GRACE_MS=500`):
    1. Exit `s` → `session_removed` within 2 s, while its run files and session folder are still there.
    2. 1 s later → the files are gone, and the store lacks `s`.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): ended sessions stay saved for a grace period`.

---

### Task 6: Agents resume

**Files:**
- Modify:
  - `crates/rlyehd/src/agent/{mod.rs,claude.rs,shell.rs}`;
  - `crates/rlyehd/src/registry.rs`: `agent_session_cwd`, and `agent_started` clears;
  - `crates/rlyehd/assets/{launch-claude.zsh,zshenv.zsh}`.
- Test: `crates/rlyehd/tests/{claude.rs,shell.rs}`, `crates/rlyehd/src/registry.rs` (unit)

**Interfaces — Produces:**
```rust
// agent/mod.rs. HookOutcome gains: pub agent_session_cwd: Option<PathBuf>,
trait AgentAdapter {
    …
    /// How notes name it: "Claude", "shell".
    fn label(&self) -> &'static str;
    /// A restored session created as this agent. `resume`: its agent session
    /// to continue (None: start afresh). Default: `launch`.
    fn relaunch(&self, ctx: &LaunchCtx, resume: Option<&str>) -> anyhow::Result<LaunchSpec> { self.launch(ctx) }
    /// A command line that continues agent session `id` when typed in a shell
    /// session. Default None.
    fn resume_command(&self, _id: &str) -> Option<String> { None }
}
// claude.rs
pub fn valid_session_id(id: &str) -> bool;   // 1–64 chars of [A-Za-z0-9-]
```
- **Claude adapter:**
  - `SessionStart` with `source` `startup` or `resume` → `agent_session_cwd` = the payload's `cwd`, when non-empty. `clear` and `compact` leave it.
  - `relaunch` = `launch`, plus `("CTHUX_RESUME", id)` when `resume` is valid. An invalid one counts as `None`.
  - `resume_command(id)` = `claude --resume <id>` when the id is valid.
- **Registry:**
  - a new `agent_session_cwd` is saved, but not announced on its own;
  - `agent_started` with another agent also clears `agent_session_id` and `agent_session_cwd`.
- **`launch-claude.zsh`:** the `claude` line becomes this. The rest is unchanged.
  ```zsh
  if [[ -n ${CTHUX_RESUME-} ]]; then
    resume=$CTHUX_RESUME; unset CTHUX_RESUME
    claude --resume "$resume" --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json"
  else
    claude --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json"
  fi
  ```
- **`zshenv.zsh`:** inside the interactive block, the path fix moves into `_cthux_path` (with `emulate -L zsh`), which `_cthux_precmd` calls. This is added before the hooks are registered:
  ```zsh
  # A restored session's command (rlyehd sets it once): run before the first
  # prompt, before the precmd report, with the user's options and aliases.
  if [[ -n ${CTHUX_RUN_ONCE-} ]]; then
    typeset -g _cthux_once=$CTHUX_RUN_ONCE
    unset CTHUX_RUN_ONCE
    _cthux_run_once() {
      add-zsh-hook -d precmd _cthux_run_once
      _cthux_path
      local c=$_cthux_once; unset _cthux_once
      eval "$c"
    }
  fi
  ```
  Then `add-zsh-hook precmd _cthux_run_once` when it is defined, before `add-zsh-hook precmd _cthux_precmd`.

- [ ] **Step 1: Write failing tests:**
  - `claude.rs`:
    - `session_start_records_the_resume_folder`: `startup` with `cwd` `/a` → `Some("/a")`; `clear` with `/b` → `None`; `resume` with `/c` → `Some("/c")`.
    - `relaunch_and_resume_command`:
      - a valid UUID → `CTHUX_RESUME` set, and `claude --resume <uuid>`;
      - `x; rm -rf ~` and a 65-char id → no `CTHUX_RESUME`, and `None`;
      - the shell adapter: `relaunch` equals `launch`, `resume_command` is `None`, and the label is `shell`.
    - `launch_script_resumes` (as `launch_script_rules`):
      - with `CTHUX_RESUME=abc-1`, the stub sees `--resume abc-1 --name probe-1 --settings <home>/bin/claude-settings.json`;
      - when the stub exits 1, the crash shell's environment has no `CTHUX_RESUME`.
  - `shell.rs` `run_once_runs_before_the_first_prompt`. Run `zsh -i` with these:
    - a temp home with `install_support_files`, `CTHUX_HOME`, `CTHUX_SESSION_ID` and `CTHUX_NAME=probe`;
    - `ZDOTDIR` = the installed zdotdir;
    - a fake `cthux-hook` that appends its argv to a log;
    - a stub `claude` in a later `PATH` dir that logs its args and `${CTHUX_RUN_ONCE-unset}`;
    - `CTHUX_RUN_ONCE='print -r -- once >> <out>; claude'`;
    - stdin `print -r -- second >> <out>\nexit\n`.

    Then:
    - `<out>` is `once\nsecond`;
    - the stub saw `--name probe` and `unset`;
    - in the hook log, `started claude` comes before the first `event shell precmd`.
  - `registry.rs` `agent_started_forgets_the_old_agent_session`.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): adapters resume; run-once in zsh; resume folder`.

---

### Task 7: Restore at startup

**Files:**
- Create: `crates/rlyehd/src/restore.rs`, `crates/rlyehd/assets/restore.zsh`, `crates/rlyehd/tests/restore.rs`
- Modify:
  - `crates/rlyehd/src/{registry.rs,spawn.rs,lib.rs,main.rs}`;
  - `crates/rlyehd/src/agent/mod.rs`: `install_support_files` also calls `restore::install`.
- Test: `crates/rlyehd/src/restore.rs` (unit), `crates/rlyehd/tests/restore.rs`

**Interfaces:**
- Consumes:
  - Task 4: `saved_tail`, `restore_dump`, `RESTORE_CAP`;
  - Task 5: `ended_at`, `Ending`;
  - Task 6: `relaunch`, `resume_command`, `label`, `CTHUX_RUN_ONCE`.
- Produces:
  ```rust
  // restore.rs (agent-agnostic)
  pub const RESTORE_DEADLINE: Duration = Duration::from_secs(30);
  pub fn boot_time() -> u64;   // $CTHUX_BOOT_TIME, else sysctl kern.boottime (unix seconds)
  /// The newest mtime of run/<id>.{json,sock,exit.json} (and their .tmp) is before `boot`; true when there are none.
  pub fn ended_before_boot(layout: &Layout, id: &str, boot: u64) -> bool;
  pub struct RestoreEnv<'a> { pub bin_dir: &'a Path, pub shell: &'a Path, pub user_home: &'a Path,
                              pub user_zdotdir: Option<&'a OsStr>, pub session_dir: &'a Path }
  #[derive(Debug, PartialEq)]
  pub struct RestorePlan { pub cwd: PathBuf, pub running: Agent, pub spec: LaunchSpec, pub notes: Vec<String> }
  pub fn plan(s: &StoredSession, workspace_folder: Option<&Path>, env: &RestoreEnv,
              is_dir: impl Fn(&Path) -> bool) -> anyhow::Result<RestorePlan>;
  pub fn install(bin_dir: &Path) -> anyhow::Result<()>;   // bin/restore.zsh, via install_file
  // spawn.rs
  pub fn remove_run_files(layout: &Layout, id: &str);      // run/ only; remove_files = this + sessions/<id>
  // Service::new gains `boot: u64` (main passes restore::boot_time()).
  ```
- **`plan`.** Let `R` = `s.running` or else `s.agent`, and `home` = `[workspace folder, user home]`. A chain gives its first folder that `is_dir`. The resume folder is one folder, with no fallback: Claude only resumes where its session started.

  | `R` | node agent | folder | runs | `running` |
  |---|---|---|---|---|
  | Shell | any | chain `agent_cwd`, `cwd`, home | `Shell.launch` | Shell |
  | = agent | A | resume folder: `agent_session_cwd` if set, else `cwd` | `adapter(A).relaunch(ctx, agent_session_id)` | A |
  | ≠ agent | Shell | resume folder: `agent_session_cwd` if set, else `agent_cwd` | `Shell.launch`, plus `CTHUX_RUN_ONCE` = `adapter(R).resume_command(id)` when the shell is zsh | Shell |

  - **No `agent_session_id`:**
    - row 2: `relaunch(ctx, None)` with the chain `cwd`, home;
    - row 3: a shell with the chain `agent_cwd`, `cwd`, home.
  - **The resume folder is gone** (rows 2 and 3): a shell with the chain home. The note: `couldn't resume {label}: {folder} is gone. To continue it, run: cd {folder} && {resume_command}`. Without a resume command, it ends after `is gone.`
  - **Row 3 when the shell isn't zsh:** no `CTHUX_RUN_ONCE`. The note: `to continue {label}, run: {resume_command}`.
  - **Row 1 when its first folder is gone:** the note `{folder} is gone; started in {cwd}`.
  - **Spec:** `/bin/zsh -f <bin>/restore.zsh <session_dir>/restore.bin -- <inner program> <inner args…>`. The env is the inner env, plus `shell_integration::session_env`, plus `CTHUX_RUN_ONCE`.
- **`restore.zsh`**, exactly:
  ```zsh
  #!/bin/zsh -f
  # cthux: a restored session prints its saved output (rlyehd wrote it to
  # restore.bin), then becomes what it was. The bytes went through a terminal
  # once already, so they are printed without output processing.
  # argv: <restore.bin> -- <program> [args…]
  dump=$1; shift; [[ $1 == -- ]] && shift
  if [[ -r $dump ]]; then
    /bin/stty -opost 2>/dev/null
    /bin/cat -- "$dump"
    /bin/stty opost 2>/dev/null
  fi
  exec "$@"
  ```
- **`discover`.** This replaces "store entries with no live holder are dropped":
  1. Probe every `run/` id, as now. A `Gone` holder whose meta is from this boot but whose `holder_pid` answers `kill(pid, 0)` is treated like a holder without a meta: left alone, and its store entry is kept unrestored.
  2. A stored entry with no live holder:
     - `!ended_before_boot` → it ended in this boot: drop it with its files;
     - otherwise it is a restore candidate: `remove_run_files`, and `sessions/<id>` is kept.
  3. **Names:** live sessions first, then candidates in store order, those without `ended_at` before those with it. A candidate whose name is taken is dropped with its files, and logged.
  4. **Restore** the candidates concurrently (`tokio::task::JoinSet`). For each:
     1. Write `restore.bin` = `restore_dump(saved_tail(scrollback_file, RESTORE_CAP), plan.notes)`.
     2. `start_holder(s.agent, ctx with cwd = plan.cwd, plan.spec)`.
     3. **On success** it is live:
        - its saved fields are kept;
        - `cwd: plan.cwd`, `running: Some(plan.running)`, `state: initial_state(plan.running)`, `activity: None`;
        - `ended_at` is gone.
     4. **On failure** it goes to `Registry.unrestored`: saved as it is, its name taken, but not listed. The warning, with key `restore:<id>`: `Couldn't restore {name}: {error}. cthux tries again when it next starts.`
  5. `reg.sessions` is in store order. `live_ancestor` counts unrestored ids as present, so a child of an unrestored session keeps its `parent` (the app draws it as a root).
  6. Restored sessions get watchers as live ones do, and a startup deadline of `max(adapter deadline, RESTORE_DEADLINE)`.

- [ ] **Step 1: Write failing tests:**
  - `restore.rs` unit tests:
    - `plan_table`: each row and each fallback above, with a fake `is_dir`. For each, check the program, args, `cwd`, `running`, `CTHUX_RESUME` / `CTHUX_RUN_ONCE` and the notes.
    - `ended_before_boot_by_mtime`: set the files' mtimes with `File::set_modified` → before boot → true; one file after → false; no files → true.
  - `tests/restore.rs`. It uses the `tests/common` helpers and a `reboot()` helper:
    1. SIGKILL rlyehd.
    2. SIGKILL the `child_pid` and `holder_pid` of each `run/*.json` meta in the temp home, and wait until they're gone.
    3. Start rlyehd with `CTHUX_BOOT_TIME = now + 2`.

    The tests:
    - `reboot_restores_the_canvas`:
      - set up a workspace `W` and a shell session `p` at position (40, 60), then type `cd /tmp` and `echo before-reboot`;
      - add a child `c` of `p`, marked done, then wait until `p`'s `scrollback` holds `before-reboot`;
      - `reboot()` → `List` has `p` and `c` with the same ids, names, workspace, parent, position and done mark;
      - `p`'s meta `cwd` is `/tmp`;
      - attaching `p` gives a Replay with `before-reboot` and `restored after a restart`;
      - typing `echo after` gives `after`.
    - `reboot_resumes_a_claude_node`:
      1. Make a Claude node `cl` with a stub `claude` that logs its args and `$PWD`, then sleeps.
      2. Send a `SessionStart` hook: `{session_id: "0b1c2d3e-0000-4000-8000-000000000001", cwd: <dir>, source: "startup"}`.
      3. `reboot()` → the stub logs `--name cl --settings <home>/bin/claude-settings.json --resume 0b1c2d3e-…` (the shim puts its own flags first) and `<dir>`.
    - `reboot_resumes_hand_typed_claude_in_its_shell`:
      1. In a shell session `s`, type `claude`, then send a `SessionStart` with an id and `cwd`.
      2. `reboot()` → the stub logs `--name s --settings <home>/bin/claude-settings.json --resume <id>`.
      3. After the stub exits → `running: shell`, and `echo ok` works.
    - `restore_falls_back_when_the_folder_is_gone` *(Review Focus 1)*:
      - a shell session in `D` (its `agent_cwd` is `D`) and a Claude node whose `agent_session_cwd` is `E`; remove `D` and `E`, then `reboot()`;
      - both come back in the workspace folder;
      - the shell's Replay holds `D is gone; started in`;
      - the Claude node runs a shell (`running: shell`), and its Replay holds `couldn't resume Claude` and `claude --resume`.
    - `ended_during_shutdown_comes_back_with_its_children` *(Review Focus 2)*: with `CTHUX_END_GRACE_MS=60000`, exit `p` (which has child `c`) → `session_removed`. `reboot()` → `p` and `c` are back, with `c.parent == p`.
    - `ended_this_boot_stays_gone` *(Review Focus 3)*:
      - the same setup, but restart rlyehd without `CTHUX_BOOT_TIME` → no `p`, and `c` is a root;
      - and with `CTHUX_END_GRACE_MS=100`: exit `p`, wait 500 ms, `reboot()` → no `p`.
    - `name_reused_during_the_grace_comes_back_once` *(Review Focus 4)*: `CTHUX_END_GRACE_MS=60000`. Exit `a`, create a new `a`, then `reboot()` → exactly one `a`, with the new id.
    - `an_unrestorable_session_is_kept_for_next_time`:
      1. `reboot()` with `CTHUX_HOLDER_BIN=/usr/bin/false` → `List` is empty, `Status` names the session, and the store still lists it.
      2. Restart with the real holder (still `CTHUX_BOOT_TIME = now + 2`) → it is restored.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): restore sessions after a restart`.

---

### Task 8: rlyehd housekeeping (backlog)

**Files:**
- Modify: `crates/rlyehd/src/{spawn.rs,main.rs}`
- Test: `crates/rlyehd/src/spawn.rs` (unit)

**Interfaces — Produces:**
```rust
/// $CTHUX_SHELL, else $SHELL, else the login shell from the user database, else /bin/zsh. Empty values count as unset.
pub fn session_shell_from(var: impl Fn(&str) -> Option<OsString>, login_shell: impl FnOnce() -> Option<PathBuf>) -> PathBuf;
pub fn session_shell() -> PathBuf;              // with std::env and getpwuid_r(getuid())
pub fn holder_exe(pid: u32) -> Option<PathBuf>; // proc_pidpath
/// Removes `cthux-holder-<16 hex>` copies that are neither `current` nor in `live`, and `*.tmp<digits>`
/// leftovers (in bin/, bin/shim/, bin/zdotdir/) whose pid isn't `alive`. Returns what it removed.
pub fn prune_bin(bin_dir: &Path, current: &Path, live: &[PathBuf], alive: impl Fn(u32) -> bool) -> Vec<PathBuf>;
```
- `main`:
  - changes its folder to the user's home (logged on failure);
  - after `discover`, calls `prune_bin(bin, holder_bin, <holder_exe of every live session's holder_pid>, kill-0)`.

- [ ] **Step 1: Write failing tests:**
  - `session_shell_order`:
    - `SHELL` unset, with a login shell `/bin/bash` → `/bin/bash`;
    - `SHELL=""` → the login shell;
    - nothing at all → `/bin/zsh`;
    - `CTHUX_SHELL` wins.
  - `prune_keeps_live_and_current_copies`. A temp bin holds:
    - the holder copies `cthux-holder-aaaa…` (current), `-bbbb…` (live) and `-cccc…`;
    - `cthux-holder-cccc….tmp4000000` (a dead pid);
    - `shim/claude.tmp<own pid>`;
    - `cthux-hook`.

    Then: only `-cccc…` and the dead temp file are removed.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `fix(rlyehd): login shell fallback, home folder, prune old holder copies`.

---

### Task 9: App: warnings banner and the launch agent

**Files:**
- Create: `app/src-tauri/src/launch_agent.rs`, `app/ui/src/WarningsBanner.tsx`
- Modify: `app/src-tauri/src/{lib.rs,rlyeh_client.rs}`, `app/ui/src/{App.tsx,styles.css}`
- Test: `app/src-tauri/src/launch_agent.rs` (unit), `app/src-tauri/tests/app.rs`, `app/ui/src/canvas.test.tsx`

**Interfaces — Produces:**
```rust
// launch_agent.rs
pub const LABEL: &str = "org.idesignz.cthux.rlyehd";
pub fn plist(rlyehd: &Path, home: &Path, log: &Path) -> String;
pub trait Launchctl { fn run(&self, args: &[&str]) -> std::io::Result<i32>; }   // exit status
pub struct System;                                                         // /bin/launchctl
#[derive(Debug, PartialEq)] pub enum Outcome { Unchanged, Installed, Updated }
pub fn ensure(agents_dir: &Path, uid: u32, rlyehd: &Path, home: &Path, log: &Path, ctl: &dyn Launchctl) -> Result<Outcome, String>;
/// The app owns the agent only as an installed bundle (`…/X.app/Contents/MacOS/rlyehd`), with the
/// default state folder (`CTHUX_HOME` unset or empty) and without `CTHUX_NO_LAUNCH_AGENT`.
pub fn wanted(rlyehd: &Path, cthux_home: Option<&OsStr>, opt_out: Option<&OsStr>) -> bool;
```
- **`plist`**, exactly. `{…}` is XML-escaped (`& < >`).
  ```xml
  <?xml version="1.0" encoding="UTF-8"?>
  <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
  <plist version="1.0">
  <dict>
  	<key>Label</key><string>org.idesignz.cthux.rlyehd</string>
  	<key>ProgramArguments</key><array><string>{rlyehd}</string></array>
  	<key>RunAtLoad</key><true/>
  	<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  	<key>ProcessType</key><string>Interactive</string>
  	<key>AbandonProcessGroup</key><true/>
  	<key>WorkingDirectory</key><string>{home}</string>
  	<key>StandardOutPath</key><string>{log}</string>
  	<key>StandardErrorPath</key><string>{log}</string>
  </dict>
  </plist>
  ```
- **`ensure`:** `loaded` = `print gui/<uid>/<LABEL>` exits 0.
  - The file equals `plist(…)` and `loaded` → `Unchanged`.
  - Otherwise, write the file atomically (creating `agents_dir` as 0755 if missing). Then:
    - `loaded` → `bootout gui/<uid>/<LABEL>` (its status is ignored), then `bootstrap gui/<uid> <file>` → `Updated`;
    - not loaded → `bootstrap gui/<uid> <file>` → `Installed`.
  - A failed `bootstrap` → `Err` with its status.
- **`run()` setup:** when `wanted(rlyehd_bin, CTHUX_HOME, CTHUX_NO_LAUNCH_AGENT)`, a thread calls `ensure(~/Library/LaunchAgents, getuid(), rlyehd_bin, $HOME, log_path(layout), &System)` and logs the outcome.
- **`rlyeh_client::subscribe_once`:** after `ListMessages`, it requests `Status` and emits `Event::Warnings`. An error answer (an older rlyehd) emits nothing.
- **`WarningsBanner`** (`warnings: string[]`):
  - It sits at the top of `.main`, above the canvas, in amber `#ffb347`, with `role="status"`.
  - Each warning is one row: its text, then `<button class="dismiss">dismiss</button>` with `aria-label "Dismiss: <text>"`.
  - A dismissed text stays hidden while it is in the list. It shows again if it leaves the list and comes back.
  - With nothing to show, nothing renders.
- **`App`:** `warnings` state, set by `warnings` events.

- [ ] **Step 1: Write failing tests:**
  - `launch_agent.rs`:
    - `plist_shape`: for `/A & B/cthux.app/Contents/MacOS/rlyehd`, the exact text above, with `&amp;`.
    - `ensure_installs_then_is_unchanged`. A fake records calls, and its `print` returns 113, then 0:
      - the first call writes the file and runs `bootstrap gui/501 <file>` → `Installed`;
      - the second runs only `print` → `Unchanged`.
    - `ensure_updates_a_moved_bundle`: another `rlyehd` path with `print` returning 0 → `bootout`, then `bootstrap` → `Updated`, and the file has the new path.
    - `ensure_reports_a_failed_bootstrap`.
    - `wanted_only_for_the_installed_app`:
      - `/Applications/cthux.app/Contents/MacOS/rlyehd` → true;
      - the same with `CTHUX_HOME=/tmp/x`, or with the opt-out → false;
      - `…/target/debug/rlyehd` → false.
  - `app.rs` `subscription_replays_warnings`: a real rlyehd on a temp home whose `store.json` has `"version": 99`. A fresh `subscribe` emits `Event::Warnings` with the newer-cthux text.
  - `canvas.test.tsx` `warnings_banner_dismisses`:
    - two warnings show two rows;
    - "dismiss" on the first leaves one;
    - a new list without it, then with it again, shows it again.
- [ ] **Step 2:** `cargo test -p cthux-app` and `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): launch agent at login; warnings banner`.

---

### Task 10: Whole-branch review, handover build, checklist

**Files:**
- Create: `docs/spike/restart-checklist.md`
- Modify: `docs/superpowers/backlog.md`

- [ ] **Step 1: Whole-branch review.** A fresh reviewer reads the spec sections, this plan and `git diff main...HEAD`, then reports findings. Fix them, then run `scripts/check.sh` → pass.
- [ ] **Step 2: Build:** `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`. Don't install it.
- [ ] **Step 3: Hermetic smoke check** of the bundle's own `Contents/MacOS/rlyehd`. Run it with `CTHUX_HOME=/tmp/cx…`, `CTHUX_SHELL=/bin/zsh`, a `ZDOTDIR` pointing at an empty dir, and a stub `claude` on `PATH`. No window, and the app isn't opened, so no launch agent is written. Check:
  - `version` reports proto 4;
  - a shell session's output reaches `sessions/<id>/scrollback`;
  - a simulated reboot (kill only the pids from this home's metas, restart with `CTHUX_BOOT_TIME = now + 2`) restores the session: its Replay holds the old output and `restored after a restart`;
  - a Claude session with a `SessionStart` hook is resumed with `--resume <id>`;
  - `store.json` has `"version": 4`, and a Plan-3-shaped `store.json` loads.

  Stop only the pids you started, and remove the temp home.
- [ ] **Step 4: `restart-checklist.md`**, for the user. It covers:
  - **What to try:** restart the Mac with a few sessions open (a shell after a `cd`, a Claude node, a `claude` typed by hand in a shell, a child, a done mark). After login, before opening the app, `rlyehd` runs. In the app everything is back:
    - the saved output, with the separator;
    - Claude resumed under its name;
    - `/exit` in the hand-typed Claude goes back to the shell.
  - **The first restart after installing:** sessions started before this build come back without their output, because their holder predates `Watch`. Sessions started after it come back with it.
  - **The launch agent:**
    - macOS shows a "Background Items Added" notice. cthux must stay allowed under System Settings → General → Login Items;
    - to turn it off: `launchctl bootout gui/$UID/org.idesignz.cthux.rlyehd && rm ~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist`;
    - it points at `~/Applications/cthux.app`, so keep the app there.
  - **The end grace:** a session closed less than 10 s before a restart may come back.
  - **Folders that are gone,** and the note that says how to resume.
  - **The warnings banner,** and what each warning means.
  - **Saved output:** it is kept in `~/.local/state/cthux/sessions/<id>/` (only you can read it) until the session ends, so secrets printed in a terminal are on disk until then.
  - **Known gaps:**
    - bash/fish don't resume a hand-typed Claude (a note shows the command);
    - a disk not yet mounted at login counts as a gone folder;
    - names shared with cmux.
  - **"Updating the build,"** as in `messages-checklist.md`: ask first, back up `store.json`, stop the old app and rlyehd by pid, `rm -rf ~/Applications/cthux.app`, `ditto`, `open`.
- [ ] **Step 5: `backlog.md`:**
  - **Remove:** § Plan 4 entirely, "Frame decoder", "rlyehd's folder", the corrupt `messages.json` part of the Plan-3 item, and the watcher half of "Liveness check".
  - **Add:**
    - a restore when a missing disk mounts later;
    - output for holders older than `Watch`;
    - bash/fish resume;
    - "verify with a real restart": the real shutdown order, and Claude's exit code on SIGTERM.
- [ ] **Step 6: Commit** `chore: restart handover build and checklist; backlog after plan 4`.
- [ ] **Step 7: STOP** and hand over to the user: the bundle path and `docs/spike/restart-checklist.md`. Ask before installing; installing quits the running cthux.

---

## Later plans

- **Structured layout** (user request, 2026-12-22): a tidy top-down tree, elbow connectors with labels, and a legend. Ask the user whether it should be an "arrange" button or automatic.
- **Workspace management:** move sessions between workspaces; rename and delete workspaces.
- **Verify with real sessions:** a busy receiver's read marks, and hand-typed `claude --resume` keeping the name (from Plan 3).
