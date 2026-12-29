# Dialogs in the Panel Implementation Plan (#187, second pull request)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The user allows, denies and answers Claude's own dialogs in a session's panel, without opening its terminal.

**Architecture:** Claude runs `cthux-hook` for a dialog and takes its output as the decision. For a `PermissionRequest`, the hook sends a new request, `hold_dialog`, and waits on the connection. `rlyehd` keeps the dialog in memory with the sending half of a channel, tells the app about it, and answers the hook when the user decides or the dialog is over. The Claude adapter turns the payload into a neutral `DialogInfo` and the decision into Claude's JSON; the hook prints it unread.

**Tech Stack:** Rust (serde, tokio), Tauri 2, React with TypeScript, Vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-26-child-panel-design.md`, section 4 and its goals and anti-goals. Measured: `docs/spike/claude-facts.md`, F14 to F21.

## Global Constraints

- cthux never decides by itself: a decision is only sent after a click (or ⌘↩ in a field) in the app.
- The hook prints nothing but a decision, and never stops Claude: any error ends it silently with 0.
- Only what was shown in full can be allowed: input up to 1 MiB, else without Allow and Deny.
- The full input is only in memory while the dialog waits, and only in the panel. Lists, notifications, briefs, logs and saved files keep the masked line of today.
- Only the Claude adapter knows Claude's hooks and JSON. The protocol only grows; `cthux-holder` doesn't change; a new app with an old `rlyehd` and the reverse work as today.
- `Elicitation`, `ExitPlanMode` and the trust question stay in the terminal.
- All other hooks keep their budget of 300 ms.
- Tests use no real Claude. Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`.

## Decisions made here

| Decision | Why |
|---|---|
| A dialog waits only while an app is subscribed. When the last one goes, waits end after 5 s. | A background agent's dialog isn't in the terminal while the hook waits (F18). The 5 s let the app reconnect or reload. |
| Allow, Deny and Send of a dialog do nothing for 500 ms after the dialogs in the panel changed. | When one goes, the next moves up under the mouse: a second click would allow what nobody read. |
| `PostToolUse` is matched by agent, tool and a hash of the input that the hook makes before it cuts anything. | The payloads of the two events are cut differently. |
| Running sessions get this at once, but for 10 minutes per dialog; after a restart for a day. | They already use the shared `cthux-hook`; only the time limit is read at their start. After it, the dialog is in the terminal. |
| The text before a dialog is shown for the main agent only. | A background agent's words are in another file. |

## Review Focus

1. Two dialogs, the user double-clicks **Allow** on the first: the second must not be allowed. (Task 5)
2. The app is quit, or `rlyehd` killed, while a background agent's dialog waits: it must appear in the terminal. (Tasks 2 and 3)
3. A command with a secret, or with invisible or direction-changing characters: shown as it will run, with such characters made visible, and never in a log or a saved file. (Tasks 2 and 5)
4. The user answers in the terminal while they have written a reason in the panel: the panel says so, and nothing is sent. (Task 5)
5. A question with the same text twice in one choice dialog, or with no options: Claude's `answers` go by text, so such a dialog must be left to the terminal. (Task 2)

## Files

| File | Responsibility |
|---|---|
| `crates/cthux-proto/src/dialogs.rs` (new) | `DialogInfo` and what belongs to it |
| `crates/cthux-hook/src/hold.rs` (new), `main.rs` | waits for a decision and prints it |
| `crates/rlyehd/src/dialogs.rs` (new) | the waiting dialogs: hold, answer, end |
| `crates/rlyehd/src/agent/{mod,claude}.rs` | payload → dialog, decision → output, the text before it |
| `crates/rlyehd/src/{api,registry}.rs` | the connection that waits; which reports end a dialog |
| `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{bridge,protocol}.ts` | pass it on |
| `app/ui/src/dialogs.ts` (new) | the app's list of dialogs, drafts |
| `app/ui/src/DialogBlock.tsx` (new) | a permission prompt or a choice dialog in the panel |

---

### Task 1: The protocol

