# Closing Finished Children Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An orchestrator can mark a finished child ✓ and close it with `cthux done` and `cthux close`, as part of the project's own cleanup after a merge.

**Architecture:** Two new control requests that rlyehd checks: the caller must be the child's nearest orchestrator, and a close needs a ✓ed, idle child. The command `cthux` is a small script in `bin/shim` that runs the installed `cthux-hook` in a new mode that prints and has an exit code. The app tells rlyehd about unsent text, which only it knows.

**Tech Stack:** Rust (tokio, serde), React/TypeScript (vitest), zsh.

**Spec:** `docs/superpowers/specs/2026-12-24-close-children-design.md` (#114)

## Global Constraints

- The control protocol only grows. `cthux-holder` doesn't change.
- No `--force`. A refusal says why.
- Tests use no real `claude` and no real `gh`. Never touch `~/.local/state/cthux`.
- Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`, below written as `LOCKED cargo …`. Not around `scripts/check.sh`. Never raise a time limit to get to green.
- Run `LOCKED cargo build --workspace` once before the first integration test: they start the built `rlyehd`, `cthux-holder` and `cthux-hook`.
- App tests and cargo runs don't depend on each other: run them side by side.
- A comment only gives a reason that the code can't show.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. The child ignores the hang-up: `close` still ends it and only then answers (Task 2).
2. rlyehd stops while a child is being closed: the child doesn't come back (Task 2).
3. The caller names itself, its own orchestrator, a grandchild with an orchestrator in between, or a name that doesn't exist: refused, nothing changes (Task 1).
4. The caller was switched off as orchestrator, but its Claude still has the old text: refused (Task 1).
5. rlyehd restarts while text is unsent: it knows of the text again once the app has reconnected (Task 3).

## Files

| File | Responsibility |
|---|---|
| `crates/cthux-proto/src/control.rs` | the three requests, version 10 |
| `crates/rlyehd/src/children.rs` (new) | who may mark and close whom, and the closing |
| `crates/rlyehd/src/registry.rs` | `unsent`, and ending one noted session so that it can be awaited |
| `crates/rlyehd/src/briefs.rs`, `brief_work.rs` | a newly linked issue takes the ✓ off |
| `crates/rlyehd/tests/children.rs` (new) | all of it through a real rlyehd |
| `crates/cthux-hook/src/main.rs`, `src/ask.rs` (new) | the `ask` mode |
| `crates/rlyehd/assets/cthux.zsh` (new), `shell_integration.rs` | `bin/shim/cthux` |
| `app/ui/src/unsent.ts`, `App.tsx`, `bridge.ts`, `protocol.ts`, `app/src-tauri/src/lib.rs`, `rlyeh_client.rs` | telling rlyehd about unsent text |
| `crates/rlyehd/src/agent/claude.rs` | what orchestrators are told |
| `.claude/skills/after-merge/SKILL.md`, `CLAUDE.md` | this repository's workflow |

---

### Task 1: Marking a child

**Files:** Modify `control.rs`, `api.rs`, `lib.rs` (module), `briefs.rs`, `brief_work.rs`; create `children.rs`, `tests/children.rs`; test also in `crates/cthux-proto/tests/proto.rs`.

**Interfaces — produces:**

```rust
// Request (ops `mark_child`, `close_child`, `set_unsent`); CONTROL_PROTO_VERSION = 10
/// Orchestrator `by` marks the session called `name`, for which it decides, as done, or not.
MarkChild { by: String, name: String, done: bool },
/// Orchestrator `by` ends it. Answered once its processes are gone.
CloseChild { by: String, name: String },
/// Whether the session's prompt holds text that the user hasn't sent.
SetUnsent { id: String, unsent: bool },

// children.rs
impl Registry { fn child_of(&self, by: &str, name: &str) -> Result<&SessionInfo, String>; }
impl Service  { pub fn mark_child(&self, by: &str, name: &str, done: bool) -> Result<(), String>; }

// briefs.rs: the sessions that got an issue linked since the last call; not saved
impl BriefBook { pub fn take_linked(&mut self) -> Vec<String>; }
```

All three answer `Ok`, or `Error { code: BadRequest, message }` with the texts below. In this task `CloseChild` and `SetUnsent` answer `bad_request("not yet")`; Tasks 2 and 3 replace that.

`child_of` finds the child by its name among the live sessions, and its orchestrator with `authority::of(id, &nodes).above`. Its refusals, in this order (`NAME` as given):
- `by` isn't live: `This session isn't one of cthux's.`
- `by` has no `orchestrator` flag: `This session isn't an orchestrator.`
- no live session of that name: `There is no session "NAME".`
- its nearest orchestrator is another one, or none: `This session doesn't decide for "NAME".`

`mark_child(done: true)` is also refused if the child has `question` or is in `NeedsYou`: `NAME has an open question.` Check and change happen under one lock.

- [ ] **Step 1: Failing protocol test** `child_requests_roundtrip` in `proto.rs`: each request to its JSON and back, e.g. `{"op":"mark_child","by":"a","name":"kid","done":true}`, `{"op":"close_child","by":"a","name":"kid"}`, `{"op":"set_unsent","id":"a","unsent":true}`; `assert_eq!(CONTROL_PROTO_VERSION, 10)`. The older `assert_eq!(…, 9)` becomes `>= 9`.
- [ ] **Step 2: Failing integration tests** in `tests/children.rs`. Copy the small helpers it needs from `tests/orchestrator.rs`, as the test files here do. Tree: `lead` (orchestrator) → `kid`, `mid` (orchestrator) → `grandkid`; `other` (orchestrator) beside it.

```rust
#[test] fn an_orchestrator_marks_its_child()        // Ok; session.done; done:false takes it off; saved in store.json
#[test] fn only_its_own_children()                  // each refusal above, word for word: by "nope", by kid, name "nope",
                                                    // lead→grandkid, lead→lead, mid→lead, other→kid; nobody's `done` changed
#[test] fn not_after_it_was_switched_off()          // set(lead, false) → "This session isn't an orchestrator."
#[test] fn an_open_question_stays_visible()         // Stop hook whose last message asks (as in tests/service.rs) → refused, question still there
#[test] fn a_new_issue_takes_the_mark_off()         // with_issue(): ✓, StartIssue #858 → done == false
#[test] fn a_message_leaves_the_mark()              // ✓, then UserPromptSubmit "run the migrations" and Stop → done == true
```

- [ ] **Step 3:** `LOCKED cargo test -p cthux-proto child_requests` and `LOCKED cargo test -p rlyehd --test children`: they fail to compile, for the missing requests.
- [ ] **Step 4: Implement.** `Entry::link` in `briefs.rs` is where every link is made: its `BriefBook` callers (`found`, `take_over`, `accept`) note the session when the linked key is there and wasn't linked and open before. `Service::carry_out`, which runs after each of them, first drains `take_linked` and takes the ✓ off sessions that have it, through the same `edit` that `set_done` uses.
- [ ] **Step 5:** The same commands and `LOCKED cargo test -p rlyehd --lib briefs`: all pass.
- [ ] **Step 6: Commit** `feat(service): an orchestrator marks its children as done (#114)`

### Task 2: Closing a child

**Files:** Modify `children.rs`, `registry.rs`, `api.rs`; test `tests/children.rs`.

**Interfaces**
- Consumes: `child_of`.
- Produces: `Service::close_child(self: &Arc<Self>, by: &str, name: &str) -> Result<(), String>` (async); `Registry::unsent: HashSet<String>` (session ids), cleared in `forget_run`, in `mark_restarting`, and set by `SetUnsent` through `Service::set_unsent(&self, id: &str, unsent: bool) -> bool`.

Refusals after those of `child_of`, in this order:

| If | Message |
|---|---|
| no ✓ | `NAME isn't marked as done.` |
| another session, live or `unrestored`, has it as parent | `NAME has sessions below it: A, B.` |
| `is_starting`, or in `pickups`, `launches` or `restarting`; or state `Unknown` | `NAME is still starting.` |
| `Working` | `NAME is working.` |
| `NeedsYou`, in `asking`, or has `question` | `NAME has an open question.` |
| in `unsent` | `NAME has text in its prompt that isn't sent.` |

Not `cannot_prompt`: that refuses a child whose Claude has quit to the shell, which may be closed when idle.

- [ ] **Step 1: Failing tests**

```rust
#[test] fn a_finished_child_is_closed()       // ✓ + idle → Ok; at that moment both pids are gone, it isn't in List;
                                              // SessionRemoved was sent; wait: no files, nothing of it in store.json;
                                              // lead still runs; a new session can have its name
#[test] fn not_while_something_is_open()      // each row of the table, word for word; it still runs after each
#[test] fn unsent_text_holds_it()             // SetUnsent true → refused; false → Ok
#[test] fn one_that_ignores_the_hang_up()     // stub IGNORES_THE_HANGUP → Ok, pids gone
#[test] fn a_stop_in_between_brings_nothing_back()
    // IGNORES_THE_HANGUP; ask in a thread; once store.json has it in `removing`, kill_rlyehd, spawn again
    // → not in List, and its processes go
#[test] fn an_idle_shell_can_be_closed()      // Agent::Shell child, ✓, at its prompt → Ok
```

- [ ] **Step 2:** `LOCKED cargo test -p rlyehd --test children`: the new ones fail with "not yet".
- [ ] **Step 3: Implement** as `remove_workspace` does it for many, for one session: under one lock check, `end::note`, write the store without the session and with the note in `removing`, and only if that was saved take it out of the registry and send `SessionRemoved`; else `Err("The change can't be saved.")`. Move what both need into one function rather than copying it. Then `remove_brief`, `set_warning("restore:<id>", None)`, and end the processes. For that, split the body of `finish_removing`'s task into `async fn end_noted(self: &Arc<Self>, note: Removing) -> bool`. `close_child` spawns it and awaits the task, so that it finishes when the asker goes away. False: `Err("NAME's processes don't end. cthux tries again when its service next starts.")`.
- [ ] **Step 4:** `LOCKED cargo test -p rlyehd --test children --test remove --test orchestrator`: all pass.
- [ ] **Step 5: Commit** `feat(service): an orchestrator closes a finished child (#114)`

### Task 3: The app tells about unsent text

**Files:** Modify `unsent.ts`, `App.tsx`, `bridge.ts`, `protocol.ts`, `app/src-tauri/src/lib.rs`, `rlyeh_client.rs`; test `unsent.test.ts` and the client's tests; add the new bridge function to the bridge mocks of the `*.test.tsx` files.

**Interfaces**
- Consumes: `Request::SetUnsent`.
- Produces: `bridge.ts`: `setUnsent(id: string, unsent: boolean): Promise<void>` (Tauri command `set_unsent`); `unsent.ts`: `onUnsent(tell: ((id: string, unsent: boolean) => Promise<void>) | null): void` and `tellUnsent(id: string): void`.

Every change of the map goes through one function that calls `tellUnsent` when the value really changes. `tellUnsent` puts the call on one promise chain and reads `hasUnsent(id)` only when its turn comes: each request has its own connection, so two at once could arrive in the wrong order. A failed call is logged with `console.warn("cthux: set_unsent:", e)` and doesn't stop the chain. `forgetSession` tells nothing. `App` sets `onUnsent(setUnsent)` before it connects, and calls `tellUnsent` on every `session_added`: the client repeats those after each reconnect.

- [ ] **Step 1: Failing tests** in `unsent.test.ts`

```ts
it("tells each change once")               // "h","i" → [["a",true]]; then "\r" → [["a",true],["a",false]]
it("tells the latest value, in order")     // the first call hangs; "x" then "\r" meanwhile; released → last call is ["a",false]
it("goes on after a failed call")
it("tells what it has when asked")         // tellUnsent with and without text: true, false
it("tells nothing for an ended session")
```

- [ ] **Step 2:** `npm --prefix app test -- unsent`: they fail, `onUnsent` is missing.
- [ ] **Step 3: Implement**, with `RlyehClient::set_unsent(&self, id: &str, unsent: bool) -> Result<(), ApiError>` like `set_done`.
- [ ] **Step 4:** Side by side: `npm --prefix app test && npm --prefix app run build`, and `LOCKED cargo test -p cthux-app`: all pass.
- [ ] **Step 5: Commit** `feat(app): the service knows of unsent text (#114)`

### Task 4: The command `cthux`

**Files:** Create `crates/cthux-hook/src/ask.rs`, `crates/rlyehd/assets/cthux.zsh`; modify `crates/cthux-hook/src/main.rs`, `shell_integration.rs`; test `crates/cthux-hook/tests/hook.rs`, `shell_integration.rs`, `tests/children.rs`.

**Interfaces**
- Consumes: `MarkChild`, `CloseChild`.
- Produces: `ask::run(args: &[String]) -> i32`, called by `main` for a first argument `ask`, before the silent panic hook, the thread and the time budget.

`bin/shim/cthux` runs the `cthux-hook` one folder above its own (`${0:A:h:h}/cthux-hook`) with `ask` and its arguments, so that a test's or signoff's cthux uses its own. `shell_integration::install` installs it itself: it belongs to no agent.

| Case | Output | Exit |
|---|---|---|
| `done NAME` | stdout `NAME is marked as done.` | 0 |
| `done --off NAME` | stdout `NAME isn't marked as done any more.` | 0 |
| `close NAME` | stdout `NAME is closed.` | 0 |
| refused | stderr `cthux: ` + the message | 1 |
| no `CTHUX_SESSION_ID` | stderr `cthux: This works only in a session of cthux.` | 1 |
| rlyehd doesn't answer within 30 s, or isn't there | stderr `cthux: The service of cthux doesn't answer.` | 1 |
| anything else | stderr: the three forms, one per line, after `Usage:` | 2 |

The head comment of `main.rs` says that every mode but `ask` is silent and exits with 0.

- [ ] **Step 1: Failing tests.** In `hook.rs`, against a fake socket: `ask_sends_the_request` (the exact JSON line for each of the three forms, `by` = `x`), `ask_says_what_came_of_it` (`{"type":"ok"}` and an `error` answer: stream, text, exit code), `ask_without_rlyehd_or_session`, `ask_usage` (no arguments; `close`; `close a b`; `done --of a`). In `shell_integration.rs`: `installs_zshenv_and_shims` also finds an executable `shim/cthux`. In `children.rs`: `the_command_works_in_a_session`: a shell session, where `cthux close kid` is typed, finds the command and shows `This session isn't an orchestrator.`; then `<home>/bin/shim/cthux`, run with `CTHUX_HOME` and lead's id as `CTHUX_SESSION_ID`, does `done kid` and `close kid`: both exit with 0 and the kid is gone.
- [ ] **Step 2:** `LOCKED cargo test -p cthux-hook` and `LOCKED cargo test -p rlyehd shim`: the new ones fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `LOCKED cargo build --workspace`, then `LOCKED cargo test -p cthux-hook` and `LOCKED cargo test -p rlyehd --test children --test shell`: all pass, also the old tests that `cthux-hook` is silent.
- [ ] **Step 5: Commit** `feat: the command cthux marks and closes children (#114)`

### Task 5: What orchestrators are told, and the workflow

**Files:** Modify `crates/rlyehd/src/agent/claude.rs` (`ORCHESTRATOR`, `ORCHESTRATOR_INSTRUCTIONS`, `BETWEEN`, `BETWEEN_INSTRUCTIONS`, test `the_texts`), `.claude/skills/after-merge/SKILL.md`, `CLAUDE.md`.

In both fixed parts, right before `Sessions below it now:` and `Below you now:` (in `BETWEEN` as part of that last paragraph):

> For a session below you, run `cthux done NAME` to mark it as finished, and `cthux close NAME` to end it. cthux refuses to close one that isn't marked, is busy, needs the user, has unsent text or has sessions below it; then tell the user why, and don't end it another way.

At the end of both prefilled instructions:

> When a session's pull request is merged, mark the session as finished. Then do the whole cleanup that the project's workflow asks for after a merge, in its order. Let the session itself run a step that needs what it knows. Close it when no step needs it any more, but before its worktree is removed. If a step fails, stop, leave the session open and tell the user.

In `BETWEEN_INSTRUCTIONS` the first sentence is instead: `When "{name}" says that a session's pull request is merged, mark the session as finished.`

- [ ] **Step 1:** Put these texts into `the_texts`, word for word. `LOCKED cargo test -p rlyehd the_texts`: fails.
- [ ] **Step 2:** Change the constants; the test passes. Then `LOCKED cargo test -p rlyehd --test orchestrator`: passes.
- [ ] **Step 3: The skill.** Replace "once the child's session has ended or left the worktree" with: the orchestrator closes the child itself. After step 1: `cthux done <child>`. At the start of step 6: `cthux close <child>`; if it is refused, stop there and tell the user why; if `remove` then names a helper of the session that is just ending, try once more after a few seconds. In `CLAUDE.md`, "With an orchestrator", after "it runs the `after-merge` skill for the child; the child doesn't": "The skill also closes the child."
- [ ] **Step 4: Commit** `feat: orchestrators clean up after a merge and close the child (#114)`

### Task 6: Check and signoff

- [ ] **Step 1:** `git fetch origin && git merge origin/main` into this branch if #109 or #112 are merged by now; both sides of the instruction texts stay.
- [ ] **Step 2:** `scripts/check.sh`: ends with `All checks passed.`
- [ ] **Step 3:** `scripts/signoff.sh up`, then ask the user to try, in `cthux gh-114`:
  1. Make an orchestrator with two children, and say the one sentence that auto mode needs.
  2. Tell it that the first child's pull request is merged and there is nothing to clean up: ✓, then the card goes. This also shows that Claude's commands find `cthux`.
  3. Type something into the second child without sending it and have it closed: the orchestrator says why it can't.
  4. Take that child's ✓ off and ask again: refused for that.
- [ ] **Step 4:** Note in the spec, under "To verify", what the try showed. The worktree part shows with the first real merge after the installation.
- [ ] **Step 5:** After the user's OK, go on with step 7 of "Working on an issue" in `CLAUDE.md` (push, PR with `Closes #114`, try the merge).
