# Orchestrator Sessions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mark a session as orchestrator, so that its children take its decisions as the user's, and turn issues dropped on it into child sessions.

**Architecture:** rlyehd works out each session's nearest orchestrator from the parent ids and keeps a text file per session (`sessions/<id>/authority.txt`), which the `claude` shim passes to Claude at every start. Claude's hooks report back which version it was started with, so the app can tell when a restart is needed. A restart ends the holder and brings the session back through the existing restore path.

**Tech Stack:** Rust (tokio, serde), zsh, Tauri, React, vitest.

**Spec:** `docs/superpowers/specs/2026-12-24-orchestrator-design.md`

## Global Constraints

- `CONTROL_PROTO_VERSION` becomes 9; the protocol only grows. Older `store.json` files load. `STORE_VERSION` stays 4 (new fields have defaults).
- `cthux-holder` doesn't change.
- Only `agent/claude.rs` and `assets/claude-shim.zsh` know Claude's flags and hook payloads.
- The texts are copied word for word from spec §2.
- Names and texts are data: no shell may interpret them.
- Nothing is ever typed into an orchestrator's prompt.
- Tests use no real `gh` or Claude. Don't install or restart cthux; don't push.
- Checks: `npm --prefix app run build && npm --prefix app test` and `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo test --workspace` may run side by side. Never raise a test's time limit to get to green.

## Review Focus

- The workspace is removed while one of its sessions restarts → the new holder is ended too, nothing comes back (Task 4).
- rlyehd dies between ending the old holder and starting the new one → the next start restores the session once (Task 4).
- An orchestrator ends while a child still names it, and a new session asks for that name → refused, another name is suggested (Task 2).
- The installed Claude doesn't know `--system-prompt-snapshot` → sessions start without both flags, and a warning says so (Task 3).
- "Switch to" whose typing fails → the old issue is still linked (Task 6).

## Files

| File | Responsibility |
|---|---|
| `crates/rlyehd/src/authority.rs` (new) | Nearest orchestrator, key line, keeping the files current |
| `crates/rlyehd/src/restart.rs` (new) | Restarting one session |
| `crates/rlyehd/tests/orchestrator.rs` (new) | Both of these through a real rlyehd |
| `app/ui/src/orchestrator.ts` (new) | Who decides, what a restart would change, button and tooltip texts |
| `app/ui/src/OrchestratorBadge.tsx`, `RestartDialog.tsx`, `OrchestratorDialog.tsx`, `InstructionsField.tsx` (new) | Their parts of the UI |

---

### Task 1: Flag, protocol and store

**Files:** Modify `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/{store,registry,api}.rs`, `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{protocol,bridge}.ts`; test `crates/rlyehd/tests/orchestrator.rs`, `app/ui/src/protocol.test.ts`, unit tests in `store.rs`.

**Interfaces — produces:**
- `SessionInfo` and `StoredSession`, all `#[serde(default)]`:
  - `orchestrator: bool`
  - `told: Option<Told>` where `pub struct Told { pub orchestrator: bool, pub by: Option<String>, pub by_name: Option<String> }`: what its running Claude was started with. `None`: nothing.
  - `prompted: Option<bool>`: whether its agent session was ever prompted. `None` (older entries): treat as true.
  - `run: u32`: how often it was restarted.
- `Request::Create` gains `#[serde(default)] orchestrator: bool`; new `Request::SetOrchestrator { id: String, on: bool }`.
- `Service::set_orchestrator(&self, id: &str, on: bool) -> Result<(), String>`: Err for no such session and, when `on`, for `agent != Claude` (`"Only a Claude session can be an orchestrator."`).
- TypeScript: the same fields (`told: Told | null`, `prompted: boolean | null`, `run: number`), filled by `normalizeSession`; `createSession(…, { orchestrator?: boolean })`; `setOrchestrator(id: string, on: boolean): Promise<void>`.

