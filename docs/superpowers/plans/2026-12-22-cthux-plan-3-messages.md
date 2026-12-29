# cthux Plan 3: Messages on Edges & Typed-by-hand Claude

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show the messages Claude sessions send each other on the canvas, and track `claude` wherever it runs in a node, including when it's typed by hand. That means:
- every message between sessions is recorded: on its edge (a pulse runs along it, and a count badge opens the pair's history), or on a faint, short-lived line for a pair with no edge;
- each card shows its latest report (the last message it sent);
- typing `claude` in any zsh session runs it named after the node, with cthux's hooks, and the card follows it;
- shell sessions show working/idle and report their current folder;
- the backlog's Plan 3 items are folded in.

**Architecture:**
- **Observing messages.** The Claude adapter turns two hooks into messages: the sender's `PostToolUse` of `SendMessage`, and the receiver's `UserPromptSubmit` carrying `<cross-session-message from-name=…>`. `rlyehd` keeps one message log: when both ends see the same message, the receiver's sighting only marks the sender's entry as read. The log is saved in `messages.json` and streamed to the app as an upserting `message` event.
- **Shell integration.** Every zsh session starts with `ZDOTDIR` pointing at cthux's `.zshenv`. That file hands `ZDOTDIR` back to the user at once, then installs `precmd`/`preexec` hooks. The hooks report to `rlyehd` through `cthux-hook event shell …` and keep `bin/shim` first on `PATH`.
- **The `claude` wrapper.** `bin/shim/claude` belongs to the Claude adapter. It forces `--name <node>` and adds the shared `--settings`, reports `started claude`, and then `exec`s the real `claude`. When the shell prompt comes back, its `precmd` reports that the shell is running again.
- **What runs in a node.** `SessionInfo.running` records the agent running in a node now. A hook names its agent, and a hook from another agent switches `running`.

**Tech Stack:** as in Plans 1 and 2. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-16-cthux-v1-design.md`: §7.2 (report line), §7.3 (typed-by-hand `claude`, children in the parent's current folder), §7.4 (shell states), §7.5, §8.2 and §8.3. The facts are in `docs/spike/claude-facts.md` (F2, F2b, F4, F5 and the payload fields). The deferred items are in `docs/superpowers/backlog.md` § Plan 3. Plans 1 and 2 describe the existing code.

**The user's decisions (2026-12-22):**
- The card's report line is the **last message the session sent**, on its own line under the activity line.
- The sender side is captured from **`PostToolUse`** instead of the spec's `PreToolUse`. It fires only for sends that went through, and the Claude sessions running now already register it.
- The shell hooks also give shell sessions **working/idle** and their **current folder**.

**My calls (defaults):**
- **History panel.** It opens on the right of the canvas from an edge's ✉ badge, from a click on the edge, or from the ✉ button on a card or live header (that session's history).
- **Faint line.** It shows for **60 s** after the pair's latest message.
- **Pulse.** A dot travels from the sender to the receiver over **1.2 s**.
- **Messages kept.** The last **500** messages, each text up to **16 KiB**.
- **Not done.** The backlog's "names shared with cmux" stays deferred: there is no verified source for Claude's machine-wide list of names.

**Scope.**
- **In:** message capture, the message log and its persistence, edges with pulse and badge, faint lines, the history panel, the report line, `running`, the zsh integration, the `claude` wrapper, shell states and folder, and all backlog § Plan 3 items except names shared with cmux.
- **Not in:**
  - Plan 4: reboot restore and launchd;
  - bash/fish integration: those shells keep working, but without the wrapper or shell states;
  - activity lines for shells (what command is running).

## Global Constraints

- macOS only. Claude Code ≥ 2.1.224.
- **Every app shortcut uses ⌘. No bare-key app shortcuts. Esc always goes to the terminal. ⌥ types characters (German layout `@ [ ] { } | ~`).**
- **Core actions have a visible button or a double-click.** ⌘ shortcuts are extras only. Here that covers opening a history (the ✉ badge and ✉ buttons) and closing it (a "close" button).
- **Protocol stability:**
  - The holder wire protocol v1 stays frozen, and `cthux-holder` is not changed.
  - The control protocol only grows: new requests, responses and events, and new fields with `#[serde(default)]`. `CONTROL_PROTO_VERSION = 3`.
  - A Plan-2 `store.json` loads with no loss.
  - Running Plan-2 Claude sessions keep reporting. Their per-session settings call a bare `cthux-hook` with no arguments, and that call must keep working.
- Claude-specific code lives only in `crates/rlyehd/src/agent/claude.rs` and the files it installs (`assets/launch-claude.zsh`, `assets/claude-shim.zsh`). `cthux-hook`, the zsh integration and the app stay agent-agnostic. The app never special-cases Claude beyond the agent label.
- Never edit the user's Claude config or dotfiles. cthux's files live only under `$CTHUX_HOME/bin/`.
- Palette: `#0f3b3a`, accent `#39ff9f`, text `#ece6d6`, needs-you amber `#ffb347`. UI copy uses plain words (session, message, workspace).
- **The user lives in cthux while this is built.** Every executor follows these rules:
  - Never write under `target/release/`. Bundle with `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`.
  - Never touch `~/.local/state/cthux` in tests. Use a short temp `CTHUX_HOME` (`/tmp/cx…`).
  - Never kill processes by name; only kill pids you started.
  - No osascript or System Events, no screen recording, and no globs over `~/Library`.
  - No foreground app windows (no `tauri dev`). A background smoke run is allowed only via `open -g -n --env CTHUX_HOME=…` with a separate bundle identifier; otherwise run the bundle's `rlyehd` directly.
  - Installing a build means quitting the user's cthux, so ask first.
- `scripts/check.sh` is the one green check (Rust, vitest, tsc and the vite build).
- **Sizes and limits:**
  - card **220×112** (was 92), live node **720×460**, gap **32**;
  - pulse **1.2 s**, faint line **60 s**;
  - log: **500** messages, text **≤ 16 KiB**, summary **≤ 200 chars**;
  - report and activity lines **≤ 120 chars**;
  - `cthux-hook` budget: **300 ms** for payloads read from stdin, **100 ms** for `event`/`started`.

## Review Focus

1. **The user's dotfiles fight the wrapper.** A `.zshrc` that prepends its own dir with another `claude` to `PATH`, or a user `ZDOTDIR`. The user's dotfiles must still be read, from where they always are. Typing `claude` must still run cthux's wrapper. Test: Task 6 `typed_claude_beats_a_path_prepending_zshrc`.
2. **`claude` run by Claude's own tools or as a subcommand.** Examples: `claude -p …`, `claude mcp list`, `claude --bg`, or a call with `CLAUDECODE` set. These run the real `claude` unchanged: no name is forced, and no `started` report is sent. Test: Task 6 `shim_rules`.
3. **One message seen at both ends.** It gives exactly one history entry, marked read. Identical texts sent twice match in order. A message that only the receiver saw (an untracked sender) still appears. Test: Task 5 `sent_then_received_is_one_read_message`, `identical_texts_match_in_order`, `messages_end_to_end`.
4. **Huge hook payloads**, for example a `PostToolUse` of a 5 MB `Read`. They are trimmed and forwarded, not dropped, and the state still updates. Test: Task 3 `large_payload_is_trimmed_not_dropped`.
5. **rlyehd is down while you work in a shell.** Every prompt still appears at once, because `cthux-hook event` returns within its budget when nothing is listening. Test: Task 3 `event_mode_is_fast_without_rlyehd` (< 150 ms).

---

## File Structure

```
crates/cthux-proto/src/control.rs       + MessageInfo, SessionInfo.running, Hook.agent, AgentStarted, ListMessages, Messages, Event::Message; proto 3
crates/cthux-proto/src/paths.rs         + Layout::messages_file()
crates/cthux-hook/src/main.rs           modes (legacy / hook / event / started), payload trimming
crates/rlyehd/src/store.rs              + StoredSession.running
crates/rlyehd/src/agent/text.rs         NEW: clean_text, first_line, cut, is_format_char (agent-agnostic)
crates/rlyehd/src/agent/mod.rs          HookOutcome.messages, AgentAdapter::shims, install_support_files
crates/rlyehd/src/agent/shell.rs        precmd / preexec
crates/rlyehd/src/agent/claude.rs       masking fixes, message capture, shared settings, shim, launch via shim
crates/rlyehd/src/messages.rs           NEW: Seen, MessageLog (record, match, cap, load/save)
crates/rlyehd/src/shell_integration.rs  NEW: install zdotdir + shim dir, session_env
crates/rlyehd/src/registry.rs           running routing, agent_started, message recording, messages()
crates/rlyehd/src/api.rs                route Hook.agent, AgentStarted, ListMessages; session_env on create
crates/rlyehd/assets/zshenv.zsh         NEW: installed as bin/zdotdir/.zshenv
crates/rlyehd/assets/claude-shim.zsh    NEW: installed as bin/shim/claude
crates/rlyehd/assets/launch-claude.zsh  runs the shim
app/src-tauri/src/rlyeh_client.rs       replays ListMessages as message events on (re)subscribe
app/ui/src/protocol.ts                  TS mirror, runningAgent
app/ui/src/messages.ts                  NEW: message reducer and queries
app/ui/src/keymap.ts                    isAnswerKey
app/ui/src/sessions.ts                  label from runningAgent
app/ui/src/TerminalView.tsx             input_seen on answer keys only
app/ui/src/NewSessionDialog.tsx         agent default = runningAgent(parent)
app/ui/src/MessageEdge.tsx              NEW: edge with pulse and ✉ badge, MessagesContext
app/ui/src/MessagePanel.tsx             NEW: history panel
app/ui/src/{Canvas,SessionNode,App}.tsx, layout.ts, styles.css
docs/spike/messages-checklist.md        NEW (Task 9)
docs/superpowers/backlog.md             prune done items (Task 9)
```

---

### Task 1: Protocol and store model

**Files:**
- Modify: `crates/cthux-proto/src/{control.rs,paths.rs}`, `crates/rlyehd/src/store.rs`, `app/ui/src/protocol.ts`
- Compile fixes only:
  - `crates/rlyehd/src/api.rs`:
    - `Hook { id, payload, .. }`;
    - `ListMessages` → `Messages { messages: vec![] }`;
    - `AgentStarted` → `found(<id is live>)`, a no-op until Task 4;
  - `crates/cthux-hook/src/main.rs`: `agent: None`;
  - `app/src-tauri/src/rlyeh_client.rs`: `track` ignores `Event::Message`.
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/src/store.rs` (unit), `app/ui/src/protocol.test.ts`

**Interfaces — Produces:**
```rust
pub const CONTROL_PROTO_VERSION: u16 = 3;

/// A message one session sent another, as cthux saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageInfo {
    pub id: u64,                  // assigned by rlyehd, increasing
    pub from: Option<String>,     // sender session id; None: not a cthux session
    pub from_name: String,
    pub to: Option<String>,       // receiver session id; None: not a cthux session
    pub to_name: String,
    pub text: String,
    pub summary: Option<String>,  // the sender's one-line summary
    pub at: u64,                  // ms since the Unix epoch, first seen
    pub read: bool,               // seen arriving at the receiver
}
// SessionInfo gains: #[serde(default)] pub running: Option<Agent>,
impl SessionInfo { pub fn running_agent(&self) -> Agent }   // running, else agent
// Request:  Hook { id, payload, #[serde(default, skip_serializing_if = "Option::is_none")] agent: Option<Agent> }
//           AgentStarted { id: String, agent: Agent }
//           ListMessages
// Response: Messages { messages: Vec<MessageInfo> }
// Event:    Message { message: MessageInfo }      // upsert by id; declared before Unknown
// Layout:   pub fn messages_file(&self) -> PathBuf  // <home>/messages.json
```
- `StoredSession` gains `#[serde(default)] running: Option<Agent>`, carried by `From<&SessionInfo>`.
- `protocol.ts` mirrors all of it:
  - `MessageInfo`;
  - `running: Agent | null`, filled by `normalizeSession`;
  - `export function runningAgent(s: SessionInfo): Agent`;
  - the new request, response and event variants.

