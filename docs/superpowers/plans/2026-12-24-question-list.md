# List of Open Questions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One list in the left menu with every question that waits for the user, one row each, and a Next button that leads through them.

**Architecture:** Claude registers questions with `cthux ask`. rlyehd keeps them on the asking session (`SessionInfo::asked`), so saving, restoring and announcing work as they do for the plain-text `question`. The app builds the list from the sessions alone, in one pure module (`waiting.ts`) that the list, Next and the bar at the terminal share.

**Tech Stack:** Rust (tokio, serde), React/TypeScript (vitest), zsh. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-24-question-list-design.md` (#128)

## Global Constraints

- The control protocol only grows; old `store.json` files load: every new field has `#[serde(default)]`. `cthux-holder` doesn't change.
- Only `agent/claude.rs` knows Claude's hooks and settings.
- Whatever decides about typing into a session keeps using `state` alone. Nothing is typed for the user, and the view never jumps by itself.
- Allowed without a prompt: `cthux ask`, `cthux answered`, `cthux questions`. Never `done` or `close`.
- A press on a new control takes no focus from a terminal (`onMouseDown` prevents the default); every control works with Tab.
- Tests use no real `claude` and no real `gh`. Never touch `~/.local/state/cthux`.
- Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`, below `LOCKED cargo …`. Not around `scripts/check.sh`. Never raise a time limit to get to green.
- `LOCKED cargo build --workspace` once before the first integration test. App tests and cargo runs don't depend on each other: run them side by side.
- A comment only gives a reason that the code can't show.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. The turn breaks off (Esc: only `idle_prompt` comes, or `StopFailure`): its questions count from then on, none stays "still writing" (Task 2).
2. rlyehd stops while a session has questions still being written or replied to, and the session is idle when it is back: they count (Task 2).
3. Claude runs `cthux answered 1 2` after the user has ticked 1 off: 2 closes, no error (Task 1).
4. Two orchestrators that are each other's ancestors, or an `about` session that is gone: every question still has a row (Task 5).
5. The question has line breaks, terminal escapes, quotes or umlauts: one clean line; the limit counts characters, not bytes (Task 1).

## Files

| File | Responsibility |
|---|---|
| `crates/cthux-proto/src/control.rs` | `AskedQuestion`, the four requests, version 13 |
| `crates/rlyehd/src/asked.rs` (new) | who may register and close which question, and its stages |
| `crates/rlyehd/src/registry.rs`, `store.rs`, `restore.rs`, `api.rs`, `children.rs` | saving, the turn's effect, refusals of `done` and `close` |
| `crates/rlyehd/src/agent/mod.rs`, `agent/claude.rs` | what a hook means for questions; the texts; the allow rule |
| `crates/rlyehd/tests/asked.rs` (new) | all of it through a real rlyehd |
| `crates/cthux-hook/src/ask.rs` | the three commands |
| `app/src-tauri/src/lib.rs`, `rlyeh_client.rs`, `app/ui/src/bridge.ts`, `protocol.ts` | `dismiss_question` and the new fields |
| `app/ui/src/waiting.ts` (new) | rows, groups, order, count, next: pure |
| `app/ui/src/WaitingList.tsx` (new) | the section above Sessions |
| `app/ui/src/AskedBar.tsx` (new) | the bar above a terminal |
| `app/ui/src/sessions.ts`, `notify.ts`, `orchestrator.ts`, `briefs.ts`, `keymap.ts`, `App.tsx`, `WorkspaceSidebar.tsx`, `FullSize.tsx`, `SessionNode.tsx`, `Canvas.tsx`, `styles.css` | using them |

---

### Task 1: Registering and closing questions in rlyehd

**Files:** Create `crates/rlyehd/src/asked.rs`, `crates/rlyehd/tests/asked.rs`. Modify `control.rs`, `store.rs`, `registry.rs`, `restore.rs`, `api.rs`, `lib.rs` (module), and every `SessionInfo { … }` literal. Test also in `crates/cthux-proto/tests/proto.rs`.

**Interfaces — produces:**

```rust
// control.rs; CONTROL_PROTO_VERSION = 13
#[serde(rename_all = "snake_case")]
pub enum AskedStage {
    /// The turn it was asked in goes on: its context isn't written yet.
    Writing,
    Open,
    /// The user has sent a prompt since; the agent hasn't said what that settled.
    Replied,
}
pub struct AskedQuestion {
    /// Unique across cthux, never used again.
    pub number: u64,
    pub text: String,
    /// The session it is about, if not the one that asks: its id, and its name then.
    pub about: Option<String>,
    pub about_name: Option<String>,
    /// Milliseconds since the epoch.
    pub at: u64,
    pub stage: AskedStage,
}
// SessionInfo and StoredSession, #[serde(default)]
pub asked: Vec<AskedQuestion>,

