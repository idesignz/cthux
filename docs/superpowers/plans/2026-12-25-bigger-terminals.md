# Bigger open terminals: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** an open terminal takes 80 % of the canvas and follows the size of the window (#175).

**Architecture:** `App` measures `<main>`, the area both the canvas and full-size fill, with one hook, and passes the terminal size down. The pure layout functions take that size as a parameter. `LIVE` stays as the minimum and the default.

**Tech Stack:** React, React Flow, vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-25-bigger-terminals-design.md`

## Global Constraints

- 80 % of the canvas's width and height, whole pixels, never less than 720 × 460; all open terminals are the same size.
- Sizes change once, 150 ms after the last resize.
- A side panel doesn't change the size.
- The smallest zoom is 0.1.
- No PR before #149, #150 and #151 are merged. Pictures are retaken only after merging `origin/main` then.

## Review Focus

- The first paint: terminals open at the measured size, not first at 720 × 460 (Task 2).
- A resize that ends at the size it began with: nothing is laid out again (Task 2).
- A window too small for the minimum: 720 × 460, as today (Task 1).
- A resize while nobody uses a terminal: the view isn't sent to one (Task 3).
- A resize while full-size: the canvas has the new size on return (Task 3, the size lives in `App`).

---

### Task 1: The size, and layouts that take it

**Files:** modify `app/ui/src/layout.ts`, `graph.ts`, `view.ts`; test `layout.test.ts`, `graph.test.ts`, `view.test.ts`.

**Produces:** `type Size = { w: number; h: number }`; `liveSize(canvas: Size): Size`; `roomFor(homes, open, size: Size = LIVE)`; `toFlow(sessions, workspace, live, selected, perRow = Infinity, size: Size = LIVE)`; `MIN_ZOOM = 0.1`.

- [ ] Failing tests: `liveSize({w:1600,h:1000})` is `{w:1280,h:800}`; `{w:1001,h:801}` gives `{w:801,h:641}`; `{w:800,h:1000}` gives `{w:720,h:800}`; `{w:0,h:0}` gives `LIVE`. `roomFor` with `{w:1280,h:800}` puts a card at (252, 0) beside a terminal at (0, 0) to x = 1280 + `GAP`. `toFlow` with that size gives the open node that width and height, tidy and free, with no overlap. The far-apart `fitViewport` case stops at 0.1.
- [ ] Implement, run `npm --prefix app test`, commit.

### Task 2: Measuring the canvas

**Files:** create `app/ui/src/useLiveSize.ts`, `useLiveSize.test.tsx`; modify `App.tsx`, `Canvas.tsx`, `FullSize.tsx`.

**Produces:** `useLiveSize(area: RefObject<HTMLElement | null>): Size`. Measures `clientWidth`/`clientHeight` in a layout effect, then through a `ResizeObserver` and a `TrailingDebounce` of `RESIZE_MS = 150`. Keeps the same object while the size is equal. `Canvas` and `FullSize` get a prop `liveSize: Size` for `toFlow`.

- [ ] Failing tests: the first render that is painted has the measured size; two resizes 100 ms apart change it once, 150 ms after the second; a resize back to the old size renders nothing; unmounting cancels the timer.
- [ ] Implement, run, commit.

### Task 3: The terminal in use stays in view

**Files:** modify `app/ui/src/Canvas.tsx`; test `canvas.test.tsx`.

**Consumes:** `liveSize` prop; `aimAt({ show: id })` from `useSlide`.

- [ ] Failing tests, in the pane of 1600 × 1000: with terminal `a` in use near the right edge, a resize makes it 1280 × 800 and wholly in view with the 24 px margin; with no terminal in use, the view of a free workspace is unchanged; after a resize in full-size, going back shows the new size.
- [ ] In `Flow`, a layout effect on `liveSize` (not on mount) calls `aimAt({ show: activeId })` if there is one. Run, commit.

### Task 4: Handbook

**Files:** modify `docs/handbook/03-canvas.md`, `e2e/handbook/03-canvas.spec.ts`.

- [ ] Before the sentence about making room: "An open terminal takes up most of the canvas. It gets bigger or smaller with the window. `<!-- claim: canvas.terminal-size -->`"
- [ ] Test: at 1280 × 800 the terminal is 80 % of the canvas wide and high; after `setViewportSize({ width: 1600, height: 1000 })` it is again. See it fail with a wrong factor.
- [ ] Run chapters 01, 03, 04 and 08 (as far as they exist) and `npm --prefix e2e run check`. Fix what assumed the old size. Commit.
- [ ] Later, after the handbook chapters are merged: merge `origin/main`, retake the affected pictures, look at each, run `scripts/check.sh`.