- [ ] **Step 1: Write failing tests:**
  - `plan2_session_json_parses_with_running_none`.
  - `running_agent_falls_back_to_agent`.
  - `legacy_hook_request_parses`: `{"op":"hook","id":"a","payload":{}}` gives `agent: None`.
  - `new_shapes`:
    - `Request::AgentStarted{id:"ab12cd34",agent:Claude}` → `{"op":"agent_started","id":"ab12cd34","agent":"claude"}`;
    - `Request::ListMessages` → `{"op":"list_messages"}`;
    - `Event::Message{…}` → `"type":"message"`, with every `MessageInfo` field in snake_case;
    - `Response::Messages` → `"type":"messages"`.
  - `store_plan2_file_loads` (unit in `store.rs`): no `running` field gives `None`, and saving back writes `running`.
  - `protocol.test.ts`: fixtures of the new shapes type-check. `normalizeSession` fills `running: null`. `runningAgent` falls back to `agent`.
- [ ] **Step 2:** `cargo test -p cthux-proto -p rlyehd` and `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. Fix every `SessionInfo { … }` literal the new field breaks (`running: Some(agent)` in `api::create`, `None` elsewhere for now).
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(proto): messages, running agent, hook agent; control v3`.

---

### Task 2: Clean text and activity masking (backlog)

