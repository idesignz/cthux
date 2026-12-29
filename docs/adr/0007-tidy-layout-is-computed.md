# 7. The tidy layout is computed, not saved

**Status:** Accepted, 2026-12-23

## Context

**Arrange** turns a workspace into a tidy tree that stays tidy while cards open, close and appear. Cards that the user placed by hand must never move by surprise.

## Decision

In a tidy workspace, positions are a pure function of the tree, the order of siblings and the card sizes (`app/ui/src/tidy.ts`). Only the flag `tidy` is saved. The first drag of a card saves all positions as they are on screen and ends the tidy state.

Turned down: saving the positions at each change, which rewrites them all day; and a layout library (dagre, elkjs), which is a heavy dependency and can reorder cards after a small change.

## Consequences

- Closing a card gives back exactly the layout from before.
- When a drag ends the tidy state, positions are saved before the flag is cleared. A crash in between leaves a tidy workspace, not a scrambled one.
- We maintain the layout ourselves.
