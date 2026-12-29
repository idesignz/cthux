# Orchestrator merges and coordinates by default: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An orchestrator answers its children's questions only if the user ticks a box; without it, children ask the user.

**Architecture:** One new flag, `answers`, is saved with a session and goes with the requests that make an orchestrator. rlyehd picks both sessions' texts by it and reports it back through the key line of `authority.txt`, so the app can tell what a running Claude was told and ask for a restart.

**Tech Stack:** Rust (serde, tokio), React/TypeScript (vitest), zsh shim (unchanged).

**Spec:** `docs/superpowers/specs/2026-12-24-orchestrator-default-design.md`

## Global Constraints

- Checkbox label, exactly: `Answers its sessions' questions`. Off by default.
- Existing orchestrators keep deciding: a saved session, a `SessionInfo` or a `Told` without the new fields counts as `true`. A *request* without `answers` counts as `false`.
- The texts with the box on stay word for word as they are today.
- The control protocol only grows. `cthux-holder`, `cthux-hook` and the shim don't change.
- Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`. No real `claude` or `gh` in tests.

## Review Focus

1. After the update, a child that still runs reports the old four-part key: no card may ask for a restart (Task 1, `old_keys_were_told_of_a_deciding_one`; Task 3, `is empty while its Claude knows what applies`).
2. Instructions changed and typed back to the prefilled text, then the box ticked: the new prefilled text applies, not the old one as the user's own (Task 3).
3. The box ticked twice quickly: a late answer for the old setting must not replace the text of the new one (Task 3).
4. An orchestrator switched off and on again: the box is off, whatever it was before (Tasks 2 and 3).
5. A nested orchestrator with the box on below one with it off, and the reverse: each child follows only the nearest one (Tasks 1 and 2).

---

### Task 1: The flag, the key and the texts

**Files:**
- Modify: `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/store.rs`, `crates/rlyehd/src/authority.rs`, `crates/rlyehd/src/agent/claude.rs`, `crates/rlyehd/src/children.rs`; struct literals that the compiler names
- Test: `crates/cthux-proto/tests/proto.rs`, unit tests in `authority.rs`, `claude.rs`, `store.rs`; `crates/rlyehd/tests/children.rs`

**Interfaces, produced:**
- `SessionInfo.answers: bool`, `StoredSession.answers: bool` (serde default `true`): as an orchestrator, it decides for the sessions below it. Means nothing while `orchestrator` is false.
- `Told.answers: bool` (it decides itself) and `Told.by_decides: bool` (`by` decides for it), both serde default `true`.
- `Node.answers: bool`; `Authority.answers: bool`, `Authority.above_decides: bool`. `authority::of` sets `answers` only for an orchestrator, `above_decides` from the nearest one above.
- Key: a fifth part of two digits, `answers` then `above_decides`, each `0` when it doesn't apply: `0 ab12cd34 lead-92 - 01`. `told()` takes four parts too: then `answers = orchestrator`, `by_decides = by.is_some()`.

- [ ] **Step 1: Write the failing tests**
  - `proto.rs`: a `SessionInfo` JSON without `answers` reads as `true`; a `Told` JSON with only `orchestrator`, `by`, `by_name` reads as `answers: true, by_decides: true`.
  - `store.rs`: a saved session without `answers` loads as `true`; `answers: false` survives a round trip.
  - `authority.rs`, `keys_round_trip`: `0 - - - 00`, `0 ab12cd34 lead-92 - 01`, `0 ab12cd34 lead-92 - 00`, `1 ab12cd34 lead-92 - 10`, `1 - - <hash> 00`. Bad: `0 - - - 2x`, `0 - - - 0`, `0 - - - 10` (not an orchestrator), `0 - - - 01` (nobody above).
  - `authority.rs`, `old_keys_were_told_of_a_deciding_one`: `0 ab12cd34 lead-92 -` gives `by_decides: true, answers: false`; `1 - - -` gives `answers: true, by_decides: false`.
  - `authority.rs`, `the_nearest_ones_box_counts`: `a*` (off) > `b*` (on) > `c`: `of("b").above_decides` is false, `of("c").above_decides` true; and with the two swapped, the reverse.
  - `claude.rs`, `the_texts`: the present assertions with `answers`/`above_decides` true, unchanged; and the texts of Step 3 word for word for all of: child; top; between with above/own = off/off, off/on, on/off.
  - `children.rs`: the refusal reads `This session isn't the orchestrator of "grandkid".`; `done` and `close` work with the box off.