**Files:**
- Create: `crates/rlyehd/src/agent/text.rs`
- Modify: `crates/rlyehd/src/agent/{mod.rs,claude.rs}`, `crates/rlyehd/src/registry.rs` (an empty activity clears)
- Test: `crates/rlyehd/src/agent/text.rs` (unit), `crates/rlyehd/tests/claude.rs`, `crates/rlyehd/src/registry.rs` (unit)

**Interfaces — Produces:**
```rust
// agent/text.rs (agent-agnostic; claude.rs's clean/invisible/cut move here)
pub fn clean_text(s: &str) -> String;     // keeps \n and \t, drops the rest (below)
pub fn first_line(s: &str) -> Option<String>; // first non-empty line of clean_text, whitespace collapsed
pub fn cut(s: &str, max: usize) -> String;    // ≤ max chars, ending in … when cut
pub fn is_format_char(c: char) -> bool;       // Unicode Cf
```
- **`clean_text` drops:**
  - escape sequences with their payloads: CSI (`ESC [` or U+009B through the final byte); OSC (`ESC ]` or U+009D through BEL or ST); DCS, SOS, PM and APC (`ESC P/X/^/_` or U+0090/0098/009E/009F through ST); any other `ESC` with its intermediates and final byte. ST is `ESC \` or U+009C. An unterminated string drops to the end of the input.
  - control characters other than `\n` and `\t`. `\r\n` and a lone `\r` become `\n`.
  - every `is_format_char`.
- **`is_format_char`** is exactly this Cf list: U+00AD, 0600–0605, 061C, 06DD, 070F, 0890–0891, 08E2, 180E, 200B–200F, 202A–202E, 2060–2064, 2066–206F, FEFF, FFF9–FFFB, 110BD, 110CD, 13430–1343F, 1BCA0–1BCA3, 1D173–1D17A, E0001, E0020–E007F.
- **Masking in `claude.rs`** (the backlog):
  - **File names.** A `file_path` target is not masked: the activity is `"<tool> <file name>"`, cleaned and cut. `command` and `pattern` targets are still masked.
  - **Secret-like words.** A word is secret-like if it holds either of these:
    - a run of ≥ 20 chars from `[A-Za-z0-9+=_-]` with an uppercase letter, a lowercase letter and a digit;
    - a run of ≥ 32 hex digits.

    This replaces "≥ 20 chars with letters and digits".
  - **`-p<value>`** is masked, lowercase too, when an earlier word's file name is `mysql`, `mysqldump`, `mysqladmin`, `mariadb` or `mariadb-dump`. Elsewhere the old rule stays.
  - **Secret-named flags.** If the flag name ends in `file`, `path`, `dir`, `name` or `id` after a `-` or `_`, its value is shown in both forms (`--key-file x`, `--key-file=x`). Other secret-named flags still hide their value.
  - **Unclosed quotes.** A masked value whose opening quote never closes later in the line hides only its own word.
- **Stale activity:**
  - `Stop` with an empty or missing `last_assistant_message` → `activity: Some("")`;
  - `StopFailure` → `"stopped with an error"`;
  - in `registry::update`, `Some("")` clears `activity` to `None` (and announces it if it was set).

- [ ] **Step 1: Write failing tests:**
  - `text.rs`: `clean_text_drops_sequences_and_format_chars`.
    - `"a\x1b]0;title\x07b"` → `"ab"`;
    - `"a\x1bPq#0;2\x1b\\b"` → `"ab"`;
    - `"a\u{9b}31mb"` → `"ab"`;
    - `"a\x1b]8;;http://x"` (unterminated) → `"a"`;
    - U+00AD, U+2061 and U+E0041 are dropped;
    - `"l1\r\nl2\rl3\tx"` → `"l1\nl2\nl3\tx"`.
  - `text.rs`: `is_format_char_matches_the_list`, checking the ends of each range and their neighbours (e.g. 2064 yes, 2065 no, 2066 yes).
  - `claude.rs`: `masking_backlog_cases`:
    - `mysql -ppassword db` → `mysql -p… db`;
    - `find . -print` is unchanged;
    - `ssh --key-file ~/.ssh/k host` is unchanged;
    - `tool --api-key abc123XYZ` → `tool --api-key …`;
    - `echo TOKEN="abc def` → `echo TOKEN=… def`;
    - an Edit on `/x/task-8-report-2026-12-17.md` → `Edit task-8-report-2026-12-17.md`;
    - Stop text `Wrote task-8-report-2026-12-17.md` is shown;
    - `sk-ant-api03-` followed by 40 mixed-case alphanumerics, a 40-hex sha and `ghp_` followed by 36 mixed-case alphanumerics each → `…`.
  - The existing masking tests keep passing. Adjust only the expectations the new secret-like rule changes on purpose, and say which in the commit.
  - `stale_activity`: Stop with `""` → `Some("")`; StopFailure → `"stopped with an error"`; registry unit: `Some("")` on a session with an activity gives `activity: None`, announced.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `fix(claude): masking and cleaning backlog; stale activity cleared`.

---

### Task 3: `cthux-hook` modes and payload trimming (backlog)

**Files:**
- Modify: `crates/cthux-hook/src/main.rs`, `crates/rlyehd/src/api.rs` (the `MAX_LINE` comment only)
- Test: `crates/cthux-hook/tests/hook.rs`

**Interfaces — Produces (argv → the request sent; `id` from `$CTHUX_SESSION_ID`):**

