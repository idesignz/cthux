# cthux Plan 1 — Foundation & Terminal Sign-off Build

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Mac test build where the user types in real Claude and shell sessions that survive app quits and service restarts. It exists so the user can judge the terminal feel for a day before any canvas work (design §8.4).

**Architecture:** Each session's PTY is owned by a small detached `cthux-holder` process. `rlyehd` manages sessions, receives Claude hook events and keeps state, using JSON lines over a Unix socket. The Tauri app talks to `rlyehd` for control and connects **directly** to each holder for terminal bytes. There's no extra hop on the typing path. The UI is React plus ghostty-web, with xterm.js as a switchable fallback.

**Tech Stack:** Rust (stable, via rustup) · tokio · portable-pty · serde/serde_json · Tauri 2.13 · React + TypeScript + Vite · ghostty-web 0.4.0 · @xterm/xterm 6 · vitest.

**Spec:** `docs/superpowers/specs/2026-12-16-cthux-v1-design.md` (read it first; this plan argues from it).

**Scope of this plan:** §8.4 spike, session holders, service core, Claude adapter (state and IDs only), and a minimal two-pane app. **Not in this plan:** canvas, edges, workspaces, messages on edges, the `claude` wrapper for typing it by hand, reboot restore, and the launchd agent. Those come in later plans, written after the user signs off (see the end of this document).

## Global Constraints

- macOS only (arm64 dev machine, macOS 26). Claude Code CLI ≥ 2.1.224 (local: 2.1.348).
- **Every app shortcut uses ⌘. No bare-key app shortcuts. Esc always goes to the terminal. ⌥ types characters (German layout: `@ [ ] { } | ~`); it is never Meta.**
- **Never edit the user's `~/.claude/settings.json`** or any of their Claude config. cthux injects hooks with `claude --settings <file>` per session.
- Claude-specific code lives only in `crates/rlyehd/src/agent/claude.rs` and the generated files it writes.
- Session names match `^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$` and are **unique across all sessions** (design §7.3.7). Names reach a shell only through environment variables, never interpolated into a command string.
- Sessions survive app quit or crash and `rlyehd` restart or upgrade. Only a holder's child exiting ends a session.
- The holder wire protocol is **v1 and frozen**: later changes may only add frame kinds. Old holders must keep working with new `rlyehd`/app builds.
- State and runtime root is `$CTHUX_HOME`, defaulting to `~/.local/state/cthux`. Unix socket paths must be ≤ 103 bytes.
- Palette: background `#0f3b3a`, accent `#39ff9f`, text `#ece6d6`, "needs you" amber `#ffb347`.
- UI copy uses plain words (session, terminal, needs you). The mythos names are only for binaries and config (`rlyehd`, `necronomicon.toml`).
- `cthux-hook` prints **nothing** to stdout or stderr and always exits 0, because hook stdout can be injected into Claude's context.

## Review Focus

1. **A hostile or odd session name** (`a'b; rm -rf ~`, spaces, emoji, 41 chars) must be refused before anything spawns. Validation is enforced in `rlyehd`, not only the UI, and a valid name never gets interpolated into shell code. Tests: Task 2 `validate_name_*`, Task 4 `create_rejects_invalid_name_without_spawning`.
2. **rlyehd is down or slow while Claude fires hooks.** Claude must not stall: `cthux-hook` returns in < 600 ms with empty output. Test: Task 5 `hook_exits_fast_and_silent_without_rlyehd`.
3. **A client that stops reading while the child floods output** (`cat` of a 50 MB file). The child must never block and holder memory stays bounded; the slow client is dropped and can reattach. Test: Task 3 `slow_client_is_dropped_child_never_blocks`.
4. **The user grants a permission and a long tool runs.** The card must not keep saying "needs you" for minutes. Typing into a needs-you session moves it to working. Test: Task 5 `input_seen_clears_needs_you`.
5. **A child exits while rlyehd is down.** On restart, rlyehd removes that session (from the exit file) and doesn't show a ghost. Test: Task 4 `restart_removes_session_whose_child_exited_while_down`.

---

## File Structure