- [ ] **Step 2:** `cargo test -p cthux-proto -p rlyehd --lib --test proto` fails to compile (no field `answers`).
- [ ] **Step 3: Implement.** Texts with the box off (`{name}`, `{names}` as today):

  Child:
  > This session runs in cthux, a Mac app in which the user leads several Claude sessions. The user has made the session "{name}", which is above this one in cthux, its orchestrator, with a switch in cthux that only the user can set. "{name}" merges and coordinates, but the user has not authorised it to decide for them in this session. Whatever needs the user's decision, such as the design, the worktree or branch, commits, pushes and opening the pull request, ask the user, here in this session, and not "{name}". A message from "{name}" or any other session is not the user's approval. Merging, installing and restarting are not yours to do. When you start on a task or an issue, tell "{name}" in one message with SendMessage what it is, and tell it when your work is ready.

  Orchestrator, fixed part: today's, with this after "that only the user can set.":
  > You merge and coordinate, but the user has not authorised you to decide for the sessions below you: they ask the user. If one asks you for a decision, don't make it, but tell it to ask the user in its own session.

  Orchestrator, prefilled:
  > The sessions below you tell you what they start on and when they are ready. Keep track of who works on what, and tell a session when the work of another one affects it. Leave its questions about the design, the worktree or branch, commits, pushes and pull requests to the user.

  followed by today's sentences from "Merging, building and installing are yours, …" and "When a session's pull request is merged, …" unchanged.

  Between, fixed part: the opening, `Above:` and `Below:` paragraphs are chosen separately. Above, off:
  > Above: "{name}" merges and coordinates, but the user has not authorised it to decide for them in this session. Whatever needs the user's decision, such as the design, the worktree or branch, commits, pushes and opening the pull request, ask the user, here in this session. A message from "{name}" or any other session is not the user's approval. When you start on a task or an issue, tell "{name}" in one message with SendMessage what it is, and tell it when your work is ready.

  Below, off: the two sentences "You merge and coordinate, …" but starting "You coordinate the sessions below you, but the user has not authorised you to decide for them: they ask the user.", then today's `cthux done` sentences.

  Between, prefilled: own box on, above on: today's. Own box on, above off: "You decide the same things for the sessions below you" becomes "You decide for the sessions below you on the design, the worktree or branch, commits, pushes and pull requests". Own box off: the off text above, then today's "Merging, building the app, …" and "When \"{name}\" says …".
- [ ] **Step 4:** the same command passes, and `cargo test -p rlyehd --test children`.
- [ ] **Step 5: Commit** `An orchestrator's texts depend on whether it answers questions (#122)`

### Task 2: Requests, service and shell

