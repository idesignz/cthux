# 4. Briefs are written on the side, and mostly quoted

**Status:** Accepted, 2026-12-23

## Context

A brief says what a session is for and how far it got. One that is confidently wrong is worse than none. In a test on five real sessions, 4 of 30 "done" points by Apple's on-device model were wrong and 8 were repeats, while its summaries of issues held up (`docs/spike/briefs-facts.md`).

## Decision

cthux writes the briefs itself, from the issue and the session's reports, with a small model that has no tools. The sessions don't write them: that would cost their attention, and a stuck session would have a stale brief.

Apple's model is the default and writes only what the issue is about. Everything where a mistake would mislead is quoted word for word. Claude can be chosen instead; it also writes "Done" and "Next".

## Consequences

- Sessions never notice that a brief is written.
- Briefs are free and stay on the Mac by default. cthux never switches to a paid model by itself.
- A brief only knows what the session said.
- The build needs a Swift helper, `helpers/cthux-brief`.