- [ ] **Step 1:** Tests in `tests/orchestrator.rs`:
  - `the_flag_is_set_switched_and_saved`: create `lead` with `orchestrator: true` → `session.orchestrator`; `SetOrchestrator{on:false}` → `Ok` and a `SessionUpdated` with it false; on again, kill and respawn rlyehd → still true.
  - `a_shell_cannot_be_one`: `SetOrchestrator{on:true}` on a shell and `Create` of a shell with `orchestrator: true` both answer `bad_request`, and the second creates nothing.
  - In `store.rs`, `loads_entries_without_orchestrator_fields`: a version-4 entry as in the test above it gives `false`, `None`, `None`, `0`.
  - In `protocol.test.ts`: `normalizeSession` fills `false`, `null`, `null`, `0`.
- [ ] **Step 2:** Run `cargo test -p rlyehd --test orchestrator` and `npm --prefix app test -- protocol`; both fail.
- [ ] **Step 3:** Implement, carrying the fields through `add`, `discover`, `restore` and `StoredSession::from`. Set the version to 9.
- [ ] **Step 4:** Both pass, as does `cargo build --workspace`. Commit `feat(rlyehd): mark a session as orchestrator (#92)`.

### Task 2: Who decides, the instructions, and the text files

**Files:** Create `crates/rlyehd/src/authority.rs`; modify `lib.rs`, `registry.rs`, `api.rs`, `agent/{mod,claude}.rs`, `crates/cthux-proto/src/paths.rs`; test in `authority.rs`, `tests/orchestrator.rs`.