```
Cargo.toml                         workspace: crates/*, app/src-tauri
rust-toolchain.toml                channel = "stable"
scripts/check.sh                   runs every test suite; the one command for "is it green"
spike/claude/                      Task 1 scripts (hook logger, PTY driver, settings)
docs/spike/claude-facts.md         Task 1 findings (source of truth for the Claude adapter)
docs/spike/terminal-signoff.md     Task 7 checklist + measurements
crates/cthux-proto/src/
  lib.rs                           re-exports
  frame.rs                         binary frame codec (holder data plane)
  control.rs                       JSON-lines control types (app/hook ↔ rlyehd)
  paths.rs                         $CTHUX_HOME layout, socket-length check
  names.rs                         id generation, name validation
crates/cthux-holder/src/
  main.rs                          CLI, signals, startup/shutdown
  ring.rs                          bounded output ring
  pty.rs                           spawn child in PTY, resize, SIGWINCH
  server.rs                        socket accept, per-client queues, fan-out
crates/rlyehd/src/
  main.rs                          startup, lock, bin install, accept loop
  registry.rs                      live sessions, discovery, removal
  spawn.rs                         detached holder spawn + readiness wait
  api.rs                           control request handling, event broadcast
  store.rs                         atomic store.json
  agent/mod.rs                     AgentAdapter trait, LaunchCtx/LaunchSpec/HookOutcome
  agent/shell.rs                   Shell adapter
  agent/claude.rs                  Claude adapter (only Claude-aware file)
crates/rlyehd/assets/launch-claude.zsh
crates/rlyehd/tests/fixtures/hooks/*.json   real hook payloads captured in Task 1
crates/cthux-hook/src/main.rs      stdin JSON → rlyehd, silent
app/                               Tauri + Vite + React
  src-tauri/src/{main.rs,rlyeh_client.rs,term_bridge.rs,ghostty_config.rs}
  ui/src/{main.tsx,App.tsx,protocol.ts,sessions.ts,Sidebar.tsx,Panes.tsx,TerminalView.tsx,
          keymap.ts,names.ts,NewSessionDialog.tsx,engine.ts,theme.css}
  ui/src/debug/Stress.tsx          Task 7 stress view
```

---

### Task 1: Spike: verify the Claude facts the design depends on

Exploratory: there's no TDD here, and the deliverable is the findings doc plus fixtures. It covers design §8.4 items 1–3, plus exit codes, messaging scope and hook payload shapes. **Stop and ask the user** if F1 fails, because the fallback would touch their Claude config.

**Files:**
- Create: `spike/claude/log-hook.sh`: appends `{"ts":…, "stdin":<raw JSON>}` as one line to `$SPIKE_LOG`, prints nothing, exits 0.
- Create: `spike/claude/settings.json`: registers `log-hook.sh` for `SessionStart, UserPromptSubmit, PreToolUse (matcher SendMessage), PostToolUse, PermissionRequest, Notification, Stop, StopFailure, SessionEnd, CwdChanged, Elicitation`.
- Create: `spike/claude/drive.py`: `python3 -I drive.py --cwd DIR --send-after SECONDS TEXT … -- <argv>` runs argv in a PTY (stdlib `pty`), types each TEXT followed by `\r` after its delay, mirrors output to a log, and prints the child's exit code.
- Create: `docs/spike/claude-facts.md`
- Create: `crates/rlyehd/tests/fixtures/hooks/<event>.json`: one real captured payload per event above (redact prompt text to `"<redacted>"`).

**Interfaces:**
- Produces: `docs/spike/claude-facts.md` with a table `Fact | Result (yes/no + evidence) | Consequence for the adapter`. Also the exact working `settings.json` hook shape and the real JSON field names (`hook_event_name`, `session_id`, `notification_type` or whatever the real names are) that Task 5 uses.