// Request
/// Session `by` registers a question to the user. `about`: the name of a session it leads.
/// `anyway`: also if that one has an open question itself.
AskUser { by: String, text: String, about: Option<String>, anyway: bool },   // op ask_user
/// Session `by` closes questions it asked. Ones closed already are fine.
CloseAsked { by: String, numbers: Vec<u64> },                                // op close_asked
ListAsked { by: String },                                                    // op list_asked
/// The user ticks off question `number` of session `id`, or, without one, its plain-text question.
DismissQuestion { id: String, number: Option<u64> },                         // op dismiss_question

// Response, for the first three
/// `number`: the new one. `open`: all that the session still has open, the new one included.
Asked { number: Option<u64>, open: Vec<AskedQuestion> },                      // type asked

// store.rs: Store.last_question: u64, top-level "last_question", written only when above 0

// asked.rs
pub const MAX_CHARS: usize = 500;
impl Service {
    pub fn ask_user(&self, by: &str, text: &str, about: Option<&str>, anyway: bool) -> Result<(u64, Vec<AskedQuestion>), String>;
    pub fn close_asked(&self, by: &str, numbers: &[u64]) -> Result<Vec<AskedQuestion>, String>;
    pub fn list_asked(&self, by: &str) -> Result<Vec<AskedQuestion>, String>;
    pub fn dismiss_question(&self, id: &str, number: Option<u64>) -> bool;
}
```

`Registry` holds `last_question`; at start it is the larger of the saved value and the highest number in any saved session. Optional request fields are left out of the JSON when empty, as in `CreateForIssue`.

**Rules and refusals** (exact texts; `name` as given):

| Case | Answer |
|---|---|
| `by` isn't a live session | `This session isn't one of cthux's.` |
| `about` isn't led by `by` | the refusals of `child_of`, which becomes `pub(crate)` |
| `about` has a question or dialog of its own (`may_ask`, or its `asked` isn't empty), not `anyway` | `gh-131 has an open question itself: "Which?". Leave it to that session, or use --anyway if yours is a different one.` For a dialog: its activity line; without one, `a dialog`. |
| the text is empty after cleaning | `The question is empty.` |
| more than 500 characters | `The question has 612 characters; at most 500 are possible. Put the context in your answer.` |
| `close_asked` with a number another session has open | `Question 7 isn't this session's.`; nothing closes |
| … a number above `last_question` | `There is no question 99.`; nothing closes |

The text is `clean_text`ed and its whitespace, line breaks included, collapsed to single spaces. A question starts as `Writing` when the session's state is `Working` or `NeedsYou`, else `Open`. Changes are saved and announced as `SessionUpdated` (`edit_in`).

- [ ] **Step 1: Failing protocol tests** in `proto.rs`: the JSON of the four requests, for example `{"op":"ask_user","by":"a","text":"Which?"}` and `{"op":"dismiss_question","id":"a","number":3}`; the `asked` response; a `SessionInfo` without `asked` loads with an empty list; the version is 13.
- [ ] **Step 2: Failing tests** in `tests/asked.rs`, with the helpers of `tests/children.rs` that it needs moved to `tests/common/mod.rs`:

```rust
fn a_question_is_registered_listed_and_closed()          // numbers 1, 2; list has both; close [1] leaves [2]
fn numbers_are_never_used_again()                        // ask, close, restart rlyehd, ask: 2
fn closing_one_that_the_user_ticked_off_is_fine()        // dismiss 1, close [1, 2]: Ok, none left
fn a_number_of_another_session_closes_nothing()          // and 99: "There is no question 99."
fn a_question_is_one_clean_line()                        // "a\n\x1b[31mb\"ü" → a b"ü ; 500 × "ü" accepted, 501 refused; "  \n" refused
fn only_the_orchestrator_asks_about_a_session()          // other session, itself, unknown name: refused
fn a_question_open_in_the_session_itself_is_not_asked_again() // plain text, dialog, registered: refused; anyway: accepted
fn the_user_ticks_off_a_plain_text_question()            // dismiss without number: question is None
fn questions_survive_a_restart_of_the_service()
```

- [ ] **Step 3:** Run `cargo test -p cthux-proto` and `LOCKED cargo test -p rlyehd --test asked`. Expected: FAIL (doesn't compile).
- [ ] **Step 4:** Implement the interfaces above.
- [ ] **Step 5:** Run both again, and `LOCKED cargo test -p rlyehd --lib store`. Expected: PASS.
- [ ] **Step 6:** Commit: `feat: rlyehd keeps the questions that sessions register (#128)`

### Task 2: What a turn does to the questions

**Files:** Modify `agent/mod.rs`, `agent/claude.rs` (`on_hook`), `registry.rs` (`update`, `agent_started`, `set_done`, `Hold`, discover and restore), `asked.rs`, `children.rs`. Test in `tests/asked.rs`, `tests/children.rs` and the unit tests of `registry.rs`.

**Interfaces — produces:**

```rust
// agent/mod.rs
pub enum AskedChange { /// The user sent something.
    Replied, /// Another conversation.
    Forgotten }
// HookOutcome
pub asked: Option<AskedChange>,

// SessionInfo and StoredSession, #[serde(default)]
/// Since when a dialog or a plain-text question waits, in milliseconds since the epoch.
pub waiting_since: Option<u64>,
/// SessionInfo only: how many questions the open dialog has.
pub dialog: u32,

// asked.rs
/// Questions whose turn is over count, whatever they were.
pub(crate) fn settle(asked: &mut [AskedQuestion]) -> bool;
```

**Rules:**
- `UserPromptSubmit` that is the user's own (where `question` becomes `Some(None)`): `Replied`, which moves `Open` to `Replied` and leaves `Writing`. `SessionStart` with `startup` or `clear`: `Forgotten`, which empties the list. Another agent, or another conversation of it (`switched || other_session` in `update`, and `agent_started`), also empties it.
- The turn is over (`News::turn_over`): `settle`, in the same `SessionUpdated` as the turn's plain-text question.
- `Hold` keeps and restores `asked` as it does `question`; so does restoring after a restart of the Mac. Whenever a session is loaded or restored and isn't `Working` or `NeedsYou`: `settle`.
- Nothing is forgotten during a restart by cthux.
- `set_done(true)` empties the asking session's list.
- `waiting_since`: set when `state == NeedsYou || question.is_some()` begins, kept while it lasts, else `None`. A change of it or of `dialog` is announced as `SessionUpdated`. `dialog` is the length of `HookOutcome::questions`, and 0 once the state isn't `NeedsYou`.
- `cthux done NAME` and `cthux close NAME` are refused while NAME has a registered question of any stage: `kid has an open question.` For one that the caller asked about NAME: `You asked the user about kid: "Which?" (3). Run cthux answered 3 once that is settled.`

- [ ] **Step 1: Failing tests**

```rust
// tests/asked.rs
fn a_question_counts_once_the_turn_is_over()             // Writing after ask, Open after Stop
fn a_turn_that_breaks_off_leaves_its_questions_open()    // idle_prompt; StopFailure
fn a_reply_leaves_the_questions_that_are_not_closed()    // 3 open, prompt: all Replied; close [1]; Stop: 2 and 3 Open
fn a_message_from_a_session_is_no_reply()                // the CROSS_OPEN form of tests/claude.rs: stays Open
fn clear_and_quitting_forget_the_questions()             // SessionStart clear; agent_started shell
fn a_restart_of_the_session_keeps_them()                 // Request::Restart
fn questions_count_after_rlyehd_was_away()               // stored as writing and as replied, state idle: Open
fn marking_as_done_closes_them()
fn since_when_a_session_waits()                          // set at PermissionRequest, same at a second one, None after PostToolUse; dialog 2 → 0
// tests/children.rs
fn a_registered_question_keeps_a_child_open()            // done and close; asked by the child, and about it
```

- [ ] **Step 2:** Run `LOCKED cargo test -p rlyehd --test asked --test children`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `LOCKED cargo test -p rlyehd`. Expected: PASS.
- [ ] **Step 5:** Commit: `feat: registered questions follow the turns of their session (#128)`

### Task 3: The commands, and what Claude is told

**Files:** Modify `crates/cthux-hook/src/ask.rs`, `agent/claude.rs` (texts, `install`), the comment in `assets/cthux.zsh`. Test in `crates/cthux-hook/tests/hook.rs`, `tests/claude.rs`, the unit test `the_texts`, `tests/children.rs` (the shim).

**Interfaces — consumes:** the requests and `Response::Asked` of Task 1.

| Command | Output on success |
|---|---|
| `cthux ask "Which?"` | `Question 3 is registered.` |
| `cthux ask --for gh-131 [--anyway] "Which?"` | `Question 3 is registered, about gh-131.` |
| `cthux answered 1 2` | `Closed.` |
| `cthux questions` | the open ones, or `No open questions.` |

`ask` lists the *others* that are open below its line, and `answered` those that are left, each as `  2 Merge #125 first?`, or `  2 (gh-131) Merge #125 first?`. Refusals go to stderr with exit code 1, as today. Wrong arguments, a number that isn't one, a question that starts with `-` and an unquoted question of several words print the usage, exit code 2; the usage gets these four lines:

```
  cthux ask "QUESTION"
  cthux ask --for NAME [--anyway] "QUESTION"
  cthux answered NUMBER…
  cthux questions
```

**Settings:** `claude-settings.json` gets, next to `hooks`:

```json
"permissions": { "allow": ["Bash(cthux ask:*)", "Bash(cthux answered:*)", "Bash(cthux questions:*)"] }
```

**Texts**, exact. `ASKS` goes at the end of `CHILD`, `CHILD_ASKS_USER`, and into the fixed part of every orchestrator right after `COMMANDS`; `PASSES_ON` follows it for orchestrators only:

```
ASKS: When you need an answer from the user, register each question on its own before you end your turn, with `cthux ask "QUESTION"`, and also write it in your answer, with what the user needs to know to decide. Once the user has replied, first run `cthux answered NUMBER` for each question that is settled. `cthux questions` lists the ones still open. Don't register a permission prompt or what you ask in a dialog.
PASSES_ON: Don't repeat a question that is open in a session below you. When you pass on a question of such a session, name it: `cthux ask --for NAME "QUESTION"`.
```

- [ ] **Step 1: Failing tests:** in `hook.rs`, a table of arguments → request JSON → output for each row above, the usage cases, and a refusal; in `the_texts`, both texts word for word at their places, and that a child's text has no `--for`; in `claude.rs`, that `permissions.allow` is exactly those three; in `children.rs`, `cthux ask` through the installed shim.
- [ ] **Step 2:** Run `LOCKED cargo test -p cthux-hook -p rlyehd --lib --test hook --test claude --test children`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run it again. Expected: PASS.
- [ ] **Step 5:** Commit: `feat: cthux ask, answered and questions, and Claude is told of them (#128)`

### Task 4: The app knows registered questions

**Files:** Modify `protocol.ts`, `bridge.ts`, `lib.rs` and `rlyeh_client.rs` of `app/src-tauri`, `sessions.ts`, `notify.ts`, `orchestrator.ts`, `briefs.ts`. Test in their `.test.ts` files.

**Interfaces — produces:**

```ts
// protocol.ts
export type AskedStage = "writing" | "open" | "replied";
export interface AskedQuestion { number: number; text: string; about: string | null; about_name: string | null; at: number; stage: AskedStage }
// SessionInfo: asked: AskedQuestion[]; waiting_since: number | null; dialog: number   (normalizeSession: [], null, 0)
// bridge.ts; Tauri command dismiss_question
export const dismissQuestion: (id: string, number: number | null) => Promise<void>;
// sessions.ts
/** The plain-text question to show: none while there are registered ones, which it mostly repeats. */
export const plainQuestion: (s: SessionInfo) => OpenQuestion | null;
```

**Rules:**
- `shownState`: `needs_you` if `plainQuestion(s)` or any `asked` with stage `open`; else `state`.
- `activityOf`: an open dialog first, then the first open registered question, then `plainQuestion`, then the activity.
- Notifier: one notice per `session_updated` in which registered questions go from `writing`, or from not being there, to `open`. The body is the first one's text, with ` (+2)` for two more. `replied` → `open` gives none. A new plain-text question gives none while `asked` isn't empty. The focus and first-sync rules stay.
- `cannotRestart`: null when `state` is `idle` and `question` is null, whatever is registered.

- [ ] **Step 1: Failing tests:** `sessions.test.ts` (each stage, with and without a plain question), `notify.test.ts` (three questions of one turn: one notice, `Which? (+2)`; replied → open: none; a reminder in plain text: none; focused: none), `orchestrator.test.ts` (idle with a registered question can restart, with a plain one can't), `briefs.test.ts` (the order of `activityOf`), `protocol.test.ts` (a session of an older service).
- [ ] **Step 2:** Run `npm --prefix app test -- sessions notify orchestrator briefs protocol`. Expected: the new ones FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run it again, with `npm --prefix app run build` and `LOCKED cargo test -p cthux-app` side by side. Expected: PASS.
- [ ] **Step 5:** Commit: `feat: a registered question shows as "needs you" in the app (#128)`

### Task 5: The list and Next

**Files:** Create `waiting.ts`, `waiting.test.ts`, `WaitingList.tsx`, `waiting-list.test.tsx`. Modify `folds.ts`, `keymap.ts`, `App.tsx`, `WorkspaceSidebar.tsx`, `FullSize.tsx`, `SectionFold.tsx` (a count), `styles.css`.

**Interfaces — produces:**

```ts
// waiting.ts
export interface WaitingRow {
  key: string;                       // `${asker}:${number}`, `${asker}:dialog`, `${asker}:text`
  /** Whose terminal answers it. */
  asker: SessionInfo;
  /** Under which session it stands: the one it is about if that is live, else the asker. */
  under: SessionInfo;
  kind: "asked" | "text" | "dialog";
  number: number | null;
  text: string;
  /** Further questions of the same dialog. */
  more: number;
  since: number;
  /** Listed, but not waiting for the user now. */
  dim: "writing" | "replied" | null;
}
export interface WaitingGroup { session: SessionInfo; rows: WaitingRow[]; below: WaitingGroup[] }
export function waitingRows(sessions: SessionInfo[], briefs: Briefs): WaitingRow[];
export function waitingGroups(sessions: SessionInfo[], rows: WaitingRow[]): WaitingGroup[];
export const waitingCount: (rows: WaitingRow[]) => number;           // without dim ones
/** The session to go to after `current`; null: nobody waits, or only `current` does. */
export function nextWaiting(rows: WaitingRow[], current: string | null): string | null;
export function waitedFor(since: number, now: number): string;       // "now" under 1 min, "4m", "2h", "3d"
// folds.ts: WAITING_FOLD = "cthux.fold.waiting";  keymap.ts: AppAction "next-waiting", ⌘J
```

**Rules:**
- A session gives a row per registered question, and one more for its dialog (`state === "needs_you"`, text from `activityOf`, `more = dialog - 1`) or else its `plainQuestion`. Rows sort by `since`, then by number; a missing `waiting_since` counts as the oldest.
- A group stands below that of the nearest orchestrator (`orchestratorOf`) that has a group, else on top. If that makes a loop, its members stand on top. Groups sort by the oldest row in them or below them, dim ones included.
- `nextWaiting`: askers of rows that aren't dim, each once, at its oldest such row. After `current` comes the next in that order, then from the start. If `current` isn't among them: the first.
- Going there is `goToSession`, for a row, Next and ⌘J alike. `current` is the session shown full-size, else the selected one.
- The section stands above Sessions. Heading: `Waiting for you` with the count, and **Next ▸** beside it, disabled when `nextWaiting` is null, `title="Next one that waits for you (⌘J)"`. The heading without rows: `Nothing is waiting for you`, no Next. Folded, it keeps count and Next.
- A row: a button with the text on at most two lines, `+2` if `more`, the time; `title` is the whole text. A group's heading is the session's name; a row whose asker isn't `under` says `asked by lead-92`. Dim rows say `still writing` or `replied` instead of the time. ✓ (`aria-label="Answered: Which?"`) on `asked` and `text` rows calls `dismissQuestion`. Times are brought up to date every 30 s while there are rows.
- The section scrolls by itself and takes at most a third of the sidebar's height.
- Full-size header: the same Next button with the count, there only when `nextWaiting` isn't null.

- [ ] **Step 1: Failing tests** in `waiting.test.ts`: rows of each kind and stage; a dialog of three gives `more: 2`; a reminder in plain text gives no row; a question about a live session stands under it, and about one that is gone under its asker; a child's group is below its orchestrator's only if that has rows; two orchestrators above each other keep all rows; the group order with the oldest question in a child; `nextWaiting` from null, from the middle, from the last, from a session that doesn't wait, with only `current`, and with only dim rows; `waitedFor` at 59 s, 60 s, 59 min, 60 min and 24 h.
- [ ] **Step 2: Failing tests** in `waiting-list.test.tsx`, with the fakes of `session-list.test.tsx`: a click on a row passed on by `lead` opens `lead`'s terminal; one in another workspace switches there, and in full-size stays full-size; ⌘J goes there from the canvas, from full-size and from inside a terminal, and does nothing with a dialog open; answering makes nothing jump; ✓ calls `dismissQuestion("a", 3)`, and `("a", null)` for a plain question; a dialog's row has no ✓; the fold is remembered; a press on Next keeps the terminal's focus.
- [ ] **Step 3:** Run `npm --prefix app test -- waiting keymap`. Expected: FAIL.
- [ ] **Step 4:** Implement.
- [ ] **Step 5:** Run `npm --prefix app test` and `npm --prefix app run build`. Expected: PASS.
- [ ] **Step 6:** Commit: `feat: one list of everything that waits for you, and Next (#128)`

### Task 6: The question above its terminal

**Files:** Create `AskedBar.tsx`, `asked-bar.test.tsx`. Modify `FullSize.tsx`, `SessionNode.tsx`, `Canvas.tsx`, `App.tsx`, `styles.css`.

**Interfaces — produces:** `NodeActions.goTo: (id: string) => void`, and `goToSession` as prop `onGoTo` of `Canvas` and `FullSize`.

```ts
export function AskedBar(props: { session: SessionInfo; sessions: SessionInfo[]; onGoTo: (id: string) => void }): JSX.Element | null;
```

**Rules:** It lists the session's own `asked`, as number and text, `replied` ones dimmed, each with ✓; ones still `writing` are left out. Below them the ones other sessions asked about it, as `asked by lead-92`, a button that goes there, without ✓. With neither it renders nothing. It stands between header and terminal and takes its space from the terminal, at most three lines high, then it scrolls. On the canvas the node keeps its size. Its presses don't reach React Flow or the terminal, and leave the focus alone.

- [ ] **Step 1: Failing tests:** the bar's content for each stage; ✓ calls `dismissQuestion`; `asked by lead-92` goes to `lead-92`; no bar without questions; on the canvas and in full-size the terminal stays mounted when the bar comes and goes (`attach` is called once).
- [ ] **Step 2:** Run `npm --prefix app test -- asked-bar`. Expected: FAIL.
- [ ] **Step 3:** Implement. The sessions come from `SessionsContext` in `SessionNode`, as for `ledBy`; the memo on a node must not hide a change of another session's questions.
- [ ] **Step 4:** Run `npm --prefix app test` and `npm --prefix app run build`. Expected: PASS.
- [ ] **Step 5:** Commit: `feat: a session's open questions stand above its terminal (#128)`

### Task 7: Check and signoff

**Files:** Create `docs/spike/question-list-checklist.md`.

- [ ] **Step 1:** Write the checklist, each point with what to do and what to see: the four points of the spec's "Done when"; an orchestrator with two sessions that registers reliably; `cthux ask` with quotes, `?` and an umlaut in the question gives no permission dialog, in the default mode and in auto mode; `cthux close` still asks where it did before; the user's own permission rules still apply next to cthux's.
- [ ] **Step 2:** Run `scripts/check.sh`. Expected: scripts, app and rust pass.
- [ ] **Step 3:** Commit: `docs: what to try for the list of open questions (#128)`
- [ ] **Step 4:** Run `scripts/signoff.sh up` and ask the user to try the checklist. If the allow rule doesn't match in real use, change the rule and its test, never widen it past the three commands.