**Interfaces — produces:**
- `pub struct Node<'a> { pub id: &'a str, pub name: &'a str, pub parent: Option<&'a str>, pub orchestrator: bool, pub instructions: Option<&'a str>, pub instructions_hash: Option<&'a str> }`
- `pub struct Authority { pub orchestrator: bool, pub above: Option<(String, String)>, pub below: Vec<String>, pub instructions: Option<String>, pub instructions_hash: Option<String> }`: `above` is id and name of the nearest orchestrator up the parents; `below` the names of those whose nearest is this one, in list order, empty unless it is an orchestrator.
- `pub fn of(id: &str, nodes: &[Node]) -> Authority`: ends on a parent loop.
- `SessionInfo`, `StoredSession`: `#[serde(default)] instructions: Option<String>` (None: the prefilled ones). `Told` gains `#[serde(default)] instructions: Option<String>`: the hash of the edited ones it was started with. `SessionInfo` gains `#[serde(default)] instructions_hash: Option<String>`, set with `instructions` (first 8 hex digits of a stable hash, not `DefaultHasher`), so that the app needn't hash.
- `Request::Create` and `Request::SetOrchestrator` gain `#[serde(default)] instructions: Option<String>`. For `on: true` it replaces what is saved; `on: false` clears it. Trimmed; empty, or equal to the prefilled ones, is saved as `None`; over 8,000 characters is `bad_request`; control characters other than newline and tab are taken out. `SetOrchestrator` on one that is an orchestrator already changes only the instructions.
- `Request::OrchestratorText { parent: Option<String>, id: Option<String> }` → `Response::OrchestratorText { fixed: String, prefilled: String }`: for a new session below `parent`, or for session `id` where it is now. TypeScript: `orchestratorText({ parent?, id? }): Promise<{ fixed: string; prefilled: string }>`.
- `pub fn key(a: &Authority) -> String`: `"<0|1> <id|-> <name|-> <instructions hash|->"`, e.g. `1 ab12cd34 lead-92 -`, `0 - - -`. `pub fn told(key: &str) -> Option<Told>` parses it; anything else is `None`.
- `AgentAdapter::authority_text(&self, a: &Authority) -> Option<String>` (default `None`); Claude's returns the text for a child, an orchestrator, or one that is both. `AgentAdapter::orchestrator_text(&self, a: &Authority) -> Option<(String, String)>` (default `None`): cthux's part and the prefilled instructions; `authority_text` is built from it.
- `Layout::authority_file(&self, id: &str) -> PathBuf`: `sessions/<id>/authority.txt`: the key line, then the text; no file when `authority_text` is `None`.
- `Service::sync_authority(&self, reg: &Registry)`: called by `persist`; writes (mode 0600, atomically) only files whose content changed since the last call, for Claude and shell sessions alike (Claude's text in both, as `claude` can be typed in a shell).

A new session's file must be there before its holder starts: `start_session` writes it after creating the session folder, from the live sessions plus itself. `discover` does the same for restored sessions, from the saved ones.

- [ ] **Step 1:** Unit tests in `authority.rs`:
  - `the_nearest_one_decides`: `a*` → `b*` → `c` → `d` (`*` = orchestrator): above of `d` and `c` is `b`, of `b` is `a`, of `a` is none; below of `a` is `["b"]`, of `b` is `["c", "d"]`.
  - `a_missing_parent_decides_nothing` and `a_loop_ends`.
  - `keys_round_trip`, and `told("x")`, `told("")`, `told("1 ab lead")` are `None`.
  - In `claude.rs`, `the_texts`: child, orchestrator, and one that is both equal the spec's with names filled in (`none` with nobody below); edited instructions replace the prefilled ones and nothing else; `None` for a session that is neither.
- [ ] **Step 2:** Tests in `tests/orchestrator.rs`:
  - `files_follow_the_tree`: `lead*` with child `kid`: `kid`'s file starts with `0 <lead id> lead -\n` and holds `"lead", which is above this one in cthux`; `lead`'s holds `Sessions below it now: kid.` once; switched off, both files are gone; the flag on again and `lead` exited → `kid`'s is gone.
  - `instructions_are_saved_and_used`: `Create` with `orchestrator: true, instructions: "Ask me before you merge."` → the file ends in exactly that, its key line holds the hash, and both survive a restart of rlyehd; `SetOrchestrator{on: true, instructions: None}` → the prefilled ones are back and `instructions_hash` is `None`; the prefilled text sent as it is, or only spaces, is saved as `None`; 8,001 characters → `bad_request`, nothing changed; off and on again without instructions → `None`.
  - `the_text_can_be_asked_for`: `OrchestratorText` without a parent, below an orchestrator, and for an existing `id` returns the parts that then stand in the file.
  - `the_text_is_there_when_claude_starts`: a `claude` stub that copies `$CTHUX_HOME/sessions/$CTHUX_SESSION_ID/authority.txt` to a log at its start finds the key line, both for a new child and after a reboot.
- [ ] **Step 3:** They fail; implement. `name_taken` and `taken_names` also count `told.by_name` of live sessions (a unit test in `registry.rs`).
- [ ] **Step 4:** `cargo test -p rlyehd --lib authority` and `--test orchestrator` pass. Commit `feat(rlyehd): tell each session who decides for it (#92)`.

### Task 3: Claude gets the text and reports it

**Files:** Modify `crates/rlyehd/assets/claude-shim.zsh`, `crates/cthux-hook/src/main.rs`, `crates/rlyehd/src/{registry,restore}.rs`, `agent/{mod,claude}.rs`, `tests/fixtures/stubs/claude`; test `tests/{claude,shell,restore,orchestrator}.rs`.

**Interfaces**
- Consumes: the file and `told()` from Task 2.
- Produces: `HookOutcome.told: Option<Option<Told>>`, `HookOutcome.prompted: Option<bool>`; hook payloads carry `cthux_told` (string).

The shim, only for a wrapped `claude`:
1. Whether the real claude knows the flag: `--system-prompt-snapshot` occurs in `$real --help </dev/null`. The answer is kept in `$CTHUX_HOME/bin/claude-flags` as `<real path>:<mtime>:<yes|no>` and asked again only when path or mtime differ.
2. Knows it: always adds `--system-prompt-snapshot off`, and with a file `--append-system-prompt <all after its first line>`. If the user's own arguments hold `--append-system-prompt` (either form), the two texts are joined by an empty line into one flag.
3. Exports `CTHUX_TOLD`: the key line; empty without a file; `old` when a file exists but the flag isn't known.

`cthux-hook` in the modes that read stdin adds `$CTHUX_TOLD`, if set, to the payload as `cthux_told`. On a `SessionStart` with source `startup` or `resume`, Claude's adapter sets `told` from it (missing, empty or `old`: `Some(None)`), and `prompted` to false on `startup` and `clear`; `UserPromptSubmit` sets `prompted` to true. `old` also sets the warning `claude-old`: `Orchestrators need a newer Claude Code: this one can't be told who decides. Update it, then restart the sessions.` Any other key clears it.

A restored Claude session with `prompted == Some(false)` relaunches without `--resume`, and its saved `agent_session_id` is dropped.

- [ ] **Step 1:** Tests (existing expectations of the exact argument line in `restore.rs`, `claude.rs` and `shell.rs` gain ` --system-prompt-snapshot off`; stubs answer `--help` with a line holding the flag, and exit):
  - `the_shim_passes_the_text`: arguments logged one per line end in `--append-system-prompt` and the exact text, for a text with quotes, `$(id)`, a backtick and two paragraphs.
  - `a_name_still_named_stays_taken`: `kid.told.by_name == "lead"` (sent as a `SessionStart` with `cthux_told`), `lead` ends, creating `lead` answers `name_taken`; after `kid` ends it works.
  - `the_users_own_text_stays`: `claude --append-system-prompt mine` gives one flag whose value ends in `\n\nmine`.
  - `an_old_claude_starts_without_the_flags`: with a stub whose `--help` lacks the flag, neither flag is passed, the session starts, and `Request::Status` holds the warning.
  - `help_is_asked_once`: two starts, one `--help` in the log; after `touch`ing the stub with another mtime, two.
  - `a_start_says_what_it_was_told`: `SessionStart` with `cthux_told: "0 <lead id> lead -"` → `told == Some(Told{orchestrator:false, by:Some(id), by_name:Some("lead"), instructions:None})`; a `clear` changes nothing; a `resume` without it → `None`.
  - `an_unprompted_session_starts_afresh`: `SessionStart` only, reboot → no `--resume` in the log; with a `UserPromptSubmit` before it → `--resume`.
- [ ] **Step 2:** They fail; implement; `cargo test -p rlyehd -p cthux-hook` passes.
- [ ] **Step 3:** Commit `feat(rlyehd): start Claude with its orchestrator's authority (#92)`.

### Task 4: Restart a session

**Files:** Create `crates/rlyehd/src/restart.rs`; modify `registry.rs`, `restore.rs`, `store.rs`, `api.rs`, `brief_work.rs`, `control.rs`, `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{bridge.ts,TerminalView.tsx}`; test `tests/orchestrator.rs`, `TerminalView.test.tsx`.

**Interfaces — produces:**
- `Request::Restart { id: String }` → `Ok`, `Blocked` or `Error`; `Service::restart(self: &Arc<Self>, id: &str) -> Response`; TypeScript `restartSession(id: string): Promise<Blocked | null>`.
- `Registry::cannot_prompt(&self, id: &str, unsent: bool) -> Option<Blocked>`: what `may_start` checks after the linked issue, moved out and used by both.
- `StoredSession.restarting: bool` (`#[serde(default)]`), kept in `Registry.restarting: HashSet<String>`.
- `Service::watch` returns its task's `JoinHandle<()>`, kept by session id.

Order inside `restart`:
1. Refuse unless live, node and running agent are Claude (else `NoAgent`), and `cannot_prompt(id, false)` is `None`. An issue being started there counts as `Working`.
2. Check without ending anything: `restore.zsh`, the holder program, the session's folder. Missing → `Error` naming it.
3. In one lock: mark as restarting, state `Unknown`, save. Not saved → undo, `Error`.
4. `end::end_session`; then wait for the watch task, whose `remove` does nothing for a marked session. If the holder still lives: unmark, `Error("<name> doesn't end")`; the watch goes on.
5. `spawn::remove_run_files`, `restore(…)` with the saved entry as it is now; on an error once more.
6. Started: if the session is still in the registry, take only `socket, state, agent_cwd, running, activity` from the restored one, `run += 1`, unmark, save, announce, watch, start the deadline. If it's gone (its workspace was removed), note the new holder as `removing` and finish that, as `add` does.
7. Not started: move the entry, still marked, to `unrestored`, announce `SessionRemoved`, warn under `restore:<id>`: `Couldn't restart <name>: <why>. cthux tries again when it next starts.` Children keep their parent.

At startup a marked entry whose holder is gone is restored, whatever its exit file says; one whose holder lives just loses the mark.

- [ ] **Step 1:** Tests in `tests/orchestrator.rs` with the `claude` stub:
  - `a_restart_keeps_the_session`: a prompted idle child with a child of its own, `done`, a linked issue and output `before`. After `Restart`: `Ok`; same id, name, parent, done and brief; `run == 1`; new `holder_pid`, the old one is gone; the log shows `--resume <id>`; the replay holds `before`; no `SessionRemoved` was announced; the grandchild's parent is unchanged.
  - `only_an_idle_claude_restarts`: working, needs you, an open dialog, unknown → `Blocked` with `working`, `needs_you`, `needs_you`, `starting`; a shell, also with a hand-typed Claude → `no_agent`. The holder pid stays each time.
  - `a_missing_folder_stops_it_first`: folder deleted → `Error` naming it, holder still alive.
  - `a_restart_cut_short_is_finished_at_the_next_start`: kill rlyehd, set `restarting: true` in `store.json`, kill the holder's child so that an exit file is there, spawn → the session is back, once, unmarked.
  - `a_removed_workspace_wins`: a stub that ignores the hang-up (so ending takes 3 s); `RemoveWorkspace` meanwhile → no session, no process, no note is left.
  - `one_that_cannot_start_is_kept`: the installed holder program replaced by one that exits 1 after the check (`CTHUX_HOLDER_BIN` pointing to a script that works until a flag file exists) → `Error`, `SessionRemoved`, the warning, the entry still in `store.json`; flag file removed and rlyehd started again → it is back.
- [ ] **Step 2:** Test in `TerminalView.test.tsx`, `attaches again after a restart`: a stream that ended with `exited`, then the same session with `run: 1` → `attach` is called again and the new stream's bytes show.
- [ ] **Step 3:** They fail; implement (`session.run` joins the terminal effect's dependencies). All pass. Commit `feat(rlyehd): restart a session in place (#92)`.

### Task 5: The app shows and switches it

**Files:** Create `app/ui/src/orchestrator.ts`, `orchestrator.test.ts`, `OrchestratorBadge.tsx`, `RestartDialog.tsx`, `OrchestratorDialog.tsx`, `InstructionsField.tsx`, `orchestrator-ui.test.tsx`; modify `NewSessionDialog.tsx`, `SessionNode.tsx`, `Canvas.tsx`, `FullSize.tsx`, `IssueList.tsx`, `issues.ts`, `App.tsx`, `styles.css`.

**Interfaces**
- Consumes: Task 1's fields, `setOrchestrator(id, on, instructions?)`, `orchestratorText`, `restartSession`, `hasUnsent`.
- `InstructionsField({ fixed, prefilled, value, onChange })`: the fixed part as plain text, the instructions in a `<textarea>` labelled `Instructions`, `Reset` while they differ from the prefilled ones. Used by both dialogs. `null` is sent for unchanged ones.
- Produces, in `orchestrator.ts`:
  - `orchestratorOf(sessions: SessionInfo[], s: SessionInfo): SessionInfo | null` (same rule as `authority::of`)
  - `restartReasons(sessions, s): string[]`, empty when none is needed or no Claude runs in it. From: `let lead-92 decide`, `end lead-92's say`, `become orchestrator`, `stop being orchestrator`, `use its new instructions` (`told.instructions` differs from `instructions_hash`, both times an orchestrator). A change from one orchestrator to another gives only the first. The line is `Restart to ` + reasons joined by ` and `; for a Claude typed in a shell session `Start claude again to ` + the same, without a button.
  - `cannotRestart(s): string | null`: `Only while it's idle` for any other shown state.
  - `toldBy(sessions, id): SessionInfo[]`: sessions whose `told.by` is `id`.

Looks and texts are in spec §3 and §4. The badge is `◆ ORCHESTRATOR`, scaled by 1/zoom so that its size on screen stays; below zoom 0.5 only `◆`. The switch is a button `◆`/`◇` left of the done mark, `aria-pressed`, `aria-label="Orchestrator"`, title `Orchestrator: decides for the sessions below it` / `Let it decide for the sessions below it`; Claude nodes only. Both open `OrchestratorDialog`.

- [ ] **Step 1:** Unit tests for `orchestrator.ts`: the tree of Task 2's first test; each reason alone; `told` null and an orchestrator above → `["let lead decide"]`; told by an ended `lead` and none above → `["end lead's say"]`; told `a`, now `b` → `["let b decide"]`; switched on below another one, told nothing → both, joined.
- [ ] **Step 2:** UI tests:
  - New-session dialog: the checkbox is off by default, goes along as `orchestrator: true`, and is absent (and not sent) for Shell; below an orchestrator the dialog says `lead-92 decides for it`. Ticked, it shows both parts from `orchestratorText({ parent })`; edited instructions go along, unchanged ones as `null`; `Reset` brings the prefilled ones back; unticking and ticking keeps an edit; ⏎ in the text field makes a new line and doesn't submit; if the text can't be read, the dialog says so and creating still works with the prefilled ones.
  - Card, live header and full-size header show badge and switch; a child shows `↑ lead-92` only while `told.by` is that session's id; the badge has text, not only a colour.
  - The switch on a session that isn't one opens the dialog with both parts; `Make orchestrator` calls `setOrchestrator(id, true, null or the edit)`; `Cancel` and Esc change nothing. On an orchestrator it shows the instructions in use, `Save` (off while nothing changed) and `Stop being orchestrator`, which with sessions told by it says `Until they restart, lead-92 can still decide for: kid-1, kid-2.` An error stays in the dialog with the text intact.
  - The restart line's button is disabled with its reason as title unless idle; a click asks with spec §3's text, Cancel has the focus, unsent text adds `The text you typed there and didn't send is lost.`; confirmed, `restartSession` is called once, then `clearUnsent`; a `Blocked` or an error shows in the dialog.
  - An issue row shows `◆` before an orchestrator's name, and updates when only the flag changes (`who()` must cover it).
- [ ] **Step 3:** They fail; implement; `npm --prefix app run build` and `npm --prefix app test` pass.
- [ ] **Step 4:** Commit `feat(app): show, switch and restart orchestrators (#92)`.

### Task 6: Issues dropped on a session

**Files:** Modify `control.rs`, `issues.rs` (proto), `crates/rlyehd/src/{api,brief_work,briefs}.rs`, `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{bridge,protocol,graph}.ts`, `App.tsx`, `IssueDrag.tsx`, `StartDialog.tsx`, `AlertDialog.tsx`; test `tests/briefs.rs`, `briefs.rs`, `issue-drag.test.tsx`.

**Interfaces — produces:**
- `Request::CreateForIssue` gains `#[serde(default)] parent: Option<String>` and `#[serde(default)] anyway: bool`. A given parent must live in that workspace (else `bad_request`) and wins over the parent issue's session.
- `Blocked::AlreadyOn { session: String, name: String, issue: IssueRef }`: the parent is an orchestrator, `anyway` is false, and a session whose nearest orchestrator it is has the issue open. The orchestrator's own issue doesn't count.
- `Request::StartIssue` gains `#[serde(default)] replace: bool`: another open issue doesn't block it (the same one still does). The old link goes only when the new one is made, and `BriefBook::link_before(&self, id) -> Option<Entry>` / `put_back(&mut self, id, Entry) -> Vec<Action>` bring it back when typing fails.
- TypeScript: `createForIssue(workspace, key, position, opts?: { parent?: string; anyway?: boolean })`, `startIssue(id, key, unsent, replace = false)`.
- `graph.ts`: `newChildPosition(sessions, workspace, parentId): Pos | null`: `childPosition` among the homes; null in an arranged workspace.
- `AlertDialog` gains `others?: { label: string; onClick: () => void; disabled?: string }[]` (`disabled`: the reason, shown beside the button) and `first?: number`, the one that has the focus and the primary look instead of `close`.

- [ ] **Step 1:** Service tests in `tests/briefs.rs` (with the `gh` stub):
  - `an_issue_for_an_orchestrator_becomes_its_child`: while `lead*` is working → `Created`, parent `lead`, linked, first prompt is the tracker's phrase; `lead`'s holder got no input.
  - `the_drop_wins_over_the_parent_issue`: a sub-issue whose parent issue another session has → still `lead`'s child.
  - `one_already_on_it_is_named`: → `AlreadyOn` with that child; with `anyway: true` → `Created`; under a parent that is no orchestrator → `Created`.
  - `switching_replaces_the_link`: idle with #1 open, `replace` #2 → `Ok`, linked to #2. Working → `Blocked::Working`, still #1. #2 closed → `NotOpen`, still #1. Holder that takes no input → error, still #1. #1 on #1 → `HasIssue`.
- [ ] **Step 2:** App tests in `issue-drag.test.tsx`:
  - Over an orchestrator's card, open terminal or full-size, the image says `New child of lead-92`; over others nothing is added; over the canvas `New session` as before.
  - A drop there calls `createForIssue` with `parent: lead.id` and the position below it, also while it works or holds unsent text, and never `startIssue`. From full-size, you stay there.
  - `already_on`: dialog `web-858 is already working on #858`, focus on `Show that session`, then `New child anyway`, `Cancel`.
  - `has_issue` with another issue: focus on `New child session`; `Switch to #860` calls `startIssue(id, "#860", false, true)`; it is disabled with a reason while the session works, needs you, starts, runs no agent or holds unsent text, and changes while the dialog is open; `Cancel` and Esc do nothing.
  - `has_issue` with the same issue: only the text and `Show brief`.
  - A held or early Return (within `UNREAD_MS`) starts nothing.
- [ ] **Step 3:** They fail; implement; both suites pass. Commit `feat: issues dropped on an orchestrator become child sessions (#92)`.

### Task 7: Checklist and full check

**Files:** Create `docs/spike/orchestrator-checklist.md`; modify `docs/spike/claude-facts.md`.

- [ ] **Step 1:** Add to `claude-facts.md`: F8 the authority text works where a plain message doesn't; F9 `--system-prompt-snapshot off` is needed for a resume to follow the current text; F10 hang-up ends Claude and its background commands in about 1.2 s; F11 a session that was never prompted can't be resumed; F12 `/model` in a session changes the user's default in `~/.claude/settings.json`: never in a test.
- [ ] **Step 2:** Write the checklist for the user, with real Claude: create an orchestrator with edited instructions, ask it for them; edit them later and restart it; drop an issue on it while it works; the child reports to it and asks it, not the user, before a commit; switch it off, see the line on the child, restart it, and the child asks the user again; restart with an open terminal; an existing session from before the update is switched on and restarted; badge at the smallest zoom; "Switch to" and "New child session"; a reboot or logout keeps it all.
- [ ] **Step 3:** Run the two checks of the Global Constraints side by side, then `git diff --check main`. Commit `docs: checklist and Claude facts for orchestrators (#92)`.