| argv | stdin | sends | budget |
|---|---|---|---|
| *(none)* | payload | `Hook{id, payload, agent: None}` (Plan-2 sessions) | 300 ms |
| `hook <agent>` | payload | `Hook{id, payload, agent: Some(agent)}` | 300 ms |
| `event <agent> <event> [<cwd>]` | not read | `Hook{id, agent: Some(agent), payload: {"hook_event_name": event, "cwd": cwd}}` (no `cwd` key when absent) | 100 ms |
| `started <agent>` | not read | `AgentStarted{id, agent}` | 100 ms |

- `<agent>` parses as the serde name (`claude`, `shell`). Bad or extra arguments → exit 0 and send nothing.
- **Trimming** (stdin modes):
  1. Read at most 64 MiB.
  2. Cut every string longer than 16 KiB to the last char boundary at or below 16 KiB, then append `…`.
  3. Replace every top-level field whose serialized JSON is still over 256 KiB with `null`.
- The rest of the contract is unchanged: nothing on stdout or stderr, always exit 0.

- [ ] **Step 1: Write failing tests** (with a fake control socket under a temp `CTHUX_HOME`, as the existing tests do):
  - `legacy_mode_sends_hook_without_agent`: no `agent` key in the sent line.
  - `hook_mode_names_agent`: `"agent":"claude"`.
  - `event_mode_builds_payload_without_stdin`: run with stdin left open (a pipe never written to) → it sends `{"hook_event_name":"precmd","cwd":"/a b"}` with agent `shell` and exits.
  - `started_mode_sends_agent_started`.
  - `large_payload_is_trimmed_not_dropped` *(Review Focus 4)*: a payload with a 3 MiB `tool_response.content` string and a 300 KiB `tool_response.structuredPatch` array:
    - the line arrives and is under 1 MiB;
    - `hook_event_name` and `tool_input.to` are intact;
    - the long string ends in `…`.
  - `event_mode_is_fast_without_rlyehd` *(Review Focus 5)*: no socket at all → exits 0 within 150 ms.
  - `bad_args_exit_0_silently`.
- [ ] **Step 2:** `cargo test -p cthux-hook` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(hook): agent-named modes, shell events, payload trimming`.

---

### Task 4: rlyehd: what runs in a node, shell states

**Files:**
- Modify: `crates/rlyehd/src/{registry.rs,api.rs}`, `crates/rlyehd/src/agent/shell.rs`
- Test: `crates/rlyehd/src/registry.rs` (unit), `crates/rlyehd/src/agent/shell.rs` (unit), `crates/rlyehd/tests/service.rs`

**Interfaces:**
- Consumes: Task 1 (`running`, `Hook.agent`, `AgentStarted`) and Task 3 (`cthux-hook event shell …`).
- Produces:
  ```rust
  pub fn apply_hook(&self, id: &str, agent: Option<Agent>, payload: &serde_json::Value) -> bool;
  pub fn agent_started(self: &Arc<Self>, id: &str, agent: Agent) -> bool;   // false: no such session
  ```
- **`apply_hook`:**
  - The target is `agent.unwrap_or(s.running_agent())`.
  - If it differs from `s.running_agent()`, set `running = Some(target)`. That change is persisted and announced in the `SessionUpdated` the update sends.
  - Then apply `adapter_for(target).on_hook(s.state, payload)` as before.
- **`agent_started`:**
  - The same agent as `running_agent()` is a no-op that returns true. This covers a Claude session's own `claude`.
  - Otherwise:
    1. set `running = Some(agent)`, `state = initial_state(agent)` and `activity = None`;
    2. persist;
    3. send `StateChanged` (if the state changed), then `SessionUpdated`;
    4. start `adapter_for(agent).startup_deadline()` as `add` does.
- **Wherever the agent mattered so far:**
  - `create` sets `running: Some(agent)`;
  - `discover` copies `running` from the store;
  - `add` and `discover` take the startup deadline from `running_agent()`.
- **`ShellAdapter::on_hook`:**
  - `preexec` → `Working`;
  - `precmd` → `Idle`, with `cwd` = the payload's `cwd` when it is non-empty;
  - anything else → no change.

- [ ] **Step 1: Write failing tests:**
  - `shell.rs`: `precmd_and_preexec`.
  - `registry.rs` unit:
    - `a_hook_from_another_agent_switches_running`: a Shell session gets a Claude `SessionStart` with `Some(Claude)` → `running: Some(Claude)`, `Idle`, and a `SessionUpdated` with it. A legacy hook (`None`) is routed to the running agent.
    - `agent_started_resets_and_same_agent_is_a_no_op`: Shell `Idle` with an activity → `agent_started(Claude)` gives `Unknown`, `activity: None`, and `StateChanged` before `SessionUpdated`. Again with Claude → no events.
  - `service.rs` end-to-end: `agent_started_and_shell_events_through_rlyehd`:
    1. Create a shell session `s`.
    2. `AgentStarted{s, claude}` → `session_updated` with `running: claude` and `state_changed{unknown}`. With `CTHUX_STARTUP_DEADLINE_MS=200` → `needs_you`.
    3. `Hook{agent: shell, payload: {"hook_event_name":"precmd","cwd":"/tmp"}}` → `running: shell`, `idle`, `agent_cwd: /tmp`.
    4. `preexec` → `working`.
    5. Restart rlyehd → `running` is kept.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement. `api.rs` routes `Hook{agent}` and `AgentStarted`.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): running agent per node, agent_started, shell working/idle and folder`.

---

### Task 5: rlyehd: the message log

**Files:**
- Create: `crates/rlyehd/src/messages.rs`; fixtures `crates/rlyehd/tests/fixtures/hooks/PostToolUse-SendMessage.json` and `UserPromptSubmit-cross-session.json`
- Modify: `crates/rlyehd/src/{lib.rs,registry.rs,api.rs}`, `crates/rlyehd/src/agent/{mod.rs,claude.rs}`
- Test: `crates/rlyehd/src/messages.rs` (unit), `crates/rlyehd/tests/claude.rs`

**Fixtures:**
- `PostToolUse-SendMessage.json`: `PreToolUse.json` with `hook_event_name: "PostToolUse"` and `tool_response: {"success": true, "message": "Message sent to spike-a's inbox, not yet read."}`.
- `UserPromptSubmit-cross-session.json`: `UserPromptSubmit.json` with this `prompt`, copied verbatim from claude-facts F2b: `<cross-session-message from="uds:/tmp/cc-socks/89698.sock" from-name="spike-b" from-mode="prompting">\nping from b\n</cross-session-message>`.