**Files:** Create `crates/cthux-proto/src/dialogs.rs`. Modify `control.rs`, `app/ui/src/protocol.ts`. Test: `crates/cthux-proto/tests/proto.rs`, `app/ui/src/protocol.test.ts`.

**Produces** (snake_case in JSON; version 18):

```rust
pub struct DialogInfo {
    pub id: u64,                 // unique while rlyehd runs
    pub at: u64,                 // milliseconds since the epoch
    pub background: bool,        // from a background agent
    pub said: Option<String>,    // what the agent wrote before it
    pub cut: bool,               // not in full: only the terminal can answer
    pub ask: DialogAsk,
}
#[serde(tag = "kind")]
pub enum DialogAsk {
    Permission { tool: String, note: Option<String>, detail: PermissionDetail },
    Choice { questions: Vec<ChoiceQuestion> },
}
#[serde(tag = "kind")]
pub enum PermissionDetail {
    Command { command: String },
    Write { file: String, content: String },
    Edit { file: String, old: String, new: String, all: bool },
    Other { input: String },     // indented JSON
}
pub struct ChoiceQuestion { pub text: String, pub header: Option<String>, pub multiple: bool, pub options: Vec<ChoiceOption> }
pub struct ChoiceOption { pub label: String, pub description: Option<String> }
#[serde(tag = "decision")]
pub enum DialogDecision {
    Allow,
    Deny { reason: Option<String> },
    Choose { answers: Vec<String> },   // one per question, in order
    Terminal,                          // ends the wait without a decision
}
```

- `Request::HoldDialog { id, payload, agent }`: as `Hook`, answered only when it is decided or over, with `Response::DialogOutput { output: Option<String> }`.
- `Request::AnswerDialog { id, dialog: u64, decision }`: `Ok`, or `Error` with `Already answered in the terminal.`
- `Request::ListDialogs` → `Response::Dialogs { sessions: Vec<SessionDialogs> }`; `Event::Dialogs { session: String, dialogs: Vec<DialogInfo> }`, always the whole list of a session, oldest first.
- `SessionInfo.dialogs: u32` (default 0): how many wait for the panel.

- [ ] **Step 1:** `v18_shapes` pins the JSON of each request, both responses, the event and one `DialogInfo` per variant; an old session gives `dialogs == 0`. In TypeScript, `normalizeSession` fills `dialogs: 0`.
- [ ] **Step 2:** `cargo test -p cthux-proto` fails to compile. **Step 3:** implement. **Step 4:** it passes, with `npm --prefix app test -- protocol` and `npm --prefix app run build`.
- [ ] **Step 5: Commit** `feat: the protocol knows dialogs that wait (#187)`.

### Task 2: The service holds a dialog

**Files:** Create `crates/rlyehd/src/dialogs.rs`, `crates/rlyehd/tests/dialogs.rs`. Modify `agent/mod.rs`, `agent/claude.rs`, `api.rs`, `registry.rs`.

**Produces:**
- `AgentAdapter::dialog(&self, payload: &Value) -> Option<Dialog>`, default `None`; `Dialog { ask: DialogAsk, cut: bool, agent: Option<String>, input: Option<String> }` (`agent`: the background agent's id; `input`: the hook's hash).
- `AgentAdapter::dialog_output(&self, payload: &Value, decision: &DialogDecision) -> Option<String>`: Claude's JSON of F14 and F15; `None` for `Terminal`. `Err`-like cases (a wrong number of answers) are refused before, by `Service::answer_dialog`.
- `AgentAdapter::ends_dialog(&self, payload: &Value) -> Option<Ends>`; `Ends::One { agent, tool, input }` for `PostToolUse` and `PostToolUseFailure`, `Ends::Main` for `Stop`, `StopFailure`, `UserPromptSubmit`, `SessionStart`.
- `AgentAdapter::said_before(&self, payload: &Value) -> Option<String>`: the last text of the current turn from the last 1 MiB of `transcript_path`; tried at 0, 150 and 400 ms, and the list is sent again when it is there.
- `Service::hold_dialog(self: &Arc<Self>, id, agent, payload) -> Option<oneshot::Receiver<Option<String>>>`: applies the report as `apply_hook` does; `None`: nobody waits (no dialog, no subscriber, `ExitPlanMode`), and the hook gets `output: None` at once.
- `Service::answer_dialog(&self, id, dialog, decision) -> Result<(), String>`; `Service::end_dialogs(&self, id, …)`; `Service::dialogs() -> Vec<SessionDialogs>`.
- `HOOK_EVENTS` gets `PostToolUseFailure`, which changes nothing else than that. The settings give `PermissionRequest` `"timeout": 86400`.

