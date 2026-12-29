# cthux: living tendrils — Design

**Date:** 2026-12-25 · **Issue:** #138 · **Status:** approved by the user, 2026-12-25
**Changes:** "No blinking or other new movement" in `2026-12-24-cthulhu-look-design.md` §3.3 stays for the eyes; a tendril now breathes.

**(user)** marks what the user decided. Everything else is Claude's call and can still be changed.

**Why:** the look should be more than a themed diagram (user). A line shows what its child is doing, so an orchestrator and its sessions read as one creature. It has to be subtle (user).

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A ✔ (user)** | **Only light and colour** | The shape is drawn once. The calmest. |
| B | Tendrils that sway or tighten | More alive, but not subtle, and every shape is calculated again all the time. |
| C | Light that runs along the suckers | Easy to mistake for a message. |

## What

| The child's eye shows | Its tendril |
|---|---|
| working | green, with a breath of 4 seconds that dims it by a fifth at most |
| idle | dimmed to half, still |
| needs you | amber, still |
| unknown | green, still, as before |

- It goes by the state the eye shows (`shownState`), so a question in plain text counts as "needs you".
- **Only towards the child.** The first quarter stays steady green, then it changes gradually until 60 % of the way: siblings share one thick base at the parent, where mixed colours would look muddy.
- A change of state fades over a second.
- With "reduce motion" on, nothing breathes or fades. The colours stay.
- Thickness, position, suckers, message pulses, dashed lines, red clash lines and the legend stay as they are.

**How:** each tendril is filled with its own gradient, whose end takes its colour and animation from `styles.css`. The breath moves in small steps, a few a second, so that many working sessions don't redraw the canvas 60 times a second.

**Not built:** a setting for it, sound, anything in the mini-map or the session list.

## Done when

- Each state gives the look in the table, and a change of state changes it without a reload.
- With ten sessions working, dragging and sliding are as smooth as before.
- Amber can still be told from green when the whole tree is in view.

## Steps

1. `graph.ts`: `FlowEdge` gets `state: SessionState`, the child's `shownState`. Test: a child with an open question gives `needs_you`.
2. `MessageEdge.tsx`: the gradient from parent to child, its end with the class `tendril-end <state>`. Tests: the fill refers to it, a new state changes it, a faint line has none.
3. `styles.css`: the looks, the breath, and reduce motion.
4. Look at it in the real UI with ten sessions, run `scripts/check.sh`, then a signoff build.