**Interfaces — Produces:**
```rust
// messages.rs
pub const MAX_MESSAGES: usize = 500;
pub const MAX_TEXT_BYTES: usize = 16 * 1024;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    Sent { to_name: String, text: String, summary: Option<String> },
    Received { from_name: String, text: String },
}
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageLog { messages: Vec<MessageInfo>, next_id: u64 }
impl MessageLog {
    pub fn record(&mut self, me_id: &str, me_name: &str, seen: Seen, now_ms: u64,
                  id_of: impl Fn(&str) -> Option<String>) -> MessageInfo; // the message added or changed
    pub fn all(&self) -> &[MessageInfo];
    pub fn load(path: &Path) -> MessageLog;            // missing or unreadable: empty (logged)
    pub fn save(&self, path: &Path) -> std::io::Result<()>; // temp file + rename
}
// agent/mod.rs: HookOutcome gains `pub messages: Vec<Seen>`
// registry: pub fn messages(&self) -> Vec<MessageInfo>
```
- **`record` rules:**
  - Texts are cleaned (`clean_text`) and capped (`MAX_TEXT_BYTES` at a char boundary, plus `…`) before anything else. A summary becomes `first_line`, cut to 200 chars.
  - **`Sent`:** a new message, `from: Some(me_id)`, `to: id_of(to_name)`, `read: false`.
  - **`Received`:** the oldest message where all of these hold:
    - it is unread;
    - its `from_name` equals `from_name`;
    - its `to` is `Some(me_id)`, or its `to` is `None` and its `to_name` is `me_name`;
    - its `text.trim()` equals the received text trimmed, either as is or after decoding `&lt; &gt; &amp; &quot; &apos;`.

    That message becomes `read: true` and is returned. Otherwise a new message: `from: id_of(from_name)`, `to: Some(me_id)`, `read: true`, `summary: None`.
  - After a push, the oldest messages are dropped while there are more than `MAX_MESSAGES`. Ids keep increasing across `load` (`next_id` is saved).
- **Claude adapter:**
  - **Sender side.** A `PostToolUse` with `tool_name == "SendMessage"` and `tool_response.success != false` gives `Seen::Sent`:
    - `to` is `tool_input.to`, else `recipient`, and must be non-empty;
    - `text` is `message`, else `content`;
    - `summary` is `summary`;
    - the activity is `"message to <to>"`.
  - **Receiver side.** A `UserPromptSubmit` whose `prompt`, with leading whitespace trimmed, starts with `<cross-session-message`. Each `<cross-session-message …>BODY</cross-session-message>` block with a `from-name` attribute gives `Seen::Received`:
    - BODY has one leading and one trailing `\n` removed;
    - a block without `from-name` is skipped;
    - the activity is `"message from <name>"` (the first block's).
- **Registry:**
  - `update` records each of `outcome.messages`, resolving names among live sessions;
  - it saves `messages.json` once per update;
  - it sends `Event::Message` per message, after that update's `StateChanged`/`SessionUpdated`;
  - `discover` loads the log;
  - `ListMessages` → `Response::Messages` with `all()`.

- [ ] **Step 1: Write failing tests:**
  - `messages.rs`:
    - `sent_then_received_is_one_read_message`;
    - `received_without_send_is_added_read` (`from: None` when the sender is unknown);
    - `identical_texts_match_in_order`: two equal sends, one receive → the first is read, the second isn't;
    - `entity_decoded_text_matches`;
    - `unknown_recipient_keeps_its_name`;
    - `keeps_the_newest_500`;
    - `text_capped_at_16k_on_a_char_boundary`;
    - `ids_increase_across_save_and_load`;
    - `unreadable_file_loads_empty`.
  - `claude.rs`:
    - `send_message_post_tool_use_is_sent` (fixture): `Sent{to_name:"spike-a", text:"ping from b", summary:Some("ping spike-a")}`, activity `"message to spike-a"`;
    - `failed_send_is_ignored` (`success:false`);
    - `cross_session_prompt_is_received` (fixture);
    - `two_blocks_in_one_prompt`;
    - `prompt_quoting_the_tag_mid_text_is_not_a_message`;
    - `block_without_from_name_is_skipped`.
  - `claude.rs` end-to-end: `messages_end_to_end` *(Review Focus 3)*. Two Claude sessions `a` and `b`, made with a stub `claude` that sleeps:
    1. `Hook{a, agent: claude, PostToolUse SendMessage to "b"}` → a `message` event with `from: a`, `to: b` and `read: false`.
    2. `Hook{b, UserPromptSubmit cross-session from-name "a", same text}` → a `message` event with the same `id` and `read: true`.
    3. A receive from `"cmux-main"` → a new message with `from: null`.
    4. `ListMessages` → 2 messages.
    5. Restart rlyehd → still 2 messages, and the next id is higher.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): message log from SendMessage and cross-session prompts`.

---

### Task 6: zsh integration and the `claude` wrapper

**Files:**
- Create:
  - `crates/rlyehd/src/shell_integration.rs`;
  - `crates/rlyehd/assets/zshenv.zsh`;
  - `crates/rlyehd/assets/claude-shim.zsh`;
  - `crates/rlyehd/tests/shell.rs`.
- Modify:
  - `crates/rlyehd/src/{lib.rs,api.rs}`;
  - `crates/rlyehd/src/agent/{mod.rs,claude.rs}`;
  - `crates/rlyehd/assets/launch-claude.zsh`;
  - `crates/rlyehd/tests/claude.rs`, for the launch, settings and shim tests.

**Interfaces — Produces:**
```rust
// shell_integration.rs
/// bin/zdotdir/.zshenv (assets/zshenv.zsh) and bin/shim/<name> for each shim, via install_file.
pub fn install(bin_dir: &Path, shims: &[(&str, &str)]) -> anyhow::Result<()>;
/// Env for a session whose shell's file name is `zsh` (else empty):
/// ZDOTDIR=<bin>/zdotdir, plus CTHUX_USER_ZDOTDIR=<user_zdotdir> when that is Some and non-empty.
pub fn session_env(shell: &Path, user_zdotdir: Option<&OsStr>, bin_dir: &Path) -> Vec<(String, String)>;
// agent/mod.rs
trait AgentAdapter { …; fn shims(&self) -> Vec<(&'static str, &'static str)> { vec![] } }  // (command, script)
// install_support_files: claude::install, then shell_integration::install with every adapter's shims.
// claude.rs
pub fn settings_file(bin_dir: &Path) -> PathBuf;   // <bin>/claude-settings.json, written by install()
pub fn hook_command(bin_dir: &Path) -> String;     // '<bin>/cthux-hook' hook claude (single-quoted, ' → '\'')
```
- **Claude adapter:**
  - `install` writes the shared settings file. It has the same 9 `HOOK_EVENTS`, each with `hook_command`.
  - `launch` no longer writes a per-session file, and its env is `CTHUX_SHELL` and `CTHUX_LAUNCH` (no `CTHUX_CLAUDE_SETTINGS`).
  - `shims()` = `[("claude", include_str!("../../assets/claude-shim.zsh"))]`.
- **`api::create`:** appends `session_env(&ctx.shell, std::env::var_os("ZDOTDIR").as_deref(), &ctx.bin_dir)` to `spec.env`.
- **`launch-claude.zsh`:**
  - It runs `"$CTHUX_HOME/bin/shim/claude"` with no arguments.
  - Exit 0 exits as before.
  - Otherwise it prints the same `[cthux] claude exited with code $rc, you're in a shell now`, does `export ZDOTDIR="$CTHUX_HOME/bin/zdotdir"`, then execs the shell as before.