**Behaviour:** in `connection`, a held dialog waits for the decision **or** the end of the connection, which ends the dialog. `input_seen` ends one only if it is the session's single one, of the main agent, and a permission prompt. After a decision from the panel, a session whose dialogs are all gone goes on as after `input_seen`. When the last subscriber is gone for 5 s (`CTHUX_APP_GONE_MS`), all waits end. Texts are cleaned of nothing: characters that `clean_text` would drop become `\u{…}`, so that what is shown is what will run.

- [ ] **Step 1: Failing tests** in `tests/dialogs.rs`, over real sockets, with `hold(&d, id, payload)` that sends `HoldDialog` on a connection of its own and returns it unread:

```rust
#[test]
fn a_permission_prompt_waits_and_takes_the_decision() {
    let d = daemon(WAITS);
    let s = lead(&d);
    let app = subscriber(&d);
    let mut hook = hold(&d, &s.id, bash("ls -la", None));
    let dialog = one_dialog(&app, &s.id);
    assert_eq!(dialog.ask, permission("Bash", PermissionDetail::Command { command: "ls -la".into() }));
    assert_eq!(session(&d, &s.id).dialogs, 1);
    assert_eq!(answer(&d, &s.id, dialog.id, DialogDecision::Deny { reason: Some("use the other folder".into()) }), Response::Ok);
    assert_eq!(hook.output(), Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest",
        "decision": {"behavior": "deny", "message": "use the other folder"}}})));
    assert_eq!((session(&d, &s.id).dialogs, session(&d, &s.id).state), (0, SessionState::Working));
    assert_eq!(refusal(answer(&d, &s.id, dialog.id, DialogDecision::Allow)), "Already answered in the terminal.");
}
```

Further ones, by name, each with the assertion it says: `allow_without_a_reason`; `choices_go_back_by_their_question` (F15's JSON, original `questions` kept, several joined by the app with `", "`); `a_wrong_number_of_answers_is_refused`; `the_tool_that_ran_ends_it` (`PostToolUse` and `PostToolUseFailure`, same agent, tool and hash; another hash doesn't); `a_new_prompt_ends_the_main_agents_but_not_a_background_ones`; `a_key_ends_only_a_single_permission_prompt`; `the_hook_that_goes_ends_it`; `nobody_there_answers_at_once` (no subscriber); `an_app_that_goes_ends_all_but_one_that_comes_back_in_time_doesnt`; `plan_approval_is_left_to_the_terminal`; `equal_questions_or_none_to_choose_are_left_to_the_terminal`; `what_it_said_before_comes_with_it`; `hidden_characters_are_shown`; `nothing_of_it_is_saved_or_logged` (a marker in the command is in no file below `CTHUX_HOME`); `an_edit_a_write_and_any_other_tool`; `a_cut_one_can_only_go_to_the_terminal`.

- [ ] **Step 2:** `cargo test -p rlyehd --test dialogs` fails to compile. **Step 3:** implement. **Step 4:** it passes under the lock, with `--lib`, `--test claude` and `--test briefs`.
- [ ] **Step 5: Commit** `feat: the service holds Claude's dialogs for the app (#187)`.

### Task 3: The hook waits

**Files:** Create `crates/cthux-hook/src/hold.rs`. Modify `main.rs`. Test: `crates/cthux-hook/tests/hook.rs`.

