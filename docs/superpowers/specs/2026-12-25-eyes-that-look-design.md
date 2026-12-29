# cthux: eyes that look — Design

**Date:** 2026-12-25 · **Issue:** #143 · **Status:** approved by the user, 2026-12-25
**Changes:** "No blinking or other new movement" in `2026-12-24-cthulhu-look-design.md` §3.3: a pupil now moves, but only for a message.

**(user)** marks what the user decided. Everything else is Claude's call and can still be changed.

**Why:** the pulse of a message is gone after about a second. A glance that stays a little longer tells who just talked to whom, and gives the eyes some character. It has to be subtle (user).

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A ✔ (user)** | **A glance per message** | Calm, and each movement means something. |
| B | Keep looking at the last partner | Simpler, but most eyes point somewhere for hours, which says nothing. |
| C | Follow the mouse pointer | Distracting, and says nothing. |

## What

- For 4 seconds after a message, the pupils of its sender and its receiver are turned towards each other's cards. Then they go back to the middle.
- With several messages, an eye follows the newest one.
- Only open green eyes (working). An amber slit keeps looking at the user, a shut eye stays shut. One that opens within the 4 seconds opens already looking at the other.
- A pupil turns in 0.3 s, by at most 3 px sideways and 1.8 px up or down of the eye's 18×12 px, and never leaves the eye.
- Only on cards and open terminals on the canvas, and only if both sessions are on it.
- With "reduce motion" on, the eyes stay in the middle.
- No blinking, no wandering, no bigger eyes, no setting.

**How:** `glance.ts` gives each session's direction from the messages, the layout and the canvas's clock, which also wakes at the end of a glance (`nextExpiry`). The eyes read it from a context that changes only when a direction does, so that other news redraws no card.

## Steps

1. `glance.ts` and `nextExpiry`. Tests: both ends, the newest wins, 4 seconds, both on the canvas.
2. `StatusEye` gets `look`. Tests: only a working eye turns, and the pupil stays inside the lid in every direction.
3. The wiring in `Canvas.tsx` and `SessionNode.tsx`. Tests: through the app.
4. Look at it in WebKit, run `scripts/check.sh`, then a signoff build.
