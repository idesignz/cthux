# Fit to view button: plan

**Spec:** `docs/superpowers/specs/2026-12-23-fit-button-design.md`

One task, in `app/ui/src`:

- [x] Tests in `canvas.test.tsx`: `fit_to_view_shows_the_whole_canvas` (fits with 15 % padding and at most 1:1; no card moves, nothing is saved), and "Fit to view" in the empty-canvas and keyboard tests. See them fail.
- [x] `CanvasCorner` takes `onFit: () => void`; `Canvas` passes `fit`. A `.corner-buttons` row holds both buttons; `.arrange` becomes `.corner-button`.
- [x] Check 6 in `docs/spike/canvas-checklist.md` names the button.
- [x] `scripts/check.sh`, push, PR.