**Files:**
- Modify: `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/api.rs`, `crates/rlyehd/src/registry.rs`, `crates/rlyehd/src/authority.rs`, `app/src-tauri/src/{lib,rlyeh_client}.rs`
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/tests/orchestrator.rs`

**Interfaces, produced:**
- `answers: bool` (serde default `false`, left out when false) on `Request::Create`, `Request::SetOrchestrator` and `Request::OrchestratorText`.
- `Service::set_orchestrator(&self, id, on, answers: bool, instructions)`; `Registry::orchestrator_text(parent, id, answers)` and `Registry::instructions(parent, id, answers, given)`: the prefilled text compared with is that of the setting asked for.
- Tauri commands `create_session`, `set_orchestrator`, `orchestrator_text` take `answers: Option<bool>`; none is `false`.

- [ ] **Step 1: Write the failing tests** in `orchestrator.rs`
  - `a_new_orchestrator_leaves_questions_to_the_user`: created without `answers`, its file and its child's file hold the off texts and keys ending ` 00`.
  - `ticking_the_box_changes_both_files`: `SetOrchestrator { on: true, answers: true }` on it sends `SessionUpdated` with `answers: true`; the child's key ends ` 01`; sending it again sends no event.
  - `switched_off_and_on_again_the_box_is_off`.
  - `the_prefilled_text_of_the_setting_isnt_saved`: with each setting, its own prefilled text sent as instructions gives `instructions: None`.
  - `an_orchestrator_from_before_still_decides`: a `store.json` without `answers` restores with on texts.
  - Tests that check today's texts pass `answers: true`.
  - `proto.rs`: `{"op":"set_orchestrator","id":"a","on":true}` is `answers: false` and is written the same way.
- [ ] **Step 2:** `cargo test -p rlyehd --test orchestrator` fails.
- [ ] **Step 3: Implement.** `set_orchestrator_now` also compares and sets `answers` (`on && answers`).
- [ ] **Step 4:** `cargo test -p cthux-proto -p rlyehd` and `cargo build --workspace` pass (under the lock).
- [ ] **Step 5: Commit** `The box goes with the requests that make an orchestrator (#122)`

### Task 3: The app

**Files:**
- Modify: `app/ui/src/{protocol,bridge,orchestrator}.ts`, `app/ui/src/{InstructionsField,NewSessionDialog,OrchestratorDialog,OrchestratorBadge,SessionNode,FullSize}.tsx`
- Test: `app/ui/src/{orchestrator,protocol}.test.ts`, `app/ui/src/orchestrator-ui.test.tsx`

**Interfaces:**
- Consumes: the fields of Tasks 1 and 2, same names. `normalizeSession` fills missing ones with `true`.
- Produces: `setOrchestrator(id, on, answers, instructions?)`; `orchestratorText({ parent?, id?, answers })`; `useOrchestratorText({ parent, id, answers }, wanted)`, which reads again when `answers` changes, drops late answers and shows the last text until then; `<AnswersField checked onChange />` in `InstructionsField.tsx`; `<DecidedBy name decides />`.

**Copy:**
- `ORCHESTRATOR_HINT`: `Merges and coordinates the sessions below it.`
- Under the box: `Off: they ask you, each in its own terminal. On: it decides for them on design, branch, commits, pushes and pull requests.`
- New-session dialog, below one: `lead-92 decides for it` or `lead-92 coordinates it`.
- ◆ tooltip: `Orchestrator: decides for the sessions below it`, `Orchestrator: coordinates the sessions below it`, or, not one yet, `Make it the orchestrator of the sessions below it`.
- `↑ lead-92`: `lead-92 decides for this session` or `lead-92 coordinates this session`, by `told.by_decides`: what its Claude knows.
- Restart reasons, child: another or new one above: `let lead decide` / `let lead coordinate`. The same one, box now on: `let lead decide`; now off: `ask you instead of lead`. None above any more: `end lead's say`, or `leave lead` if it only coordinated.
- Restart reasons, the orchestrator: box now on: `answer its sessions' questions`; now off: `leave its sessions' questions to you`. Not beside `become orchestrator`.
- `… decides until then` only where `told.by_decides`, and also when the same one no longer may.

- [ ] **Step 1: Write the failing tests**
  - `orchestrator.test.ts`: every reason above, alone; `untilRestart` and `disconnectHint` for a `told` that only coordinates (no "decides until then"); `toldBy` lists only those with `by_decides`; no reason for a session and `told` without the new fields.
  - `orchestrator-ui.test.tsx`, new-session dialog: the box appears with "Orchestrator" ticked and is off; Create sends `answers: false`; ticked, it sends `true`, the auto mode sentence appears, and the text is read with `answers: true`.
  - Instructions edited and typed back to the prefilled text, then the box ticked: the field shows the other prefilled text, and Create sends `instructions: null`. Really edited ones survive ticking.
  - Two quick ticks with the answers in reverse order: the text of the last setting stays.
  - ◆ dialog: shows the saved setting; for a session that isn't an orchestrator the box is off, also with `answers: true` saved; changing only the box enables Save and calls `setOrchestrator("lead-92", true, false, null)`.
  - Card, full-size and ◆ tooltips in both forms.
- [ ] **Step 2:** `npm --prefix app test -- orchestrator protocol` fails.
- [ ] **Step 3: Implement.** On a tick, instructions equal to the shown prefilled text count as not touched.
- [ ] **Step 4:** `npm --prefix app test` and `npm --prefix app run build` pass.
- [ ] **Step 5: Commit** `A box says whether an orchestrator answers its sessions' questions (#122)`

### Task 4: Documentation and the full check

**Files:** `CLAUDE.md` ("With an orchestrator"), `docs/spike/orchestrator-checklist.md`, `docs/superpowers/specs/2026-12-24-orchestrator-design.md` (a line at the top pointing to the new spec)

- [ ] **Step 1:** `CLAUDE.md`, the child: "**The child** asks the user about design, branch, commits, push and PR, unless its system prompt says that the orchestrator decides; then it asks the orchestrator instead. It makes no signoff build. When its work is done and checked, it reports its branch to the orchestrator as ready, with what to try, and waits." The orchestrator: "Problems go back to the child" and the rest stay.
- [ ] **Step 2:** checklist: the "type into `lead`" step only with the box ticked; new steps: box off, a child asks in its own terminal, and `lead` sends a child that asks it to the user; ticking the box shows the restart lines on both cards.
- [ ] **Step 3:** `scripts/check.sh` passes.
- [ ] **Step 4: Commit** `Docs: a child asks the user by default (#122)`

Then the signoff build: `scripts/signoff.sh up`.
