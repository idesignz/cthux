# Plain-text question Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A session whose Claude ended its turn with a question in its text shows "needs you" until the user deals with it.

**Architecture:** A pure function finds the question in a report. The Claude adapter reports it as opened or closed, the registry keeps it on `SessionInfo` and saves it. The app derives the shown state from state and question; everything about typing keeps using the raw state.

**Tech Stack:** Rust, React, vitest; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-plain-question-design.md`

## Global Constraints

- Nothing outside `agent/claude.rs` knows Claude's hooks. New fields are `#[serde(default)]`; `STORE_VERSION` stays 4.
- `line` ≤ 160 characters, `text` ≤ 2000.
- Never touch `~/.local/state/cthux`, `target/release/` or `launchctl`; never install or restart the app.

## Review Focus

- A prompt with only an image (empty text) still closes the question.
- `?` in a URL's query, a code block (also one never closed) or inline code: no question.
- An abbreviation like `z. B.` doesn't cut the shown sentence.
- The app reconnects: a question already there doesn't notify again.
- A store or service from before this field: no question, no error.

### Task 1: Find the question

**Files:** Create `crates/rlyehd/src/question.rs`; modify `headline.rs` (share `fence`, `plain`), `lib.rs`, `crates/cthux-proto/src/control.rs`.

**Produces:** `cthux_proto::OpenQuestion { line: String, text: String }`; `question::open_question(report: &str) -> Option<OpenQuestion>`.

- [ ] Tests in `question.rs`: last two paragraphs, the last first, a third from the end doesn't count; code, URLs, quotes don't count; list marks go; `z. B.`; limits. See them fail, implement, see them pass, commit.

### Task 2: Keep it with the session

**Files:** Modify `agent/mod.rs`, `agent/claude.rs`, `registry.rs`, `store.rs`, `restore.rs`; test `tests/claude.rs`, `registry.rs`.

**Produces:** `HookOutcome::question: Option<Option<OpenQuestion>>` (`Some(None)` closes it); `SessionInfo::question: Option<OpenQuestion>`.

- [ ] Adapter tests: `Stop` opens; `Stop` without one leaves it; a prompt of the user's closes it, also an empty one; a message or notice doesn't; `SessionStart` `startup` and `clear` close it, `resume` and `compact` don't.
- [ ] Registry tests: announced in one `SessionUpdated` and saved; `input_seen` keeps it; `set_done(true)` closes it; another agent, or another agent session, closes it.
- [ ] Service test: it survives a restart of rlyehd; an issue may still be dropped.
- [ ] Implement, pass, commit.

### Task 3: Show it

**Files:** Modify `protocol.ts`, `sessions.ts`, `workspaces.ts`, `notify.ts`, `briefs.ts`, `minimap.ts`, `BriefPanel.tsx`, `FullSize.tsx`, `SessionNode.tsx` in `app/ui/src`, and their tests.

**Produces:** `shownState(s: SessionInfo): SessionState` in `sessions.ts`: `needs_you` with an open question, else the state.

- [ ] Tests: labels, badge count, activity line and brief part with a question; the notifier notifies once per question, not while focused, before the sync, or at a re-announcement.
- [ ] Implement, pass, commit.

### Task 4: Check and hand over

- [ ] `scripts/check.sh` passes; a fresh reviewer reads the branch; fix; push; PR against `main`.