**Produces:** `hold::run(id: String, agent: Agent, input: Vec<u8>)`. Only for `hook <agent>` with `hook_event_name` `PermissionRequest`.
- The input is sent uncut if the request is at most 1 MiB; else cut as today, with `"cthux_cut": true`.
- For `PermissionRequest`, `PostToolUse` and `PostToolUseFailure` the payload gets `cthux_input`: a hash of `tool_input` before cutting, for `AskUserQuestion` of its `questions` only, as the answers are added later.
- It prints `output` and ends with 0. Without a service, with an error response, or when the connection ends: nothing. If the service doesn't know `hold_dialog`, it sends the same payload as `hook`.

- [ ] **Step 1: Failing tests** with the fake service of `hook.rs`: `a_permission_request_waits_and_prints_the_decision` (answered after 1 s, longer than the budget); `it_prints_nothing_when_the_service_goes`; `…when_there_is_none`, within 300 ms; `an_older_service_gets_the_plain_report`; `a_big_input_goes_whole_and_a_huge_one_is_marked`; `both_reports_of_one_call_have_the_same_hash`, also with `answers` added; `every_other_report_still_ends_in_time`.
- [ ] **Step 2:** `cargo test -p cthux-hook` fails. **Step 3:** implement. **Step 4:** it passes. One end-to-end test in `tests/dialogs.rs`: the real `cthux-hook` as a child process, answered by `AnswerDialog`, and with `rlyehd` killed it ends with 0 and no output.
- [ ] **Step 5: Commit** `feat: the hook waits for the user's decision (#187)`.

### Task 4: The app knows the dialogs

**Files:** Create `app/ui/src/dialogs.ts`, `dialogs.test.ts`. Modify `rlyeh_client.rs`, `lib.rs`, `bridge.ts`, `App.tsx`, `sessions.ts`, `waiting.ts`, `panel.ts` and their tests.

**Produces:**
- Tauri command and `bridge.ts`: `answerDialog(id: string, dialog: number, decision: DialogDecision): Promise<void>`. `subscribe` replays `ListDialogs` as `dialogs` events, as it does for briefs; an older service without it is no error.
- `type Dialogs = Map<string, DialogInfo[]>`; `reduceDialogs(d: Dialogs, ev: Event): Dialogs` (an empty list and `session_removed` delete).
- `PanelView.dialogs: DialogInfo[]`. `PanelView.dialog` (the text that leads to the terminal) is filled only if the session is `needs_you` and `dialogs` is empty.
- `shownState`: `needs_you` also while `dialogs > 0`. `waitingRows`: such a session has its dialog row, with `more` for the further ones.
- `diffLines(old: string, now: string): { sign: "-" | "+"; text: string }[]`: all old lines, then all new ones.

- [ ] **Step 1: Failing tests:** `a background dialog of an idle session needs you`; `the terminal text gives way to a dialog that can be answered`; `replaces a session's list, and drops it with the session`; `an idle session with a dialog has a row, and Next goes there`.
- [ ] **Step 2–4:** red, implement, green: `npm --prefix app test`, `npm --prefix app run build`, `cargo build --workspace`.
- [ ] **Step 5: Commit** `feat: the app knows the dialogs that wait (#187)`.

### Task 5: Dialogs in the panel

**Files:** Create `app/ui/src/DialogBlock.tsx`, `dialog-block.test.tsx`. Modify `SessionPanel.tsx`, `StartDialog.tsx`, `App.tsx`, `styles.css`.

**Produces:** `DialogBlock({ session, dialog, settled, onBusy, onTerminal })`; `settled` is false for 500 ms after the ids of the panel's dialogs changed.

**What it shows** (exact texts):
- Heading: `Wants to use {tool}`; a choice dialog: `Asks you to choose`. Below it, `from a background agent` if it is one, and `said` in a `Context`.
- Permission: `note`, then the command, or the file and its content or changed lines, in a scrollable monospace block of at most 320 px. A field **Why not?** (1000 characters), **Answer in the terminal**, **Deny**, **Allow**. With text in the field, Allow is off, as in the signoff.
- Choice: per question a `<fieldset>` with its text as the legend, radio buttons or checkboxes with label and description, and **Something else** with a field. **Send** is on once each question has an answer. Ticked ones and the field's text are joined with `", "` in the order shown.
- `cut`: `Too long to show in full.` and only **Answer in the terminal**.
- A refusal of the service is an alert in the block. A dialog that goes while its block has a draft leaves the line `Answered in the terminal.` until the panel shows something else.

