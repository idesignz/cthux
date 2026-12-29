# cthux: dropping an issue on the empty canvas — Design

**Date:** 2026-12-23 · **Status:** approved by the user, 2026-12-23 · **Issue:** #80
**Builds on:** `2026-12-23-issues-and-briefs-design.md` (§7.2, §8)

**(user)** marks what the user decided. **(my call)** marks a default they can still change.

## Intent

Starting an issue in a new session takes two steps today: create the session, then drop the issue on it. One drop on the empty canvas should do both.

**Goals:** no dialog on the way (user); the session is named after the issue (user); the issue starts as soon as Claude can take it (user).

**Non-goals:** the workspace prefix for sessions made in the new-session dialog (#3); connecting existing sessions (#83); a drop in full-size, where there is no canvas.

**Anti-goals:** an empty session left behind by a drop that failed; an issue that gets lost without a word; anything that answers Claude's trust question for the user.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **Launch Claude with the issue as its first prompt** | Nothing waits for the right moment to type, and a failed read leaves no session. The card appears only once the issue is read. |
| 2 | The service creates the session and types once Claude is ready | The card appears at once, but the waiting issue must be stored and cancelled, and the ready signal may come before the prompt takes text. |
| 3 | The app creates the session, waits, and does a normal drop | Smallest change, but the same early signal, and closing the window loses the issue. |

**Picked: 1** (user).

## Design

**The drop.** While an issue is over the empty canvas, the canvas is highlighted and the drag image adds `New session`. Cards, open terminals, panels and the canvas buttons don't count as empty canvas. Esc cancels, as today. After the drop, the image says `Starting #858…` until the answer is there.

**The service** then, in one request:

1. reads the issue. If it's closed or can't be read, it stops here;
2. picks the name and the parent session;
3. creates a Claude session in the workspace's folder, already linked to the issue, and launches Claude with the tracker's phrase as its first prompt. An issue with open sub-issues gets the "read, then wait for me" text, as with a drop on a session.

**Name** (my call): `<workspace>-<number>`, for example `web-858`. The workspace's name is lowercased, everything but letters and digits becomes a dash, and it is shortened so that the whole name fits into 40 characters. If nothing usable is left of it, the name is `issue-858`. If the name is taken: `web-858-2`, and so on.

**Parent** (user): a sub-issue becomes a child of the session in the same workspace that has its parent issue open, wherever it is dropped. If none or several have it, the new session stands alone.

**Place** (my call): in a free workspace, the card lands where the issue was dropped, also as a child. An arranged workspace stays arranged and places the card itself.

**Afterwards** (my call): the new card is selected and its brief opens, as after a drop on a session. A terminal in use keeps the keyboard, and nothing changes if you are in another workspace by then.

**Claude's trust question.** In a folder Claude doesn't trust yet, the card shows "needs you" as today. The prompt runs once the user has answered. `hasn't picked this up yet` must not show while the question is open.

**When it fails**, a dialog says why, and there is no new session: `#858 is already closed.`, or `Couldn't start #858.` with the reason.

**The same issue in another session** (my call): allowed, as in the earlier design (§7.2). The list then shows both.

**After a restart**, the session continues its Claude session and never sends the first prompt a second time. If Claude never got as far as having a session, the prompt is lost; the link and the brief stay (my call).

## Constraints

- Only the Claude adapter knows how a first prompt is passed on. The prompt is data: no shell may interpret it.
- The first prompt goes only to the first launch: a `claude` typed by hand later in that session must not get it.
- The control protocol only grows, and old state files load.
- Tests use no real `gh` or Claude. Nothing is installed without asking.

## Verify first

With real Claude, in a trusted folder and in a new one: a prompt given at launch is sent by itself, survives the trust question, and fires `UserPromptSubmit`. If it doesn't, go back to the user with approach 2.

## Left to the builder

The shape of the request, the highlight's look, and how the prompt reaches the launch script.
