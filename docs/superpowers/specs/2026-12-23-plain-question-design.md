# cthux: a question in plain text shows as "needs you" — Design

**Date:** 2026-12-23 · **Status:** approved by the user · **Issue:** #87

## Intent

When Claude ends its turn with a question in its text, the session shows as idle and nobody notices. It should show "needs you", as it does for a dialog.

**Goals:** dot, card, sidebar badge, notification and brief show the question; it stays until the user deals with it; it survives a restart of the service.

**Non-goals:** answering from the card; an AI that judges whether a text asks something.

**Anti-goals:** a polite question at the end blocks an issue from being dropped; a key pressed in the terminal clears the question before a prompt is sent.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **The open question is saved with the session, next to its state** | One more field. The state stays idle, so drops work and Enter clears nothing. |
| 2 | Set the state to "needs you" | Less code, but it blocks drops, and Enter, Esc or a digit clears it. |
| 3 | Keep it only in the brief | Sessions without a task have no brief and would show nothing. |

**Picked: 1.**

## Design

**Finding it.** At `Stop`, the last two paragraphs of the answer are checked, the last one first. Code, link addresses, quotes, headings and tables don't count. Tried on the 26 turn ends saved on 2026-12-23: 21 ask something. The last paragraph alone finds 19 of them, the last two find all 21, and none of the other 5 is flagged.

**Questions to other sessions** need no rule. They are sent as messages, which never reach `Stop`. The false hit named in the issue was such a message, stored among the reports.

**Showing it.** Everything that shows "needs you" for a dialog does so for an open question. The card and the notification show the sentence that asks, the brief its whole paragraph. A session without a task has no brief to open; its card still shows the question. A dialog's own question goes first while it is open.

**It ends with** the user's next prompt (also a dropped issue), marking the session as done, `/clear`, another Claude session starting there, or Claude quitting.

**It stays** during and after a turn that another session's message or one of Claude's own notices starts, without a second notification. A new question replaces it and notifies.

**After a restart** of the service it is still there. After a restart of the Mac it is there if cthux itself resumes the Claude session; in a shell session where `claude` was typed by hand, it is gone.

## Constraints

- Only the Claude adapter reads Claude's hooks. The control protocol only grows, and old `store.json` files load.
- Whatever decides about typing into a session (drops, answer keys, unsent text) keeps using the state alone.