**Behaviour:** dialogs stand above the questions, oldest first. ⌘↩ in **Why not?** denies, in a choice sends; nothing allows by ⌘↩. Opened by key, a panel with a permission prompt focuses itself, not a button. Drafts live by dialog id. **Answer in the terminal** sends `Terminal`, closes the panel and goes there. In `StartDialog`, `needs_you` offers **Answer**, which opens the panel.

- [ ] **Step 1: Failing tests:**

```tsx
it("a second click doesn't allow the dialog that moves up", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await openWith("a", [bash(1, "ls"), bash(2, "rm -rf build")]);
  await wait(500);
  await click(allow(0));
  await dialogs("a", [bash(2, "rm -rf build")]);
  await click(allow(0));
  expect(vi.mocked(answerDialog).mock.calls).toEqual([["a", 1, { decision: "allow" }]]);
  await wait(500);
  await click(allow(0));
  expect(answerDialog).toHaveBeenLastCalledWith("a", 2, { decision: "allow" });
});
```

Further ones, by name: `denies with the reason, and can't allow then`; `⌘↩ never allows`; `sends the choices in order, also one's own words`; `Send waits for every question`; `a cut one offers only the terminal`; `the terminal ends the wait and closes the panel`; `says that it was answered in the terminal, and keeps nothing to send`; `opened by key, no button has the focus`; `a held Enter presses once`; `an edit shows its old and new lines`; `Answer in the dialog of a dropped issue opens the panel`.

- [ ] **Step 2–4:** red, implement, green, as in Task 4. Look at it in the browser: a long command, an edit, a choice with four options, two dialogs at once.
- [ ] **Step 5: Commit** `feat: Claude's dialogs are answered in the panel (#187)`.

### Task 6: Handbook, pictures, checklist

**Files:** Modify `docs/handbook/02-finding-sessions.md`, `06-issues.md`, `07-orchestrators.md`, their specs, `e2e/support/stubs/claude`, `e2e/support/test.ts`, `docs/spike/child-panel-checklist.md`.

- [ ] **Step 1:** The stand-in Claude runs a `PermissionRequest` hook in the background and writes what it prints to `play/<name>/<n>.out`; `ClaudePlayer` gets `wants(tool: string, input: object)` and `decided(): Promise<unknown>`. The step counts as played once the hook runs.
- [ ] **Step 2:** Chapter 02: `waiting.dialog` now says that you answer it in the panel. Chapter 07 gets "Allow what Claude wants to do", with `dialogs.allow`, `dialogs.deny`, `dialogs.choose`, `dialogs.own-words`, `dialogs.terminal`, `dialogs.said`, `dialogs.app-closed`. Chapter 06, line 42: **Answer**. What stays in the terminal is named: plan approval, "Do you trust this folder?", forms of MCP servers, and what is too long.
- [ ] **Step 3:** A test for each claim, asserting `decided()`. Pictures `permission-panel` and `choice-panel`; look at each. Break one expectation of each new test once.
- [ ] **Step 4:** Checklist for a real Claude: allow, deny with a reason, a choice, own words; two background agents; answering in the terminal first; quitting cthux while a background agent waits; a session from before the update; auto mode.
- [ ] **Step 5:** `npm --prefix e2e test`, `npm --prefix e2e run check`. **Commit** `docs: the handbook answers dialogs in the panel (#187)`.

### Task 7: Check and signoff

- [ ] **Step 1:** `scripts/check.sh` passes. **Step 2:** `scripts/signoff.sh up`; ask the user to try the checklist. **Step 3:** once they agree, push, `gh pr create` with `Closes #187`, and the trial merge.
