# cthux: sanity meter — Design

**Date:** 2026-12-25 · **Issue:** #135 · **Status:** approved by the user, 2026-12-25

**(user)** marks what the user decided. Everything else is Claude's call and can still be changed.

**Why:** with many sessions, questions, dialogs and work to try pile up. One glance should tell how much is on the user right now.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A ✔ (user)** | **Only show it** | Smallest. The interruptions stay as they are. |
| B | Also bundle notifications that aren't urgent | Calmer, but a question can come 15 minutes late. |
| C | Also ask orchestrators to hold back questions | Calmest, but costs tokens, and sessions idle unnoticed. |

## What

At the top of the sidebar, above "Waiting for you":

```
SANITY  ▓▓▓▓░░░░░░  slipping
3 waiting · oldest 42m · 9 switches
```

**The number** goes from 100 down to 0, by three things, each with a limit, so that none empties it alone:

| | Costs | At most |
|---|---|---|
| Each thing that waits for you | 10 | 50 |
| The oldest of them | 1 per 2 minutes | 25 |
| Each switch to another session's terminal in the last 30 minutes, after the first 5 | 3 | 25 |

- What waits is what "Waiting for you" counts: dialogs, questions and work to try, in all workspaces.
- A switch is going from the terminal of one session to that of another. Closing one and coming back to it is none.
- **Words:** `calm` from 70, `strained` from 40, `slipping` below. The colour goes from green to amber to red with them.
- The second line gives the reasons, only those that cost something. When nothing does, it isn't there.
- The tooltip says what brings it back: answer what waits, and stay with one session.
- It moves at once when something changes, and otherwise every 30 seconds.
- Until cthux knows what waits, the meter isn't there.

**Not built:** changes to notifications, a history, a setting to hide it or to change the weights, anything on the canvas or in full-size. The switches are only counted while the app runs and aren't saved.

## Constraints

Only the app changes, not the service or the protocol. No AI. It never takes the focus. Its state is also there for screen readers, as `Sanity: slipping, 37 of 100`.

## Done when

- With nothing waiting and no switches it is full and `calm`.
- Three things that wait, the oldest for 42 minutes, and nine switches give 37 and `slipping`; answering all of them brings it to 88.
- It never goes below 0 or above 100.