- **`zshenv.zsh`**, exactly:
  ```zsh
  # cthux shell integration, installed as $CTHUX_HOME/bin/zdotdir/.zshenv.
  # zsh reads it first because rlyehd points ZDOTDIR here. It hands ZDOTDIR
  # back at once, so zsh reads the user's .zprofile, .zshrc and .zlogin from
  # where it always would, and programs started here see the user's ZDOTDIR.
  if [[ -n ${CTHUX_USER_ZDOTDIR-} ]]; then
    export ZDOTDIR=$CTHUX_USER_ZDOTDIR
  else
    unset ZDOTDIR
  fi
  [[ -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source "${ZDOTDIR:-$HOME}/.zshenv"
  # Interactive shells of a cthux session report each command and the folder,
  # and put bin/shim (cthux's `claude`) first on PATH before every prompt,
  # after the user's dotfiles have had their say.
  if [[ -o interactive && -n ${CTHUX_SESSION_ID-} && -n ${CTHUX_HOME-} ]]; then
    typeset -g _cthux_shim=$CTHUX_HOME/bin/shim _cthux_hook=$CTHUX_HOME/bin/cthux-hook
    _cthux_precmd() {
      path=("$_cthux_shim" "${(@)path:#${(b)_cthux_shim}}")
      "$_cthux_hook" event shell precmd "$PWD" 2>/dev/null
    }
    _cthux_preexec() { "$_cthux_hook" event shell preexec 2>/dev/null }
    autoload -Uz add-zsh-hook
    add-zsh-hook precmd _cthux_precmd
    add-zsh-hook preexec _cthux_preexec
  fi
  ```
- **`claude-shim.zsh`** (`#!/bin/zsh -f`). The rules, in order:
  1. **Find the real `claude`:** the first executable file named `claude` in a `$path` entry that doesn't resolve (`:A`) to the shim's own folder. If there is none, print `cthux: no claude found on PATH` to stderr and exit 127.
  2. **Pass through unchanged** (`exec real "$@"`, no report) in any of these cases:
     - `CTHUX_SESSION_ID` or `CTHUX_HOME` is empty;
     - `CLAUDECODE` is set, because Claude's own tools are running it;
     - the first argument matches `^[a-z][a-z-]*$` (a subcommand: `mcp`, `doctor`, `plugin`, …);
     - any argument before a `--` is `-p`, `--print`, `-v`, `--version`, `-h`, `--help`, `--bg` or `--background`.
  3. **Otherwise:**
     1. Drop `--name X`, `--name=X` and `-n X` from the arguments; keep everything else in order.
     2. Run `"$CTHUX_HOME/bin/cthux-hook" started claude 2>/dev/null`.
     3. `exec real --name "$CTHUX_NAME" --settings "$CTHUX_HOME/bin/claude-settings.json" <rest>`.
- **Known limit, for the checklist:** a one-word lowercase prompt (`claude hello`) counts as a subcommand and runs untracked.

- [ ] **Step 1: Write failing tests:**
  - `claude.rs` `shim_rules` *(Review Focus 2)*. Run the shim directly with `zsh -f`, `PATH=<shim dir>:<stub dir>`, and a stub `claude` that prints `args: $*`. A fake `$CTHUX_HOME/bin/cthux-hook` appends its argv to a file.
    - **Wrapped:**
      - none → `--name probe-1 --settings <home>/bin/claude-settings.json`;
      - `--name x -c` → `… -c`;
      - `-n x "fix it"` → `… fix it`;
      - `--name=x` → stripped;
      - `-- -p` → `… -- -p` (after `--`, `-p` is prompt text).

      Each run reports `started claude` exactly once.
    - **Passed through, with the same args and no report:**
      - `mcp list`;
      - `-p hi`;
      - `--version`;
      - `--bg`;
      - any call with `CLAUDECODE=1`;
      - any call with no `CTHUX_SESSION_ID`.
    - `PATH=<shim dir>` alone → exit 127 with the message.
  - `claude.rs`:
    - `settings_file_is_shared_and_quoted`: `install` into a bin dir with a space in its path → 9 events, each `command == hook_command(bin)`.
    - `/bin/sh -c "<command>"` with that bin's `cthux-hook` as a stub → the stub sees argv `hook claude`.
  - `claude.rs`: `launch_script_rules`, updated so the stub is at `$CTHUX_HOME/bin/shim/claude`. On a crash, the exec'd shell sees `ZDOTDIR=<home>/bin/zdotdir`.
  - `shell.rs`: `zshenv_restores_user_zdotdir`.
    - Run `zsh -i -c 'print -r -- "$ZDOTDIR|$ENV_MARK|$RC_MARK"'` with `ZDOTDIR=<installed zdotdir>` and `CTHUX_USER_ZDOTDIR=<u>`. `<u>/.zshenv` sets `ENV_MARK=1` and `<u>/.zshrc` sets `RC_MARK=1` → `"<u>|1|1"`.
    - Without `CTHUX_USER_ZDOTDIR`, with `HOME=<h>` holding the same files → `"|1|1"`.
  - `shell.rs` end-to-end through rlyehd (the `Daemon`/`Holder` helpers as in `service.rs`; `PATH` holds a stub dir whose `claude` writes its args to a file and exits 0):
    - `shell_session_reports_state_and_folder`: create a shell `s`, attach, wait for the first `precmd` (`session_updated` with `agent_cwd`). Type `cd /tmp\r` → `agent_cwd: /tmp`. Type `sleep 1\r` → `working`, then `idle`.
    - `typed_claude_in_a_shell_session_is_tracked`: type `claude\r`. The events are, in this order:
      1. `working` (preexec);
      2. `session_updated` with `running: claude` and `state_changed{unknown}`;
      3. after the stub exits, `running: shell` and `idle`.

      The stub saw `--name s --settings <home>/bin/claude-settings.json`.
    - `typed_claude_beats_a_path_prepending_zshrc` *(Review Focus 1)*: the user zdotdir's `.zshrc` prepends a dir with a second `claude` stub that writes `WRONG` → typing `claude` still runs cthux's wrapper (the first stub sees `--name s`), and `RC_MARK` is set in the session.
  - The existing Claude-session end-to-end tests pass with the new settings path.
