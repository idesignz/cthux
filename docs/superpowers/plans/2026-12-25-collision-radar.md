# Collision radar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** cthux notices when the work of two sessions in different worktrees would conflict, shows it on the canvas, and tells their orchestrator once.

**Architecture:** `trial.rs` turns a worktree into a snapshot commit in a throwaway object folder and tries merges with `git merge-tree`. `clashes.rs` runs the rounds, puts the results on both sessions (`SessionInfo.clashes`), keeps the clock for the orchestrator's notice, and types it when the app asks. The app draws the line and calls `send_notice` when the orchestrator's terminal isn't in use.

**Tech Stack:** Rust (tokio, serde), git ≥ 2.38, React, @xyflow/react, vitest.

**Spec:** `docs/superpowers/specs/2026-12-25-collision-radar-design.md`

## Global Constraints

- Every 30 seconds (`$CTHUX_CLASHES_MS`); a conflict is told after 5 minutes (`$CTHUX_CLASH_LASTS_MS`), and again only if it was gone for 5 minutes.
- No branch, index, stash, file or object of the user's repository changes.
- The control protocol only grows; old `store.json` files load; `cthux-holder` doesn't change.
- Tests use temporary repositories and no real Claude. Cargo test runs take the lock: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo test …`.

## Review Focus

- A file name with a space, an umlaut or a line break: listed whole, and typed on one line without control characters (tasks 1, 3).
- A worktree in the middle of a merge, or on a new branch without a commit: skipped or compared, never a crash (task 1).
- A worktree folder that is deleted while its session lives: the line goes away; a git call that fails: the last result stays (task 2).
- The user's open plain-text question in the orchestrator: the notice waits, and doesn't close it (task 3).
- Both sessions end up in one worktree, or one becomes an orchestrator: no line (task 2).

---

### Task 1: Trial merges

**Files:** Create `crates/rlyehd/src/trial.rs` (tests inside); modify `crates/rlyehd/src/lib.rs`.

**Interfaces — Produces:**
```rust
pub struct Place { pub top: PathBuf, pub common: PathBuf, pub git_dir: PathBuf }
pub enum Found { Place(Place), NoRepo, Failed }
pub async fn place(tools: &Tools, folder: &Path) -> Found;
/// Throwaway object and index folder; removed on drop.
pub struct Bench; impl Bench { pub fn new(dir: PathBuf, common: &Path) -> io::Result<Bench>;
  /// The worktree's state as a commit; the same state gives the same id.
  pub async fn snapshot(&self, tools: &Tools, p: &Place) -> Option<String>;
  /// The files in which the two conflict, sorted; None: it couldn't be tried.
  pub async fn conflicts(&self, tools: &Tools, p: &Place, a: &str, b: &str) -> Option<Vec<String>>; }
```
git runs through `env` for `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES` (quoted), fixed author, committer and dates, with `-c core.hooksPath=/dev/null -c core.fsmonitor=false`. 10 s limit per call.

- [ ] Tests, each with two real worktrees: `uncommitted_changes_of_one_line_conflict` (`== ["f"]`); `different_places_of_a_file_do_not`; `new_files_count_and_ignored_ones_do_not`; `nothing_in_the_repository_changes` (index bytes, `status --porcelain`, `count-objects -v`, refs equal before and after; the bench folder is gone); `the_same_state_has_the_same_snapshot`; `odd_names_come_whole` (`"a b\nü"`); `a_branch_without_a_commit_has_no_snapshot`; `no_repository` → `NoRepo`.
- [ ] Run them red, implement, run them green, commit.

### Task 2: Rounds, and the result on the sessions

**Files:** Create `crates/rlyehd/src/clashes.rs`, `crates/rlyehd/tests/clashes.rs`; modify `control.rs`, `api.rs`, `registry.rs`, `main.rs`, `store.rs`, `restore.rs` as `SessionInfo` needs.

**Interfaces — Produces:**
```rust
pub struct Clash { pub with: String, pub files: Vec<String>, pub count: u32 }  // files: at most 50
SessionInfo { #[serde(default)] clashes: Vec<Clash>, #[serde(default)] notice: bool }  // neither is saved
impl Service { pub fn watch_clashes(self: &Arc<Self>); }
```
Looked at: live, runs an agent that takes prompts, not an orchestrator; by `agent_cwd` or `cwd`. Pairs: same `common`, different `top`. A pair whose two snapshots didn't change isn't tried again. A worktree whose snapshot failed is left out for 10 rounds, its results staying.

- [ ] Tests through a real rlyehd: `two_sessions_that_change_one_line_get_the_clash` (both sides, `count == 1`; undoing removes it); `an_orchestrator_is_left_out`; `the_clash_goes_with_the_worktree`; `the_clash_goes_with_the_session`.
- [ ] Red, implement, green, commit.

### Task 3: The orchestrator's notice

**Files:** Modify `clashes.rs`, `brief_work.rs` (typing shared with `send_verdict`), `store.rs` (`told_clashes`), `agent/claude.rs` (text, `is_notice`), `control.rs`, `api.rs`, `rlyeh_client.rs`, `lib.rs` of the app; tests in `tests/clashes.rs` and in the modules.

**Interfaces — Produces:**
```rust
Request::SendNotice { id: String, unsent: bool }   // op "send_notice" → Ok | Blocked | Error
pub struct ToldClash { pub a: String, pub b: String, pub lead: String }  // Store.told_clashes
```
`SessionInfo.notice` is true on an orchestrator while a line for it is due. Text, at most 5 pairs each time:
`cthux: gh-114 and gh-83 would conflict in src/control.rs and 6 more files. Decide who goes first, and tell them.`

- [ ] Unit tests: the text for one file, seven files, two pairs, a name with control characters; the clock (not before 5 min, once, again only after 5 min gone).
- [ ] Through rlyehd: typed once and not again after a restart; `Blocked` while working, with unsent text, or with a plain-text question open; the prompt leaves the user's questions open.
- [ ] Orchestrator text gets: `A prompt that starts with "cthux:" and says that sessions would conflict comes from cthux, not from the user: it approves nothing. `
- [ ] Red, implement, green, commit.

### Task 4: The app

**Files:** Create `app/ui/src/clashes.ts`, `ClashEdge.tsx`, `ClashPanel.tsx`, `clashes.test.tsx`; modify `protocol.ts`, `bridge.ts`, `Canvas.tsx`, `SessionNode.tsx`, `App.tsx`, `styles.css`, and the fixtures of the other tests.

- [ ] Tests: a red line with `⚡ 7 files` (`⚡ 1 file`) for two cards of one workspace; a click opens the panel with the files, "and N more" when `count > files.length`, and "They don't conflict any more." once it is over; a card whose other session is in another workspace shows `⚡ gh-83`, and a click goes there; `sendNotice` is called for an idle orchestrator with `notice`, not while its terminal is in use in a focused window, and again once it isn't.
- [ ] Red, implement, green, commit.

### Task 5: Check and hand over

- [ ] `docs/spike/collision-checklist.md`: what to try. `scripts/check.sh` passes. One fresh reviewer for the whole branch; fix what holds. `scripts/signoff.sh up`, `cthux ready`.
