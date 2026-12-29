# Remove a Workspace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove a workspace from the sidebar and end every session in it, for good.

**Architecture:** rlyehd takes the workspace and its sessions out of `store.json` in one save that also records the session ids still to be ended (`removing`), then ends the processes in the background. The app asks first, in a dialog built on the shell of `StartDialog`.

**Tech Stack:** Rust (tokio, libc), Tauri, React, vitest.

**Spec:** `docs/superpowers/specs/2026-12-23-remove-workspace-design.md`

## Global Constraints

- `CONTROL_PROTO_VERSION` is 8; the protocol only grows. `cthux-holder` doesn't change.
- SIGHUP first, SIGKILL after 3 s, to the session's own process and the terminal's foreground process group only.
- A holder is signalled only if its command line has `--id <session id>`, checked right before.
- Home (`default`) can't be removed.
- Tests use no real `gh` or Claude. Don't install or restart cthux.

## Review Focus

- rlyehd dies right after the removal was saved → the next start ends the sessions; none shows up in Home (Task 2).
- A program that ignores the hang-up → gone after 3 s (Task 1).
- A `nohup … &` job in a removed session → keeps running (Task 1).
- `store.json` can't be written → nothing is ended, the workspace stays, the app says why (Task 2).
- The removal's event arrives before its answer → the app goes to the neighbour, not to Home (Task 3).

---

### Task 1: End a session's processes

**Files:** Create `crates/rlyehd/src/end.rs`; modify `crates/rlyehd/src/lib.rs`; test `crates/rlyehd/tests/remove.rs`.

**Interfaces — produces:**
- `pub fn is_holder_of(pid: u32, id: &str) -> bool`: `KERN_PROCARGS2` names a `cthux-holder` and holds `--id`, `<id>` before any `--`.
- `pub fn note(layout: &Layout, id: &str) -> Removing` and `pub async fn end_session(layout: &Layout, note: Removing) -> bool`: true once its processes are gone. (Changed after the review: the note replaces the bare id.)

The child is signalled only while its parent pid is the holder (`PROC_PIDTBSDINFO`), the foreground group (`e_tpgid`) only while a member's `getsid` is the child's pid.

- [ ] Unit test `procargs_id`: the parser finds the id in `["cthux-holder","--id","ab","--name","--id","--","x"]`, and not in one whose only `--id ab` follows `--`.
- [ ] Unit test `only_the_holder_itself`: `is_holder_of(std::process::id(), "ab")` is false, and so it is for pids 0 and 1.
- [ ] Implement, run `cargo test -p rlyehd --lib end`, commit. The behaviour on real sessions is tested through Task 2's request.

### Task 2: `RemoveWorkspace` in rlyehd

**Files:** Modify `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/{store,registry,api}.rs`; test `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/tests/remove.rs`.

**Interfaces — produces:**
- `Request::RemoveWorkspace { id: String }` (`{"op":"remove_workspace","id":"w"}`), answered `Ok` or `bad_request`; `Event::WorkspaceRemoved { id: String }` (`workspace_removed`).
- `Store.removing: Vec<Removing>` (`id`, `child_pid`, `groups`, `at`), written as `"removing"` only when not empty.
- `Service::remove_workspace(self: &Arc<Self>, id: &str) -> Result<(), String>`. Events: a `SessionRemoved` for each live session, then `WorkspaceRemoved`.
- `Service::add` returns `Result<SessionInfo, String>`: Err when the workspace has gone.

- [ ] Proto test `v8_shapes`: version 8 and the two JSON shapes; `v7_shapes` asserts `>= 7`.
- [ ] Store test: `removing` survives save and load; a file without it loads as empty; an empty one isn't written.
- [ ] Integration tests, each waiting for the processes themselves:
  - `removes_the_sessions_and_nothing_else`: a shell, its child and a Claude stub end; the events come in order; their `run/` and `sessions/` files go; the workspace's folder stays; a Home session goes on.
  - `what_ignores_the_hangup_is_forced`: a foreground `trap '' HUP` script ends.
  - `a_background_job_goes_on`: a `nohup sleep … &` survives.
  - `a_holder_that_does_not_answer_is_ended`: a SIGSTOPped holder and its child go.
  - `a_restart_finishes_the_removal`: SIGKILL rlyehd right after `Ok`, with a session that ignores the hang-up; after the start it is not listed and its processes end.
  - `ended_sessions_do_not_come_back`: with a 60 s end grace, a session that ended before the removal isn't there after a reboot.
  - `a_session_in_the_making_ends_too`: with a slow holder, remove during `Create`; the answer is an error, and no session or process is left.
  - `home_and_unknown_ones_are_refused`, `nothing_ends_when_it_cannot_be_saved` (read-only home folder).
- [ ] Implement, run `cargo test -p cthux-proto -p rlyehd`, commit.

### Task 3: The app

**Files:** Modify `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{protocol,bridge,workspaces}.ts`, `app/ui/src/{App,WorkspaceSidebar,StartDialog}.tsx`, `app/ui/src/styles.css`; create `app/ui/src/AlertDialog.tsx`, `app/ui/src/RemoveWorkspaceDialog.tsx`; test `app/src-tauri/tests/app.rs`, `app/ui/src/workspaces.test.ts`, `app/ui/src/remove-workspace.test.tsx`.

**Interfaces — produces:**
- `RlyehClient::remove_workspace(&self, id: &str) -> Result<(), ApiError>`, command `remove_workspace`, `removeWorkspace(id: string): Promise<void>`.
- After a reconnect the client emits `WorkspaceRemoved` for each workspace it reported before that is gone.
- `neighbour(ws: WorkspaceInfo[], id: string): string | null`: the next one's id, else the previous one's.
- `AlertDialog`: `StartDialog`'s overlay, focus and key handling, moved out unchanged.

- [ ] Tests: `reduceWorkspaces` on `workspace_removed`; `neighbour` for a middle, last, only and unknown id; the client's removal and its reconnect; in the app: no button for Home, one on the selected workspace; the dialog's text for 0, 1 and several sessions; Cancel focused and ending nothing; a failure shown in the dialog; the neighbour shown when the event comes before the answer; another workspace's removal leaves the shown one alone.
- [ ] Implement, run `scripts/check.sh`, commit.
- [ ] Add `docs/spike/remove-workspace-checklist.md` for the check in the real app, commit.