- [ ] **Step 2:** `cargo test -p rlyehd` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(rlyehd): zsh integration and claude wrapper; shared, quoted hook settings`.

---

### Task 7: App backend and UI model

**Files:**
- Create: `app/ui/src/messages.ts` + `messages.test.ts`
- Modify: `app/src-tauri/src/rlyeh_client.rs`, `app/ui/src/{keymap.ts,sessions.ts,TerminalView.tsx,NewSessionDialog.tsx,App.tsx}` and their tests
- Test: `app/src-tauri/tests/app.rs`, `app/ui/src/{messages,keymap,sessions}.test.ts`

**Interfaces — Produces:**
```ts
// messages.ts
export const PULSE_MS = 1200, GHOST_MS = 60_000;
export type HistoryTarget = { kind: "pair"; a: string; b: string } | { kind: "node"; id: string };
export function reduceMessages(ms: MessageInfo[], ev: Event): MessageInfo[]; // "message": upsert by id, sorted by id; else unchanged
export function pairKey(a: string, b: string): string;                       // order-independent
export function pairHistory(ms: MessageInfo[], a: string, b: string): MessageInfo[];
export function nodeHistory(ms: MessageInfo[], id: string): MessageInfo[];   // from or to id
export function historyOf(ms: MessageInfo[], t: HistoryTarget): MessageInfo[];
export function latestReport(ms: MessageInfo[], id: string): { to: string; line: string } | null;
  // newest message from id; line = summary ?? first non-empty line of text
export function messageCount(ms: MessageInfo[], id: string): number;
export type EdgeDecor = { count: number; pulse: { from: string; at: number } | null };
export function edgeDecor(ms: MessageInfo[], a: string, b: string, now: number): EdgeDecor;
  // pulse: the pair's newest message when now - at < PULSE_MS
export function ghostPairs(ms: MessageInfo[], onCanvas: ReadonlySet<string>, treePairs: ReadonlySet<string>, now: number)
  : { a: string; b: string; newest: MessageInfo }[];
  // both ends on this canvas, not a tree edge (by pairKey), newest within GHOST_MS; a = newest.from
export function nextExpiry(ms: MessageInfo[], now: number): number | null;   // soonest end of a pulse or ghost
// keymap.ts
export function isAnswerKey(e: KeyboardEvent): boolean;  // Enter, Escape, "0"–"9"; never with ⌘/Ctrl/⌥
```
- **`rlyeh_client::subscribe_once`:** after the workspaces, `ListMessages`, and emit `Event::Message` for each. An error answer (an older rlyehd) emits nothing. `track` ignores `Message`.
- **`sessionLabels`:** `agent` comes from `runningAgent(s)`.
- **`NewSessionDialog`:** the agent default is `runningAgent(parent)`. A shell parent's folder default already uses `agent_cwd ?? cwd`, which Task 4 now fills.
- **`TerminalView`:** `input_seen` is sent only for `isAnswerKey`, and only once per needs-you.
- **`App`:** a `messages` state, fed by `reduceMessages`, passed to `Canvas` as `messages`. The prop is added in Task 8; here App holds it.

- [ ] **Step 1: Write failing tests:**
  - `messages.test.ts`:
    - an upsert replaces by id and keeps the order;
    - `pairKey(a,b) === pairKey(b,a)`;
    - `pairHistory` excludes third parties;
    - `latestReport` prefers the summary, else the first line of `"\n\nl1\nl2"` → `"l1"`;
    - `null` without sends;
    - `edgeDecor` pulses at `now - at = 1199` but not at `1200`, and the pulse is from the newest message's sender;
    - `ghostPairs` excludes tree pairs, pairs with an end off the canvas, and pairs older than 60 s;
    - `nextExpiry` gives the soonest end.
  - `keymap.test.ts` `answer_keys`: Enter, Esc and `"1"` → true; ArrowDown, `"a"` and ⌘1 → false.
  - `sessions.test.ts`: a shell session with `running: "claude"` is labelled Claude.
  - `app.rs` `subscription_replays_messages`: against a real rlyehd (temp home), create two Claude sessions with a stub `claude`, then send a SendMessage `Hook` over the control socket. A fresh `subscribe` emits `Event::Message` with that message.
- [ ] **Step 2:** `npm --prefix app test` and `cargo test -p cthux-app` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): message model and replay; answer keys; running-agent labels`.

---

### Task 8: Canvas: message edges, faint lines, history panel, report line

**Files:**
- Create: `app/ui/src/MessageEdge.tsx`, `app/ui/src/MessagePanel.tsx`
- Modify: `app/ui/src/{Canvas,SessionNode,App}.tsx`, `app/ui/src/layout.ts` (`CARD.h = 112`), `app/ui/src/styles.css`, and the tests that pin 92
- Test: `app/ui/src/canvas.test.tsx`

