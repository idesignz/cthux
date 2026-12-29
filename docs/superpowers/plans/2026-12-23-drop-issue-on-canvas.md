# Drop an Issue on the Empty Canvas: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Dropping an issue on the empty canvas creates a Claude session named after it, linked to it, and already working on it (#80).

**Architecture:** One new control request, `CreateForIssue`. rlyehd reads the issue, picks the name and the parent session, creates the session through the code `Create` uses, and links it. The Claude adapter hands the tracker's phrase to the launch script, which gives it to `claude` as its first prompt. In the app, the empty canvas becomes a second kind of drop target.

**Tech Stack:** Rust, tokio, Tauri 2, React 19, @xyflow/react, vitest. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-drop-issue-on-canvas-design.md`

## Global Constraints

- The control protocol only grows. `CONTROL_PROTO_VERSION` becomes 7. `STORE_VERSION`, the holder and its protocol don't change.
- Nothing outside `agent/claude.rs` and its assets knows about Claude; nothing outside `issues/github.rs` about GitHub.
- No subprocess and no `.await` under the registry lock.
- The prompt is data: it travels in an environment variable and is only ever expanded inside double quotes.
- Tests are hermetic: no real `gh`, Claude or Apple model. Only Task 1 uses real Claude.
- **Copy, exactly:** `New session` (drag image), `Starting #858…`, `#858 is already closed.`, `Couldn't start #858.` with the reason below it.
- **The user lives in cthux while this is built.** Never write under `target/release/`, never touch `~/.local/state/cthux` (use a temp `CTHUX_HOME` under `/tmp/cx…`), never kill processes by name, never run `launchctl`, never install a build without asking, never change anything on GitHub.
- `scripts/check.sh` is the one green check.

## Review Focus

