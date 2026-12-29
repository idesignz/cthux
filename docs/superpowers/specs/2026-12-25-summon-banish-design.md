# cthux: summon and banish — Design

**Date:** 2026-12-25 · **Issue:** #140 · **Status:** approved by the user, 2026-12-25
**Builds on:** `2026-12-25-living-tendrils-design.md`.

**(user)** marks what the user decided. Everything else is Claude's call and can still be changed.

**Why:** a new card is suddenly there and an ended one suddenly gone. A short moment for both makes the tree feel alive. It has to be subtle (user).

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A ✔ (user)** | **A light layer over today's canvas** | The layout works as before. A fading card and the ones that slide overlap briefly. |
| B | Close the gap only after the banish | A cleaner picture, but slower each time a session ends. |
| C | The card shrinks and slides along its tendril | Dramatic, not subtle, and hard to read with several at once. |

## What

- **Summon, 0.4 s:** the tendril grows from the parent to the child, and the card fades in as the tip arrives.
- **Banish, 0.3 s:** the card fades where it was, with its name and a shut eye, while its tendril draws back into the parent.
- **Nothing waits.** A new session takes clicks and keys at once. Other cards slide as today, in front of the fading one, which is only a picture: no clicks, not read by screen readers, not in the mini-map.
- **Only real changes:** nothing plays when the app starts, reconnects, switches workspace or comes back from full-size.
- A top-level session has no tendril and only fades. An open terminal fades as an empty frame.
- When a parent and its children end together, each tendril draws back to where its parent was.
- A crashed Claude keeps its card, so it isn't banished.
- With "reduce motion" on, all of it is at once, as before.
- No bounce, glow, sound or flying cards, and no setting.

**How:** `summon.ts` compares the canvas's sessions with those of the render before. New ones are marked for a moment, which gives the card and its tendril an animation from `styles.css`. Ended ones are drawn by `Banished.tsx` below the cards, in canvas coordinates and outside React Flow's nodes. A tendril grows by a mask along its centre line, so its shape isn't calculated again.

## Done when

- A new child's tendril grows and its card fades in, without a flash of the finished card before.
- Closing five children at once looks calm.
- Typing in a new session works from the first moment.

## Steps

1. `summon.ts`: `useSummon(flow, nodes)`. Tests: through the app, in `canvas.test.tsx`.
2. `TendrilShape.tsx`: the shape out of `MessageEdge.tsx`, with `grow: "out" | "back" | null`.
3. `Banished.tsx`, the wiring in `Canvas.tsx` and `SessionNode.tsx`, and the styles.
4. Look at it frame by frame in WebKit, run `scripts/check.sh`, then a signoff build.