**Interfaces:**
- Consumes: Task 7 `messages.ts`.
- Produces (behaviour):
  - **`Canvas`** gains the prop `messages: MessageInfo[]`. It renders every tree edge, and every `ghostPairs` result, as edge type `message`:
    - ghost edge ids are `ghost:<pairKey>`, with `source = a`;
    - edge `data` = `{ a, b, ghost, ...edgeDecor }`;
    - a `now` state re-renders at `nextExpiry`.
  - **`MessageEdge`:**
    - The bezier path is drawn as before. A ghost edge is dashed `6 4`, at opacity 0.25.
    - When `pulse` is set, a circle `r=4` with class `msg-pulse` moves along the path over `PULSE_MS` (`animateMotion`, `keyPoints` `0;1` from source, `1;0` from target).
    - When `count > 0`, a `<button class="edge-count nodrag nopan">✉ {count}</button>` sits at the label point (`EdgeLabelRenderer`), with `aria-label "Messages between <a> and <b>"`. A click opens `{kind:"pair"}`.
    - A click on the path opens the same history (`onEdgeClick`, `interactionWidth` 16).
  - **`MessagesContext`** (exported from `MessageEdge.tsx`): `{ open(t: HistoryTarget), reportOf(id), countOf(id) }` for edges and nodes.
  - **`MessagePanel`:**
    - **Placement:** an absolute panel on the right of `.canvas`, 380 px wide, full height. It never takes the keyboard from a live terminal unless clicked.
    - **Title:** `a ⇄ b` for a pair, `<name> · messages` for a node, with names from the messages so ended sessions still read right. A **close** button.
    - **Items, oldest first:** a line `from_name → to_name · HH:MM`, with `· read` when `read`, then the text with `white-space: pre-wrap`. It scrolls to the newest on open and on a new message.
    - **Empty:** `No messages yet.`
  - **Card:**
    - Below the activity line, `<div class="node-report">→ {to}: {line}</div>` when `reportOf(id)` is set (one line, ellipsis).
    - A `msgs-toggle nodrag` button `✉ {n}` in the title row when `countOf(id) > 0`. It opens `{kind:"node"}`. Its click doesn't select or open the card.
    - The live header gets the same button.

- [ ] **Step 1: Write failing component tests** (`canvas.test.tsx`, mocked `bridge.ts`, fake timers):
  - `edge_badge_opens_pair_history`: `p → c` with 2 messages between them and 1 with a third session → the badge reads `✉ 2`. A click opens the panel titled `p ⇄ c` with 2 items in order. **close** closes it.
  - `card_shows_latest_report`: `c → p` with summary `4/9 tests pass` → c's card shows `→ p: 4/9 tests pass`. A message without a summary shows its first line.
  - `ghost_line_for_siblings_fades`: siblings `a` and `b` under `p` with a message `a → b` at now → a ghost edge `a`→`b` with a badge. Advance 60 s → it's gone. a's `✉ 1` button still opens a history listing it.
  - `pulse_only_for_new_messages`: `at = now` → `.msg-pulse` is present; `at = now - 5000` → absent.
  - `no_ghost_across_workspaces`: the two ends are in different workspaces → no ghost edge.
  - `msgs_button_does_not_open_the_card`: a click on `✉` doesn't toggle live or select.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement. Raise `CARD.h` to 112 and update the layout and graph expectations that pinned 92.
- [ ] **Step 4:** `scripts/check.sh` → pass. **Commit** `feat(app): messages on edges, faint lines, history panel, report line`.

---

### Task 9: Whole-branch review, handover build, checklist

**Files:**
- Create: `docs/spike/messages-checklist.md`
- Modify: `docs/superpowers/backlog.md`

- [ ] **Step 1: Whole-branch review.** A fresh reviewer reads the spec sections, this plan and `git diff main...HEAD`, then reports findings. Fix them, then run `scripts/check.sh` → pass.
- [ ] **Step 2: Build:** `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`. Don't install it.
- [ ] **Step 3: Hermetic smoke check** of the bundle's own `Contents/MacOS/rlyehd`. Run it with `CTHUX_HOME=/tmp/cx…`, `CTHUX_SHELL=/bin/zsh`, a `ZDOTDIR` pointing at an empty dir, and a stub `claude` on `PATH`. No window. Check:
  - `version` reports proto 3;
  - a shell session's first `precmd` sets `agent_cwd`;
  - typing `claude` into it through the holder gives `running: claude`, then `running: shell`;
  - a SendMessage hook plus the matching cross-session prompt give one read message, which survives an rlyehd restart;
  - a Plan-2-shaped `store.json` loads.

  Stop only the pids you started, and remove the temp home.
- [ ] **Step 4: `messages-checklist.md`**, for the user. It covers:
  - message edges: the pulse, the ✉ badge, the history panel, and how a message gets marked read;
  - the faint line between siblings, and finding it later through the card's ✉;
  - the report line on cards;
  - typing `claude` in a shell session: the name, the state, `/exit` back to the shell, the card label;
  - shell working/idle, and a child of a shell starting where that shell has `cd`-ed to;
  - `claude -p`/`claude mcp` staying untracked;
  - known gaps:
    - sessions started before this build get no wrapper, shell states or folder;
    - bash/fish sessions get no integration;
    - a one-word lowercase prompt runs untracked;
    - names shared with cmux;
    - messages a busy receiver takes mid-turn may never show "read" (unverified, see below).

  Add "Updating the build" from `canvas-checklist.md`, with the user's install steps: ask first, back up `store.json`, stop the old app and rlyehd by pid, `rm -rf ~/Applications/cthux.app`, `ditto`, `open`.
- [ ] **Step 5: `backlog.md`:** remove the Plan 3 items this plan did. Keep "names shared with cmux". Add these:
  - the token word in prose, after `token`/`Basic`/`Bearer`;
  - read marks for messages delivered mid-turn, until verified with real sessions;
  - bash/fish integration.
- [ ] **Step 6: Commit** `chore: messages handover build and checklist`.
- [ ] **Step 7: STOP** and hand over to the user: the bundle path and `docs/spike/messages-checklist.md`. Ask before installing; installing quits the running cthux.

---

## Later plans

- **Plan 4: Restart restore.**
  - a launchd agent;
  - after a reboot: the canvas comes back, shells reopen in their folder with scrollback, and Claude resumes via `--resume` wherever `running` is Claude;
  - store durability (fsync, per-entry parsing, downgrade guard);
  - pruning old holder copies;
  - keeping session dirs.
- **Structured layout** (user request, 2026-12-22, from a reference screenshot of a network map):
  - a tidy top-down tree: the root centred on top, each generation in an aligned row, with uniform cards;
  - elbow connectors that share a trunk, instead of curves;
  - short labels on the connectors;
  - line styles that carry meaning, with a small legend. In cthux: solid for a parent and child, dashed for the faint message line.

  Plan 3 keeps its edge styles compatible with this.
- **Verify with real sessions:**
  - whether a message to a busy receiver fires `UserPromptSubmit` when Claude takes it mid-turn;
  - whether hand-typed `claude --resume` keeps a node's name.
