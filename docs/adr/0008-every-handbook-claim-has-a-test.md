# 8. Every claim in the handbook has a test

**Status:** Accepted, 2026-12-25

## Context

People who don't know cthux need a handbook, and it should also be the safety net against regressions. In a handbook we knew, each chapter had a test, but nothing noticed a sentence without one, and old screenshots stayed.

## Decision

Each block of the handbook names the test that proves it, or says why none can. `scripts/check.sh` fails otherwise. The screenshots come from the same tests.

The tests run the real UI in a browser against a real, separate service. Only `claude`, `gh` and what macOS alone can do are stand-ins.

Turned down: a simulated service, as a claim could pass while cthux is broken; and driving the real window through macOS accessibility, which is slow, fragile and takes over the screen.

## Consequences

- Changed behaviour changes the chapter, its test and its pictures in the same pull request.
- The full check takes longer.
- The check can't tell whether a test proves its sentence. That is for the review.
- Playwright's WebKit isn't quite the Mac's web view, so a signoff build has the last word on look and feel.
- The tests rely on Tauri's internals for the stand-in, which an update can change.

How to write it: `docs/handbook/README.md`.
