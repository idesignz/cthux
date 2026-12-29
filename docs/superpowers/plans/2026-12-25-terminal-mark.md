# Terminal Mark Implementation Plan

**Goal:** The session list shows `>_` before the name of a session in which a shell runs, and follows a change.

**Architecture:** `Row` in `SessionList.tsx` derives it from `runningAgent(s)`; rows already render again on `session_updated`.

**Spec:** `docs/superpowers/specs/2026-12-25-terminal-mark-design.md`

## Review Focus

- A session created as Claude whose Claude ended: `>_` shows (`agent: "claude", running: "shell"`).
- An orchestrator in which a shell runs now: both ◆ and `>_`.
- A long name: only the name is cut, never the mark.

### Task 1: The mark

**Files:** `app/ui/src/SessionList.tsx`, `app/ui/src/styles.css`, test `app/ui/src/session-list.test.tsx`

- [ ] Failing test `marks_a_shell_and_follows_what_runs`: both directions through `session_updated`, for a session created as a shell and one created as Claude; the tooltip `name\nShell\nfolder`; with ◆. Adapt the two tests that pin the tooltip.
- [ ] `<span className="sess-shell" aria-hidden="true">{">_"}</span>` after ◆; `.sess-shell`: `flex: none`, Menlo, `--text-dim`.
- [ ] `npm --prefix app test`, `npm --prefix app run build`; commit.

### Task 2: The handbook

**Files:** `docs/handbook/02-finding-sessions.md`, `e2e/handbook/02-finding-sessions.spec.ts`

- [ ] Claim `sessions.shell`: `>_` marks a shell. Claim `sessions.shell-changes`: it goes away while Claude runs there. The test types `claude` in a shell and ends it with Control+C.
- [ ] `npm --prefix e2e run check`, chapter 02's tests; commit.
- [ ] After #151 is merged: merge origin/main, retake the pictures that changed, look at each, `scripts/check.sh`.
