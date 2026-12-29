# Connect Sessions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Connect two existing sessions as parent and child by a drag, and disconnect them in the message history.

**Architecture:** One control request changes the parent link in rlyehd, which checks it against the saved tree. The app marks the card under the pointer without rendering, and everything else (edge, brief, who decides) follows from `SessionUpdated`.

**Tech Stack:** Rust (tokio, serde), Tauri, React, @xyflow/react, vitest.

**Spec:** `docs/superpowers/specs/2026-12-24-connect-sessions-design.md`

## Global Constraints

- Heavy cargo runs: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`; not around `scripts/check.sh`.
- `Canvas.tsx`: small changes only; `toggleLive` and `openTerminal` stay as they are (#84 works there).
- `CONTROL_PROTO_VERSION` becomes 10; the protocol only grows.
- The loop check reuses `authority::is_below`.

## Review Focus

- A session that couldn't be restored closes a loop → refused, with a reason that names it as such (Task 1).
- The parent ended a moment ago → the new link survives a reboot within the grace, and its end (Task 1).
- A drop on an open terminal → connects like a card (Task 3).
- The dragged-from session or the target ends during the drag → nothing happens (Task 3).
- The same connection dropped again → no request (Task 3).

---

### Task 1: Service

**Files:** `crates/cthux-proto/src/control.rs`, `crates/rlyehd/src/{api,registry}.rs`; tests: `crates/cthux-proto/tests/proto.rs`, `crates/rlyehd/src/registry.rs`, `crates/rlyehd/tests/{service,orchestrator,restore}.rs`

**Produces:** `Request::SetParent { id: String, parent: Option<String> }` (`{"op":"set_parent","id":"a","parent":"p"}`); `Service::set_parent(&self, id: &str, parent: Option<&str>) -> Result<(), String>`

- [x] Failing tests: `set_parent_round_trips`; `set_parent_connects_replaces_and_clears` (events, no event without a change, kept over a restart); `set_parent_refuses` (unknown id and parent, itself, child, grandchild, other workspace); `a_loop_through_an_unrestored_session_is_refused`; `a_new_parent_wins_over_the_grace` (saved within it and after); `connected_within_the_grace_stays_so_after_a_reboot`; `a_move_changes_who_decides_not_what_it_was_told`
- [x] Implement; the tests pass; commit

### Task 2: App bridge and rules

**Files:** `app/src-tauri/src/{lib,rlyeh_client}.rs`, `app/ui/src/{bridge,protocol}.ts`; create `app/ui/src/connect.ts`; modify `orchestrator.ts`; tests beside them

**Produces:**
- `setParent(id: string, parent: string | null): Promise<void>`
- `connection(sessions, from: string, to: string): { ok: boolean; label: string } | null` (null: a drop does nothing)
- `connectedPair(sessions, a: string, b: string): { child: SessionInfo; parent: SessionInfo } | null`
- `disconnectHint(sessions, child: SessionInfo): string`

- [x] Failing tests with the labels of the spec; implement; pass; commit

### Task 3: Canvas

**Files:** create `app/ui/src/ConnectDrag.tsx` (`useConnectDrag(sessions)` → `{ start, end, label }`); modify `Canvas.tsx`, `SessionNode.tsx`, `MessagePanel.tsx`, `styles.css`; test: `canvas.test.tsx`

- [x] Failing tests: drop on a card and on an open terminal sends `set_parent`; blocked, own child, itself, ended: no request; marking and label during a drag, gone after it; refusal shows a dialog; `Disconnect` on a tree edge only, with its tooltip
- [x] Implement; pass; commit

### Task 4: Check

- [x] `scripts/check.sh` is green; report the branch with what to try
