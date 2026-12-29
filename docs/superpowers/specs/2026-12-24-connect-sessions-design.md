# cthux: connecting two existing sessions — Design

**Date:** 2026-12-24 · **Status:** approved by the orchestrator session, for the user · **Issue:** #83
**Builds on:** `2026-12-24-orchestrator-design.md` (§1, §3)

## Intent

A session gets its parent only when it is made. Two that exist can't be connected afterwards. Now a drag from the handle of one card to another card makes the second the child of the first; a button in the message history removes the connection.

**Non-goals:** moving a session to another workspace; telling running orchestrators that they gained or lost a child; restarting or typing into a session.

## Rules

- One parent: a new connection replaces the old one. The children of the moved session stay with it.
- No loops, not itself, both in the same workspace. The service enforces this; the check in the app is only the hint.
- Only the parent link changes. Position, terminal and run stay.
- Saved, and survives a restart.

## Approaches (marking during the drag)

1. **✔ An attribute on the card under the pointer,** as a drop of an issue does. No card renders again.
2. React Flow's `isValidConnection` with a connectable top handle. It goes by the distance to a handle, so a drop on empty canvas near a card could connect.

## Service

- `SetParent { id, parent }`; no `parent` clears it. `Ok`, or `BadRequest` with a reason the user can read.
- If nothing changes, nothing is saved or announced; else one save and one `SessionUpdated`.
- The loop check walks the tree as it is saved: live sessions, those that couldn't be restored, and those that ended within the grace. All of them can come back with their place. If only one of the latter two makes the loop, the reason says so.
- Within the grace, a child of an ended session is saved below that one. A new link wins over it.

## App

- During the drag, the card under the pointer is lit, and a label at the pointer says `Child of A`, or `Child of A instead of C`. A card that A is below is marked as blocked, with a dashed red outline, and the label says `A is below B already`. On A itself and on its children nothing is lit.
- Dropped on the canvas, the drag makes a new session, as before.
- In a free workspace the cards stay where they are; in an arranged one they slide to their new places.
- The history of a pair that is parent and child now has a button `Disconnect`. No confirmation. Its tooltip: `B will have no parent`, and if an orchestrator still decides for B: also what a restart changes and who decides until then, in the card's words.
- If the service refuses, a dialog gives its reason.

## What a running session learns

Nothing new is built. Who decides is worked out from the parents, and the card compares it with what the running Claude was told: `Restart to let B decide` (tooltip: `A decides until then`), or `Restart to end A's say`. This also reaches sessions further down. Known limit: a running orchestrator isn't told about a child it gained or lost, as is so today for one made after it started.

Messages are kept per pair of sessions: the history with an old parent stays under ✉ on both cards, and a new edge shows what the pair exchanged before.