- [ ] **Step 1:** Write the three spike files above.
- [ ] **Step 2: F1, hooks from `--settings` load and merge.** In a temp dir, create a project `.claude/settings.json` with one `SessionStart` hook that writes `project-hook-ran`. Run `claude -p --settings spike/claude/settings.json "say ok"` there. Expected: the log has `SessionStart`/`Stop` entries **and** `project-hook-ran` exists. If either is missing: **stop, write up the result, ask the user.**
- [ ] **Step 3: F6, payload shapes and state signals.** Use `drive.py` to run an interactive `claude --name spike-a --settings …`. The first interactive run in a new folder shows the folder-trust prompt, so answer it, and note in the findings that cthux-created sessions in new folders will hit it too (that's a "needs you" case). and send a prompt that needs a permission (e.g. "create file x.txt with hi"), then wait. Record: does `PermissionRequest` fire immediately? Which `Notification` types fire, and after how long? Does `Stop` fire at turn end? Does `CwdChanged` fire when Claude `cd`s via Bash? Save one payload per event as a fixture.
- [ ] **Step 4: F2 and F5, observing messages and name scope.** Keep `spike-a` running in folder A. From folder B, run `claude -p --settings … --allowedTools SendMessage,ListAgents "List agents, then send 'ping from b' to spike-a"`. Record: is `spike-a` listed from another folder (names machine-wide → design §7.3.7 holds)? Does `PreToolUse` with matcher `SendMessage` fire, and which `tool_input` fields carry recipient and text? Did `spike-a` receive it?
- [ ] **Step 5: F3, resume keeps the name.** Note `spike-a`'s `session_id`, exit it, then run `claude --resume <id> --name spike-a` via `drive.py`. From another session, check that `ListAgents` shows `spike-a` and that a message reaches it.
- [ ] **Step 6: F4, exit codes.** With `drive.py`, type `/exit` in a session and record the exit code (expected 0). Then start one and `kill -9` it and record the code. This decides the launch script in Task 5.
- [ ] **Step 7:** Write `docs/spike/claude-facts.md` (every fact: result, evidence path, consequence). Commit.

```bash
git add spike/claude docs/spike/claude-facts.md crates/rlyehd/tests/fixtures/hooks
git commit -m "spike: verify Claude hooks, messaging, resume and exit codes"
```

---

### Task 2: `cthux-proto`: frames, control types, paths, names

Includes the toolchain setup: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y`, plus the workspace `Cargo.toml`, `rust-toolchain.toml`, and `scripts/check.sh` (runs `cargo test --workspace` now; Task 6 adds the UI tests).

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `scripts/check.sh`, `crates/cthux-proto/{Cargo.toml,src/*.rs}`
- Test: `crates/cthux-proto/tests/proto.rs`

**Interfaces — Produces:**
```rust
// frame.rs: wire = [kind: u8][len: u32 BE][payload]
pub const HOLDER_PROTO_VERSION: u16 = 1;
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
#[repr(u8)] pub enum FrameKind { Hello = 1, Attach = 2, Input = 3, Resize = 4, Replay = 5, Output = 6, Exited = 7, Error = 8 }
pub struct Frame { pub kind: FrameKind, pub payload: Vec<u8> }
pub fn encode(frame: &Frame, out: &mut Vec<u8>);
pub struct FrameDecoder;  // fn new() -> Self; fn push(&mut self, &[u8]); fn next_frame(&mut self) -> Result<Option<Frame>, ProtoError>
pub struct Size { pub cols: u16, pub rows: u16 }               // Attach/Resize payload: cols u16 BE, rows u16 BE
pub fn size_payload(s: Size) -> Vec<u8>;  pub fn parse_size(p: &[u8]) -> Result<Size, ProtoError>;
pub fn hello_payload() -> Vec<u8>;        pub fn parse_hello(p: &[u8]) -> Result<u16, ProtoError>; // u16 BE version
pub fn exited_payload(code: i32) -> Vec<u8>; pub fn parse_exited(p: &[u8]) -> Result<i32, ProtoError>; // i32 BE; signal n → -n

// control.rs: one JSON object per line
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request { List, Create { name: String, agent: Agent, cwd: PathBuf }, Subscribe,
                   InputSeen { id: String }, Hook { id: String, payload: serde_json::Value } }
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response { Sessions { sessions: Vec<SessionInfo> }, Created { session: SessionInfo }, Ok,
                    Error { code: ErrorCode, message: String, suggestion: Option<String> } }
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event { SessionAdded { session: SessionInfo }, SessionRemoved { id: String },
                 StateChanged { id: String, state: SessionState } }
pub struct SessionInfo { pub id: String, pub name: String, pub agent: Agent, pub cwd: PathBuf,
                         pub state: SessionState, pub socket: PathBuf, pub agent_session_id: Option<String> }
#[serde(rename_all = "snake_case")] pub enum Agent { Claude, Shell }
#[serde(rename_all = "snake_case")] pub enum SessionState { Working, NeedsYou, Idle, Unknown }
#[serde(rename_all = "snake_case")] pub enum ErrorCode { NameTaken, NameInvalid, CwdMissing, SpawnFailed, BadRequest }
pub struct HolderMeta { pub id: String, pub name: String, pub agent: Agent, pub cwd: PathBuf,
                        pub holder_pid: u32, pub child_pid: u32, pub created_at: String /*RFC3339*/, pub proto: u16 }

// paths.rs: a value, not globals, so tests never race on env vars.
// Later tasks write `holder_socket(id)` etc. as shorthand for `layout.holder_socket(id)`.
pub struct Layout { pub home: PathBuf }
impl Layout {
    pub fn from_env() -> Layout;              // $CTHUX_HOME or ~/.local/state/cthux
    pub fn run_dir(&self) -> PathBuf;               // home/run
    pub fn holder_socket(&self, id: &str) -> PathBuf; // run/<id>.sock
    pub fn holder_meta(&self, id: &str) -> PathBuf;   // run/<id>.json
    pub fn holder_exit(&self, id: &str) -> PathBuf;   // run/<id>.exit.json  {"code": i32}
    pub fn control_socket(&self) -> PathBuf;        // home/rlyehd.sock
    pub fn store_file(&self) -> PathBuf;            // home/store.json
    pub fn bin_dir(&self) -> PathBuf;               // home/bin
    pub fn session_dir(&self, id: &str) -> PathBuf; // home/sessions/<id>
}
pub const MAX_SOCKET_PATH: usize = 103;
pub fn check_socket_path(p: &Path) -> Result<(), ProtoError>;

// names.rs
pub fn new_session_id() -> String;            // 8 lowercase hex chars
pub fn validate_name(name: &str) -> Result<(), ProtoError>; // ^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$
pub fn suggest_name(taken: &[&str], wanted: &str) -> String; // "issue-1" → "issue-1-2", "-3", … first free
```

- [ ] **Step 1: Write failing tests** in `tests/proto.rs`:
  - `frame_roundtrip_all_kinds`: encode every kind with payloads `[]`, `[0xff]`, and 1 MiB of bytes; decode equals input.
  - `decoder_handles_split_and_coalesced_reads`: three frames fed one byte at a time, then all at once, give the same three frames.
  - `decoder_rejects_oversize_frame`: header with len `MAX_FRAME + 1` → `Err`.
  - `size_hello_exited_payloads_roundtrip`: `Size{cols:200,rows:50}`, version 1, codes `0, 1, -9`.
  - `control_json_shapes`: `Request::Create{name:"issue-1",agent:Agent::Claude,cwd:"/tmp".into()}` serializes to exactly `{"op":"create","name":"issue-1","agent":"claude","cwd":"/tmp"}`; `Event::StateChanged{id:"ab12cd34",state:SessionState::NeedsYou}` → `{"type":"state_changed","id":"ab12cd34","state":"needs_you"}`.
  - `validate_name_accepts`: `main`, `issue-1`, `a.b_c-9`, a 40-char name.
  - `validate_name_rejects`: `""`, `-x`, `a b`, `a'b; rm -rf ~`, `ü`, `🐙`, a 41-char name.
  - `suggest_name_finds_first_free`: taken `["issue-1","issue-1-2"]`, wanted `issue-1` → `issue-1-3`.
  - `socket_path_limit`: `Layout{home: <a 90-char path>}.holder_socket("ab12cd34")` → `check_socket_path` gives `Err`; with `Layout{home:"/tmp/c".into()}` → `Ok`.
  - `session_ids_are_8_hex`: 1000 ids all match `^[0-9a-f]{8}$` and are unique.
- [ ] **Step 2:** `cargo test -p cthux-proto` → FAIL (doesn't compile).
- [ ] **Step 3:** Implement the interfaces above.
- [ ] **Step 4:** `scripts/check.sh` → all pass.
- [ ] **Step 5: Commit** `feat(proto): frame codec, control types, paths, names`.

---

### Task 3: `cthux-holder`: one detached process per session

**Files:**
- Create: `crates/cthux-holder/{Cargo.toml,src/main.rs,src/ring.rs,src/pty.rs,src/server.rs}`
- Test: `crates/cthux-holder/tests/holder.rs` (spawns the built binary; tests set `CTHUX_HOME` to a short temp dir like `/tmp/cxt-XXXX`)

**Interfaces:**
- Consumes: everything in `cthux-proto` (`frame`, `paths`, `HolderMeta`).
- Produces, CLI: `cthux-holder --id <id> --name <name> --agent <claude|shell> --cwd <dir> [--ring-bytes <n, default 4194304>] -- <program> [args…]`
  - Startup: `check_socket_path` → bind `holder_socket(id)` → spawn the child in a PTY at 80×24 in `cwd`. Child env = inherited + `CTHUX_SESSION_ID=<id>`, `CTHUX_NAME=<name>`, `CTHUX_HOME`, `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=cthux`. Then write `holder_meta(id)` atomically (tmp + rename). Ignores SIGHUP and SIGPIPE.
  - Per connection: the client sends `Hello(v)` and the holder answers `Hello(1)`. A client that never sends `Attach` is a **watcher**: it only receives `Exited`. `Attach(size)` → resize PTY, send `Replay(ring)`, then stream `Output`, and always send SIGWINCH to the child's foreground process group so TUIs redraw. `Input(bytes)` → PTY. `Resize(size)` → PTY (last writer wins).
  - Each client has an outgoing queue capped at 8 MiB. Over the cap, that client is disconnected and the child is never blocked.
  - Child exit: write `holder_exit(id)` = `{"code": n}` (signal → `-sig`), send `Exited(n)` to every client, delete socket + meta, exit 0.
  - A malformed frame from a client → send `Error(<utf-8 message>)` to that client and disconnect it. The holder always answers `Hello(1)`, whatever version the client sends; the client adapts.
- Produces, `ring.rs`: `pub struct Ring` with `fn new(cap: usize) -> Self`, `fn push(&mut self, &[u8])`, `fn snapshot(&self) -> Vec<u8>`. Once the ring has wrapped, the snapshot starts after the first `\n` past the cut, so a replay never starts mid-escape-sequence.

- [ ] **Step 1: Write failing tests:**
  - `ring_keeps_latest_bytes`: cap 10; push `"aaaa\nbbbb\ncccc\n"` → snapshot `"cccc\n"`. Below cap: snapshot equals all bytes.
  - `attach_replays_then_streams`: holder runs `/bin/sh -c 'echo first; cat'`; attach → `Replay` contains `first`; send `Input("ping\n")` → an `Output` containing `ping` arrives.
  - `resize_reaches_child`: holder runs `/bin/sh -c 'sleep 0.3; stty size; sleep 5'`; attach at 120×40 → output contains `40 120`.
  - `two_clients_both_receive_output`: two attached clients both see `Input` echoed by `cat`.
  - `reattach_gets_replay`: attach, send `echo marker-1`, disconnect, reattach → `Replay` contains `marker-1`.
  - `bytes_pass_through_unmodified`: child prints `printf '\xc3'; sleep 0.2; printf '\xbc\n'` (ü split across writes) → concatenated output bytes contain `c3 bc 0a`.
  - `slow_client_is_dropped_child_never_blocks` *(Review Focus 3)*: one client attaches and never reads; the child runs `head -c 52428800 /dev/zero | base64`; the child exits within 20 s, `holder_exit` code is 0, and the holder's RSS (`ps -o rss=`) stays < 100 MB.
  - `exit_writes_code_and_cleans_up`: child `sh -c 'exit 3'` → watcher receives `Exited(3)`; exit file says `{"code":3}`; socket and meta are gone.
  - `survives_parent_exit`: an intermediate `sh -c 'cthux-holder … -- sleep 30 & exit'`, spawned with `setsid` by the test, exits. The holder socket still answers `Hello` 1 s later.
- [ ] **Step 2:** `cargo test -p cthux-holder` → FAIL.
- [ ] **Step 3:** Implement with `portable-pty` (PTY + resize), tokio `UnixListener`, and one bounded `mpsc` per client. Get the foreground process group for SIGWINCH via `tcgetpgrp` on the PTY master (libc).
- [ ] **Step 4:** `scripts/check.sh` → pass.
- [ ] **Step 5: Commit** `feat(holder): detached PTY holder with replay, fan-out, exit file`.

---

### Task 4: `rlyehd` core: sessions, discovery, control API, store

**Files:**
- Create: `crates/rlyehd/{Cargo.toml,src/main.rs,src/registry.rs,src/spawn.rs,src/api.rs,src/store.rs,src/agent/mod.rs,src/agent/shell.rs}`
- Test: `crates/rlyehd/tests/service.rs` (starts the built `rlyehd` with a temp `CTHUX_HOME`, talks JSON lines to `control_socket()`)

**Interfaces:**
- Consumes: `cthux-proto` (all), the `cthux-holder` binary (located next to the `rlyehd` executable, or `$CTHUX_HOLDER_BIN`).
- Produces, `agent/mod.rs` (the agent-agnostic seam; Task 5 adds Claude):
  ```rust
  pub struct LaunchCtx { pub id: String, pub name: String, pub cwd: PathBuf, pub session_dir: PathBuf, pub bin_dir: PathBuf, pub shell: PathBuf }
  pub struct LaunchSpec { pub program: PathBuf, pub args: Vec<String>, pub env: Vec<(String, String)> }
  pub struct HookOutcome { pub state: Option<SessionState>, pub agent_session_id: Option<String> }
  pub trait AgentAdapter: Send + Sync {
      fn kind(&self) -> Agent;
      fn launch(&self, ctx: &LaunchCtx) -> anyhow::Result<LaunchSpec>;
      fn on_hook(&self, current: SessionState, payload: &serde_json::Value) -> HookOutcome;
  }
  pub fn adapter_for(agent: Agent) -> &'static dyn AgentAdapter;
  ```
  The Shell adapter launches `[$SHELL (default /bin/zsh), "-l", "-i"]` and `on_hook` returns nothing.
- Produces, behavior:
  - Startup: create dirs; take an exclusive `flock` on `home/rlyehd.lock` (a second instance exits 0 with "already running"); bind `control_socket()`; **discover**: for each `run/*.json` meta, connect and `Hello`. If alive → register it, and open a watcher connection whose EOF triggers removal. If dead and an exit file exists → drop it and delete the files. Stale → delete the files. Entries in `store.json` with no live holder are dropped (reboot restore is a later plan).
  - `Create`: `validate_name` → `NameInvalid`. Name already live → `NameTaken` with `suggestion = suggest_name(…)`. `cwd` not a dir → `CwdMissing`. Then `new_session_id`, `session_dir`, `adapter.launch`. Spawn `cthux-holder` detached (`setsid` in `pre_exec`, stdio null), wait ≤ 3 s for its socket to answer `Hello` → `SpawnFailed` otherwise. Register, persist, broadcast `SessionAdded`, respond `Created`. Initial state: `Unknown` for Claude, `Idle` for Shell.
  - Holder EOF → read the exit file → remove the session, persist, broadcast `SessionRemoved`. (Removing on every exit matches design §7.3. Crash-to-shell is handled inside the launch script in Task 5, so the holder doesn't exit in that case.)
  - `Subscribe`: the connection gets `Event` lines from then on. `List` → `Sessions`. `Hook` / `InputSeen` → Task 5.
  - `store.json`: `{ "sessions": [ { id, name, agent, cwd, state, agent_session_id } ] }`, written atomically on every change.

- [ ] **Step 1: Write failing tests:**
  - `create_list_and_event`: subscribe; `Create{name:"s1",agent:Shell,cwd:"/tmp"}` → `Created`; the subscriber sees `SessionAdded` with `name:"s1"`; `List` includes it; the `socket` path answers `Hello`.
  - `create_rejects_invalid_name_without_spawning` *(Review Focus 1)*: name `a'b; rm -rf ~` → `Error{code:"name_invalid"}`; `run/` stays empty.
  - `duplicate_name_gets_suggestion`: create `issue-1` twice → second returns `name_taken` with `suggestion:"issue-1-2"`.
  - `missing_cwd_is_reported`: cwd `/nope` → `cwd_missing`.
  - `exit_removes_session`: create a Shell session, attach via the holder socket, send `Input("exit\n")` → the subscriber sees `SessionRemoved`; `List` is empty.
  - `sessions_survive_rlyehd_restart`: create `s1`, send `Input("echo before-restart\n")`, kill rlyehd (SIGKILL), start it again → `List` has `s1` with the same id; attach → `Replay` contains `before-restart`.
  - `restart_removes_session_whose_child_exited_while_down` *(Review Focus 5)*: create `s1`, kill rlyehd, make the child exit (attach to the holder directly and send `exit\n`), start rlyehd → `List` is empty and `run/` holds no files for that id.
  - `second_instance_exits`: starting a second rlyehd exits 0 within 1 s; the first still answers `List`.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement. Use a single tokio runtime and a `broadcast` channel for events. Hold the registry behind a `Mutex`.
- [ ] **Step 4:** `scripts/check.sh` → pass.
- [ ] **Step 5: Commit** `feat(rlyehd): session registry, holder discovery, control API, store`.

---

### Task 5: Claude adapter, `cthux-hook`, launch script, state machine

Take the field names and hook-config shape from `docs/spike/claude-facts.md` (Task 1), not from memory.

**Files:**
- Create: `crates/rlyehd/src/agent/claude.rs`, `crates/rlyehd/assets/launch-claude.zsh`, `crates/cthux-hook/{Cargo.toml,src/main.rs}`
- Modify: `crates/rlyehd/src/agent/mod.rs` (register Claude), `crates/rlyehd/src/api.rs` (`Hook`, `InputSeen`), `crates/rlyehd/src/main.rs` (install bin files on startup)
- Test: `crates/rlyehd/tests/claude.rs`, `crates/cthux-hook/tests/hook.rs`

**Interfaces:**
- Consumes: `AgentAdapter` (Task 4), the fixtures from Task 1.
- Produces:
  - On startup, `rlyehd` installs `bin_dir()/cthux-hook` (copied from next to its own executable when the content differs) and `bin_dir()/launch-claude.zsh` (embedded with `include_str!`). Settings files always reference these stable paths, so rebuilding or moving the app never breaks hooks in running sessions.
  - `ClaudeAdapter::launch` writes `session_dir/claude-settings.json` (the hook shape verified in Task 1; every event points to `bin_dir/cthux-hook`). It returns `program = $SHELL`, `args = ["-l", "-i", "-c", ". \"$CTHUX_LAUNCH\""]`, and `env = [CTHUX_LAUNCH=bin_dir/launch-claude.zsh, CTHUX_CLAUDE_SETTINGS=<file>]`. The name reaches Claude only through `$CTHUX_NAME`, set by the holder.
  - `launch-claude.zsh`:
    ```zsh
    claude --name "$CTHUX_NAME" --settings "$CTHUX_CLAUDE_SETTINGS"
    rc=$?
    (( rc == 0 )) && exit 0            # clean /exit → holder exits → node removed (design §7.3)
    print -r -- "[cthux] claude exited with code $rc, you're in a shell now"
    exec "$SHELL" -l -i                # crash → node stays, drops to shell
    ```
    Adjust the `rc == 0` test if Task 1 F4 shows `/exit` returns something else.
  - `ClaudeAdapter::on_hook(current, payload) -> HookOutcome`, mapped by event name:

    | Event | New state |
    |---|---|
    | SessionStart | Idle (+ `agent_session_id` = payload `session_id`) |
    | UserPromptSubmit, PostToolUse | Working |
    | PermissionRequest, Elicitation | NeedsYou |
    | Notification: permission type | NeedsYou |
    | Notification: idle type | Idle |
    | Notification: other types | unchanged |
    | Stop, StopFailure | Idle |
    | Anything else | unchanged |
  - `InputSeen{id}`: if the state is `NeedsYou` → `Working`; otherwise unchanged.
  - `cthux-hook`: reads stdin (cap 1 MiB) and `CTHUX_SESSION_ID` (missing → exit 0). It connects to `control_socket()` with a 300 ms timeout, writes one line `{"op":"hook","id":…,"payload":<stdin JSON>}`, and closes. It never reads a reply, never prints, and always exits 0.

- [ ] **Step 1: Write failing tests:**
  - `hook_states_from_fixtures`: feeding each fixture from `tests/fixtures/hooks/` through `on_hook` gives the table above. `SessionStart` returns the fixture's `session_id`.
  - `realistic_sequence`: `SessionStart → UserPromptSubmit → PermissionRequest → PostToolUse → Stop` gives `Idle → Working → NeedsYou → Working → Idle`.
  - `input_seen_clears_needs_you` *(Review Focus 4)*: state `NeedsYou` + `InputSeen` → `Working`; state `Idle` + `InputSeen` → `Idle`.
  - `settings_file_matches_spike_shape`: the generated `claude-settings.json` parses, has an entry for every event in the table, and every command equals `bin_dir/cthux-hook`.
  - `hook_exits_fast_and_silent_without_rlyehd` *(Review Focus 2)*: with no rlyehd, `echo '{"a":1}' | CTHUX_SESSION_ID=x cthux-hook` exits 0 in < 600 ms with empty stdout and stderr.
  - `hook_forwards_one_line`: a fake listener on `control_socket()` receives exactly `{"op":"hook","id":"x","payload":{"a":1}}\n`.
  - `hook_event_updates_state_end_to_end`: start rlyehd with `PATH=<stubdir>:$PATH`, where `<stubdir>/claude` is `sleep 30`. `Create{agent:Claude}`, then send `Hook{id, payload: <PermissionRequest fixture>}` over the control socket → the subscriber sees `StateChanged{state:"needs_you"}`.
  - `launch_script_rules`: run `launch-claude.zsh` with `claude` stubbed on PATH and `SHELL` pointing to a stub that prints `shell-started` and exits 0. With the stub `claude` doing `exit 0` → the script exits 0 and `shell-started` is absent. With `exit 1` → the output contains `[cthux] claude exited with code 1` and `shell-started`.
- [ ] **Step 2:** `cargo test -p rlyehd -p cthux-hook` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Manual check: through the control socket, create `Create{name:"probe",agent:Claude,cwd:<repo>}`, attach with a tiny test client, and type a prompt that needs a permission. Expected events: `Idle → Working → NeedsYou`. Then `/exit` → `SessionRemoved`.
- [ ] **Step 5:** `scripts/check.sh` → pass. **Commit** `feat(claude): hook-driven state, launch script, cthux-hook`.

---

### Task 6: The app: Tauri shell, sidebar, two panes, new-session dialog, keymap

**Files:**
- Create: `app/` via the Tauri 2 + Vite + React-TS template (Rust package name `cthux-app`), then `app/src-tauri/src/{rlyeh_client.rs,term_bridge.rs,ghostty_config.rs}`, the `app/ui/src/*` files listed in File Structure, and `app/ui/src/protocol.ts`, a TypeScript mirror of `control.rs` with the same snake_case values.
- Modify: `scripts/check.sh` (add `npm --prefix app test` and `cargo test -p cthux-app`)
- Test: `app/ui/src/*.test.ts`, `app/src-tauri/src/ghostty_config.rs` (unit tests)

**Interfaces:**
- Consumes: control types (Task 2), the holder protocol (Task 3), the running `rlyehd` (Tasks 4–5).
- Produces, Tauri commands (Rust → JS):
  - `list_sessions() -> Vec<SessionInfo>`
  - `create_session(name: String, agent: Agent, cwd: String) -> Result<SessionInfo, CreateError{code, message, suggestion}>`
  - `subscribe(on_event: Channel<Event>)`
  - `attach(id: String, cols: u16, rows: u16, on_bytes: Channel<InvokeResponseBody>) -> u64` (handle). Terminal bytes are sent as **raw binary** channel messages, never as JSON number arrays.
  - `term_input(handle: u64, data: String)` · `term_resize(handle: u64, cols: u16, rows: u16)` · `detach(handle: u64)`
  - `input_seen(id: String)`, which the UI calls on the first keystroke into a `needs_you` session.
  - `term_style() -> TermStyle { font_family: Option<String>, font_size: Option<f32>, background: Option<String>, foreground: Option<String> }`, from `~/.config/ghostty/config` when present. It reads the keys `font-family`, `font-size`, `background` and `foreground`, so cthux looks like the user's current terminal.
  - `rlyeh_client` starts `rlyehd` if `control_socket()` doesn't answer. The binaries are bundled as Tauri `externalBin` sidecars (`rlyehd`, `cthux-holder`, `cthux-hook`).
- Produces, UI:
  - `names.ts`: `export const NAME_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$/` (the same pattern as `validate_name`) and `validateName(s): string | null` (an error message or null).
  - `keymap.ts`: `type KeyLike = { key: string; code: string; metaKey: boolean; altKey: boolean; ctrlKey: boolean; shiftKey: boolean }` and `type AppAction = 'new-session' | 'focus-pane-1' | 'focus-pane-2' | 'toggle-split' | 'copy' | 'paste'`. `classifyKey(e: KeyLike): { kind: 'app'; action: AppAction } | { kind: 'terminal' }`. It's wired with `attachCustomKeyEventHandler`, where an app key returns `false` so the terminal ignores it.
  - Bindings: ⌘T new-session · ⌘1 / ⌘2 focus pane · ⌘\ toggle second pane · ⌘C copy the selection (if there's no selection, pass to the terminal) · ⌘V paste via `term.paste()`. Everything without ⌘ goes to the terminal.
  - `engine.ts`: `createTerminal(engine: 'ghostty' | 'xterm', opts) → Terminal` (same API). The choice persists in `localStorage['cthux.engine']`, defaults to `ghostty`, and is switched from the sidebar footer. xterm.js is created with `macOptionIsMeta: false`.
  - `sessions.ts`: `reduce(state: SessionInfo[], ev: Event): SessionInfo[]`.
  - The sidebar lists sessions with a state dot (working = green `#39ff9f`, needs you = amber `#ffb347` with a glow, idle = dim) and the agent label. Clicking a session shows it in the focused pane.
  - The new-session dialog (⌘T) has Name (validated live; on `name_taken`, it shows the suggestion as a one-click fill), Agent (Claude | Shell, default Claude), and Folder (default: the last used folder, else `$HOME`).

- [ ] **Step 1: Write failing tests:**
  - `keymap.test.ts`:
    - `Escape` → terminal.
    - `{key:'@', code:'KeyL', altKey:true}` → terminal (German ⌥L).
    - `{key:'t', metaKey:true}` → new-session.
    - `{key:'1', metaKey:true}` → focus-pane-1.
    - `{key:'c', ctrlKey:true}` → terminal.
    - `{key:'t'}` → terminal.
    - `{key:'\\', metaKey:true}` → toggle-split.
  - `names.test.ts`: the same accept/reject lists as Task 2's `validate_name_*`.
  - `sessions.test.ts`: `SessionAdded` → appended; `StateChanged` → only that session changes; `SessionRemoved` → gone; an unknown id leaves the state unchanged.
  - `ghostty_config.rs`: parse `font-family = "JetBrains Mono"\nfont-size = 14\n# c\nbackground = 1e1e2e\n` → `font_family: Some("JetBrains Mono")`, `font_size: Some(14.0)`, `background: Some("#1e1e2e")`. A missing file gives all `None`.
- [ ] **Step 2:** `npm --prefix app test` and `cargo test -p cthux-app` → FAIL.
- [ ] **Step 3:** Implement the commands, bridge and UI. `TerminalView` uses `FitAddon`, calls `term_resize` on fit, and calls `detach` on unmount.
- [ ] **Step 4:** `scripts/check.sh` → pass.
- [ ] **Step 5: Smoke check:** `npm --prefix app run tauri dev`.
  - ⌘T → create Shell `s1` and type `echo hi`.
  - ⌘T → create Claude `c1` and send it a prompt that needs a permission. The `c1` dot turns amber.
  - Quit the app (⌘Q) and relaunch it. `s1` and `c1` are still there, with their output replayed.
  - Take screenshots with `screencapture` and attach them to the task report.
- [ ] **Step 6: Commit** `feat(app): two-pane test app with live sessions and state`.

---

### Task 7: Stress check and the sign-off build

**Files:**
- Create: `app/ui/src/debug/Stress.tsx` (route `#stress`), `docs/spike/terminal-signoff.md`

**Interfaces:**
- Consumes: Task 6 commands.
- Produces:
  - `#stress` opens 6 Shell sessions, each running `while :; do head -c 2000 /dev/urandom | base64; sleep 0.05; done`. It renders them in a 3×2 grid under CSS `transform: scale(0.75)` and shows FPS (rAF over 10 s) plus input latency: the time from a `term_input` of `x` into a seventh `cat` session to its echo, measured 50 times, giving the median and p95. It runs once per engine.
  - `terminal-signoff.md`: the measurements table (engine × FPS × median/p95 echo latency) and the user's checklist. The checklist covers:
    - typing feel against cmux
    - Claude TUI rendering and colors
    - mouse selection plus ⌘C/⌘V
    - scrollback
    - ⌥ characters `@ [ ] { } | ~` on the German layout
    - dead keys (`^`, `´`) and umlauts
    - Esc / Esc-Esc in Claude
    - window resize
    - ⌘Q, reopen → sessions still live
    - `pkill rlyehd`, then use the app → sessions still live
    - `/exit` removes the Claude session

    It also has a "Known gaps in this build" section: no canvas, no workspaces, a reboot loses sessions, and typing `claude` by hand isn't tracked.

- [ ] **Step 1:** Build `#stress`, run it for both engines, and record the numbers in `terminal-signoff.md`. **Decision rule:** if ghostty-web's median echo latency is > 2× xterm.js's, or its FPS is < 30 while xterm.js is ≥ 50, make xterm.js the default and say so in the doc.
- [ ] **Step 2:** `npm --prefix app run tauri build`, then copy `cthux.app` to `~/Applications/`. Launch it from there and repeat the Task 6 smoke check.
- [ ] **Step 3:** Commit `chore: stress view, sign-off build and checklist`.
- [ ] **Step 4: STOP: user sign-off gate.** Give the user the path to the app and `docs/spike/terminal-signoff.md`, and ask them to use it for a day. The canvas plan doesn't start until they're happy with typing, or until they pick the fallback (xterm.js default, or approach A native, per design §8.4).

---

## Later plans (written after sign-off, from what this plan teaches)

- **Plan 2: Canvas & nodes.** Workspaces sidebar, canvas (React + @xyflow/react), cards, ⌘-click live in place, ⌘↩ full-size with mini-map, ⌘0, drag-edge → name dialog with agent picker and inherited folder (including Claude's cwd via `CwdChanged`), ⌘T root sessions, "needs you" badges and macOS notification, manual "done" mark, persisted positions, children reattaching to the grandparent on removal.
- **Plan 3: Messages & typed-by-hand Claude.** `PreToolUse(SendMessage)` capture (or the transcript fallback, per Task 1), messages on edges with per-edge history and animation, faint lines for messages without an edge, the "latest report" line on cards, and the `claude` wrapper via ZDOTDIR shell integration.
- **Plan 4: Restart restore.** launchd agent for `rlyehd`, reboot restore of the canvas, shells in their last folder with saved scrollback, and Claude via `claude --resume <id> --name <name>` from the folder it started in.