1. **The issue on screen is stale** (closed a minute ago, or GitHub doesn't answer): a dialog, and no session is left. Task 3 `a_failed_read_creates_no_session`, Task 5 `a_failed_canvas_drop_says_why`.
2. **Claude waits at its trust question for minutes:** the brief must not claim that the session didn't pick the issue up. Task 3 `the_pickup_clock_starts_when_claude_is_ready`.
3. **A workspace name with spaces, umlauts, 40 characters, or only symbols:** always a valid name that keeps the whole issue number, also with `-2` added. Task 3 `issue_session_names`.
4. **`claude` typed again in the same session, or a restart:** the first prompt isn't sent twice. Task 2 `launch_script_sends_the_first_prompt_once`, `a_relaunch_has_no_prompt`.
5. **The user switches workspace, or types in a terminal, while the issue is being read:** the session goes to the workspace of the drop, and nobody's keyboard is taken. Task 5 `a_canvas_drop_leaves_you_where_you_are`.

## File Structure

```
crates/cthux-proto/src/control.rs        Request::CreateForIssue; proto 7
crates/cthux-proto/src/names.rs          issue_session_name()
crates/rlyehd/src/agent/mod.rs           LaunchCtx.prompt
crates/rlyehd/src/agent/claude.rs        launch() passes it on as CTHUX_PROMPT
crates/rlyehd/assets/launch-claude.zsh   claude … -- "$prompt"
crates/rlyehd/src/api.rs                 start_session(), split out of create()
crates/rlyehd/src/brief_work.rs          Service::create_for_issue; the pickup clock
crates/rlyehd/src/briefs.rs              Action::ExpectPickup
app/src-tauri/src/{rlyeh_client,lib}.rs  the command create_for_issue
app/ui/src/{protocol,bridge}.ts          its TypeScript side
app/ui/src/IssueDrag.tsx                 the canvas as a drop target
app/ui/src/{App,Canvas,StartDialog}.tsx  the drop, its place, its failure
```

---

### Task 1: Check the first prompt with real Claude

A throwaway check. Its result decides whether the rest of the plan stands.

**Files:** Modify: `docs/spike/claude-facts.md` (one new row)

- [ ] **Step 1: Prepare.** In the scratchpad, make a settings file whose `SessionStart`, `UserPromptSubmit` and `Stop` hooks append their stdin to a log (pattern: `spike/claude/settings.json`), and an empty folder Claude has never seen.
- [ ] **Step 2: Trusted folder.** In a pty (Python's `pty` module, own process only), run `claude --name spike-80 --settings <file> -- "Reply with the word ok. This is about gh issue #858"` in this repository. Expected in the log, in this order: `SessionStart`, then `UserPromptSubmit` with exactly that text, then `Stop`. Exit with `/exit`.
- [ ] **Step 3: New folder.** The same in the empty folder. Expected: the trust question shows and no hook has fired. Wait 60 s, answer it with the "trust" choice, and the same three hooks follow.
- [ ] **Step 4: Decide.** If a step differs, **stop and go back to the user** with approach 2 of the spec. If only `--` is the problem, repeat without it and use that form in Task 2.
- [ ] **Step 5: Record** the result as a new row in `claude-facts.md` with the Claude version, and commit: `docs: a prompt given at launch survives the trust question`.

### Task 2: The Claude adapter takes a first prompt

**Files:**
- Modify: `crates/rlyehd/src/agent/mod.rs`, `crates/rlyehd/src/agent/claude.rs`, `crates/rlyehd/assets/launch-claude.zsh`; add `prompt: None` where `LaunchCtx` is built (`api.rs`, `restore.rs` twice, `registry.rs`, `agent/shell.rs`, `tests/claude.rs`)
- Test: `crates/rlyehd/tests/claude.rs`

**Interfaces:**
- Produces: `LaunchCtx.prompt: Option<String>` ("What the agent is to start with; only `launch` uses it"), and the environment variable `CTHUX_PROMPT`.

- [ ] **Step 1: Write the failing tests**
  - `a_relaunch_has_no_prompt`: with `ctx.prompt = Some("work on gh issue #858")`, `launch(&ctx)` has env `CTHUX_PROMPT` = that text; `relaunch(&ctx, None)` and `relaunch(&ctx, Some(id))` have no `CTHUX_PROMPT`; the shell adapter's `launch` has none either.
  - Change `relaunch_and_resume_command` only if it no longer compiles: with `prompt: None`, `relaunch(&ctx, None) == launch(&ctx)` still holds.
  - `launch_script_sends_the_first_prompt_once`: built like `launch_script_resumes`, but with `CTHUX_PROMPT` set to `work on "gh" $(touch pwned) #858` and no `CTHUX_RESUME`. The stub shell prints `prompt=${CTHUX_PROMPT-unset}`. Assert for exit 1:

```rust
format!("args: [--name] [probe-1] [--settings] [{settings}] [--] [work on \"gh\" $(touch pwned) #858]\n\
         [cthux] claude exited with code 1, you're in a shell now\nshell-started prompt=unset\n")
```

    Also have the stub `claude` print `${CTHUX_PROMPT-unset}` and assert `unset`: a `claude` started from inside must not see it. Assert that no file `pwned` exists.
- [ ] **Step 2: Run** `cargo test -p rlyehd --test claude`. Expected: FAIL (no field `prompt`).
- [ ] **Step 3: Implement.** `launch` is `relaunch(ctx, None)` plus the variable when `ctx.prompt` is set. In the script, copy `CTHUX_PROMPT` to `prompt` and unset it before anything runs, in both branches; without a prompt, the command line stays as it is today.
- [ ] **Step 4: Run** `cargo test -p rlyehd`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(rlyehd): a Claude session can start with a prompt`

### Task 3: rlyehd creates a session for an issue

**Files:**
- Modify: `crates/cthux-proto/src/{control,names}.rs`, `crates/rlyehd/src/{api,brief_work,briefs,registry}.rs`, `crates/rlyehd/tests/fixtures/stubs/claude`
- Test: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/tests/briefs.rs`

**Interfaces:**
- Consumes: `LaunchCtx.prompt` (Task 2).
- Produces:
  - `Request::CreateForIssue { workspace: String, key: String, position: Option<Pos> }` (`op: "create_for_issue"`, `position` as in `Create`), answered with `Response::Created`, `Response::Blocked { blocked: Blocked::NotOpen }` or `Response::Error`.
  - `pub fn issue_session_name(workspace: &str, key: &str) -> String` in `cthux-proto`.
  - `pub(crate) async fn start_session(svc: &Arc<Service>, res: Reservation, new: NewSession) -> Response` in `api.rs`: everything `create` does after its checks. `NewSession { name, agent, cwd, workspace, parent, position, prompt }`; `create` uses it with `prompt: None`.
  - `pub async fn create_for_issue(self: &Arc<Self>, workspace: &str, key: &str, position: Option<Pos>) -> Response` on `Service`.

- [ ] **Step 1: Write the failing proto tests**
  - Round trip of `{"op":"create_for_issue","workspace":"w","key":"#858","position":{"x":1,"y":2}}`, and the same without `position`. `CONTROL_PROTO_VERSION == 7`.
  - `issue_session_names`:

```rust
let long = "a".repeat(40);
for (workspace, key, want) in [
    ("web", "#858", "web-858"),
    ("WEB", "#858", "web-858"),
    ("My  Shop!", "#7", "my-shop-7"),
    ("Umzüge Groß", "#7", "umzuege-gross-7"),
    ("🚚 / 東京", "#858", "issue-858"),
    ("shop", "SHOP-12", "shop-shop-12"),
    (long.as_str(), "#12345", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-12345"),
] {
    let name = issue_session_name(workspace, key);
    assert_eq!(name, want);
    assert!(validate_name(&name).is_ok());
    // What a taken name turns into keeps the whole number.
    assert_eq!(suggest_name(&[want], want), format!("{want}-2"));
}
```

  Rules behind it: lowercase; `ä ö ü ß` become `ae oe ue ss`; every other run of characters outside `a-z0-9` becomes one dash; no dash at either end; the workspace part is cut so that the whole name has at most 36 characters, leaving room for `-2` to `-999`.
- [ ] **Step 2: Write the failing service tests** in `tests/briefs.rs`. First let the stub `claude` write what follows `--` in its arguments to `lab/prompt-$CTHUX_NAME`, before it creates `typed-…`.
  - `a_canvas_drop_creates_a_session_that_starts_the_issue`: `HERO` in workspace `shop`, position `(10, 20)`. The answer is `Created` with name `shop-858`, agent Claude, `cwd` the workspace's folder, that position, no parent. `prompt-shop-858` holds `work on gh issue #858`, and `typed-shop-858` stays empty. The brief has issue `#858`. After `SessionStart` and `lab.prompt(id, "work on gh issue #858")`, `gh/calls` is still just `["858"]`.
  - `the_next_one_gets_a_free_name`: the same drop twice gives `shop-858` and `shop-858-2`, both linked.
  - `a_parent_issue_starts_with_the_reading_text`: `REDESIGN` gives the text from `a_parent_issue_is_read_not_started`, without the `\r`.
  - `a_sub_issue_goes_under_the_session_with_its_parent`: with `main` on #811, dropping `ORDERS` (its parent is #811) gives `parent == main`. With no session on #811, with two, with `main` in another workspace, or with #811 closed since (`reread`), it has no parent.
  - `a_failed_read_creates_no_session`: a closed issue answers `Blocked::NotOpen`; an unknown key gives `Couldn't read #5.`; with `gh/exit` the text ends in the tracker's advice; an unknown workspace is an error. After each, `List` is unchanged and no `sessions/<id>` folder is left.
  - `the_pickup_clock_starts_when_claude_is_ready`: with the test's short pickup time (as the existing `not_picked_up` test sets it), wait `A_WHILE` after creation: `not_picked_up` is false. Send `SessionStart` and no prompt: it becomes true. In a second session, a prompt right after `SessionStart` keeps it false.
- [ ] **Step 3: Run** `cargo test -p cthux-proto -p rlyehd`. Expected: FAIL (unknown variant).
- [ ] **Step 4: Implement `create_for_issue`,** in this order: find the workspace's folder; `read_issue`, with the same error texts as `start_issue`; pick the parent; reserve `issue_session_name`, and on a taken name the suggested one, until one is free; `start_session` with `tracker().phrase(..)` as `prompt`; then, under one lock, `briefs.found(id, Source::Drop, details, at)` with `at` from before the read, note the launch, and save. Carry the actions out and answer `Created`.
  - **Parent:** the one live session of the workspace whose linked issue is `details.parent`, is open, and whose running agent `takes_prompts()`. Zero or several: `None`.
- [ ] **Step 5: Implement the pickup clock.** `Registry.launches: HashMap<String, String>` (session → issue key). In `feed`, a prompt or `started` removes the entry; else a report that leaves the session `Idle` removes it, records `pickups[id] = now` and returns `Action::ExpectPickup { session, key, dropped }`, which `carry_out` turns into the existing `expect_pickup`. The entry also goes with the session.
- [ ] **Step 6: Run** `cargo test -p cthux-proto -p rlyehd`. Expected: PASS.
- [ ] **Step 7: Commit** `feat(rlyehd): create a session for an issue`

### Task 4: The app's command

**Files:**
- Modify: `app/src-tauri/src/rlyeh_client.rs`, `app/src-tauri/src/lib.rs` (also its handler list), `app/ui/src/protocol.ts`, `app/ui/src/bridge.ts`
- Test: `app/ui/src/protocol.test.ts`, and the client's Rust tests beside those for `start_issue`

**Interfaces:**
- Consumes: `Request::CreateForIssue` (Task 3).
- Produces:
  - Rust: `#[derive(Serialize)] #[serde(rename_all = "snake_case")] pub enum IssueSession { Session(SessionInfo), Blocked(Blocked) }`, returned by `create_for_issue(workspace, key, position)`. No time limit, as for `start_issue`.
  - TypeScript: `createForIssue(workspace: string, key: string, position: Pos | null): Promise<{ session: SessionInfo } | { blocked: Blocked }>`; rejects with a `CreateError`. It rounds the position and passes the session through the same normalizing as `createSession`.

- [ ] **Step 1: Write the failing tests:** `Created` becomes `{"session":{…}}`, `Blocked` becomes `{"blocked":{"reason":"not_open"}}`, and any other response is an error. In `protocol.test.ts`, add the request to the list of wire formats.
- [ ] **Step 2: Run** `cargo test -p cthux-app && npm --prefix app test`. Expected: FAIL.
- [ ] **Step 3: Implement both sides.**
- [ ] **Step 4: Run** the same. Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): command to create a session for an issue`

### Task 5: Drop on the canvas

**Files:**
- Modify: `app/ui/src/IssueDrag.tsx`, `App.tsx`, `Canvas.tsx`, `StartDialog.tsx`, `styles.css`
- Test: `app/ui/src/issue-drag.test.tsx`

**Interfaces:**
- Consumes: `createForIssue` (Task 4).
- Produces:
  - `export type DropTarget = { session: string } | { canvas: Pos }` in `IssueDrag.tsx` (`canvas`: the pointer in window pixels); `useIssueDrag(onDrop: (issue: IssueInfo, target: DropTarget) => void, starting)`.
  - `CanvasHandle.dropPosition(at: Pos): Pos | null`: the top left of a card centred on the pointer, as for a double-click; `null` in an arranged workspace.
  - `StartDialog`'s `session: SessionInfo | null` (`null`: a drop on the canvas, where only `not_open` and `error` occur).

- [ ] **Step 1: Write the failing tests.** Mock `createForIssue` like `startIssue`; `nothingLeft` also expects it not to have been called. `pane()` is `.react-flow__pane`.
  - `drop_on_the_canvas_creates_a_session`: over `pane()`, `lit()` is `[pane()]` and the image has the attribute `data-new-session`; over a card it hasn't. Releasing calls `createForIssue` once with `("default", "#858", <position>)`, and `startIssue` never. The image says `Starting #858…`. After the answer, a card `home-858` is there and selected, and its brief is open, whether `session_added` came before the answer or not.
  - `an_arranged_workspace_places_the_card_itself`: with `tidy: true` the position is `null`, and `setTidy` isn't called.
  - `panels_and_buttons_are_not_the_canvas`: over the brief, the messages panel, the Arrange button and the sidebar nothing is lit, and a release does nothing. In full-size, neither does one beside the terminal.
  - `a_canvas_drop_leaves_you_where_you_are`: (a) with the focus in live terminal `landing`, the focus and the selection stay there after the answer; (b) after switching to `TWO` during the read, `createForIssue` had `"default"`, no brief opens and `TWO` stays shown.
  - `a_failed_canvas_drop_says_why`: `{ blocked: { reason: "not_open" } }` shows `#858 is already closed.`; a rejection with message `Couldn't read #858.` shows `Couldn't start #858.` and that text. `OK` is the only button, and `Escape` closes the dialog as in the existing tests.
  - Change the existing tests that take the pane for "elsewhere": in `drop_on_a_card_starts_the_issue` it is lit now; in `esc_or_release_elsewhere_cancels_and_cleans_up`, "a release over the canvas" becomes "a release over the sidebar"; and `Escape` over the pane cancels.
- [ ] **Step 2: Run** `npm --prefix app test -- issue-drag`. Expected: FAIL.
- [ ] **Step 3: Implement the target.** `targetAt` looks for the closest of `[data-session-drop], [data-no-drop], .react-flow__pane`; a card is inside the pane, so the closest one wins. On release, the target under the pointer must be the lit one, as today. Set `data-new-session` on the image directly, not through React state: a drag must not render the canvas again.
- [ ] **Step 4: Implement the drop in `App`.** Take the workspace and `dropPosition` at the moment of the drop. On an answer with a session, add it to the list inside `flushSync`, then call `showSession`, only if its workspace is still the one shown. `refused` becomes `{ issue, id: string | null, why }`. The dialog also shows for `id === null`, and `active` is false meanwhile.
- [ ] **Step 5: Style it.** `.react-flow__pane[data-drop-over]::after`: the inset accent border of `.fullsize[data-drop-over]::after`. `.drag-image[data-new-session]::after`: `content: "New session"`, on its own line in the accent colour.
- [ ] **Step 6: Run** `scripts/check.sh`. Expected: everything passes.
- [ ] **Step 7: Commit** `feat(app): drop an issue on the empty canvas to start it in a new session`

### Task 6: Docs and handover

**Files:** Modify: `docs/superpowers/specs/2026-12-23-issues-and-briefs-design.md` (§3 and §11: point to the new design), `docs/spike/briefs-checklist.md`

- [ ] **Step 1: Add the manual checks** to the checklist: a drop on the empty canvas, zoomed out and panned; one in an arranged workspace; one in a folder Claude doesn't trust yet; a sub-issue while main has its parent issue; quitting the window right after the drop.
- [ ] **Step 2: Commit** `docs: checklist for dropping an issue on the canvas`.
- [ ] **Step 3: Build** the handover bundle with `source ~/.cargo/env && CARGO_TARGET_DIR=<repo>/target-handover npm --prefix app run bundle`. Then ask the user before installing, merging or pushing anything.
