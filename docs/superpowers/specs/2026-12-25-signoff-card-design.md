# cthux: a card for work that is ready to try — Design

**Date:** 2026-12-25 · **Issue:** #129 · **Status:** built without a design discussion, as the user asked ("dive right in"). The choices here are Claude's, except where it says (user), and can still be changed.
**Builds on:** `2026-12-24-question-list-design.md`

**Why:** what to try stands only in a terminal or a message and scrolls away while the user clicks through the app, and the verdict has to be typed.

**What**
- `cthux ready "WHAT" "STEP"…` registers finished work with 1 to 20 steps. It is a registered question with steps, so its turns, saving, Next, and the refusals of `cthux done` and `cthux close` are those of a question.
- The list says `Ready to try: WHAT`. A click there, or "Try it" above the terminal, opens the signoff card over the canvas, without leaving what is shown. Its ticks and the remark stay when it is closed, until the app quits.
- **Approve** types `Signoff: approved. WHAT` into the session that registered it. **Send back** needs a remark and types `Signoff: sent back. WHAT — REMARK`. Typed, the work is off the list. After fixing, the session registers it again.
- **Dismiss** takes it off without a verdict.
- It is typed under the rules of a dropped issue: only into an idle Claude without a dialog or unsent text. Otherwise the card says why, and offers to open the terminal. A remark has at most 1000 characters.
- **Also typed into an orchestrator** (user, 2026-12-25). That is an exception from #92, as the user presses the button to answer it. A dropped issue still never is.
- Orchestrators and the sessions below them are told. A running one learns it at its next restart.

**Approaches:** steps on a registered question (picked: one mechanism for everything that waits). A type of its own: the same life written twice. A command that waits in the background and prints the verdict: works for orchestrators too, but it dies with a restart, and Claude's auto mode may not take a command's output as the user's word.

**Permission:** the settings that cthux gives each Claude allow `cthux ready` like `ask`, `answered` and `questions` (user, 2026-12-25), and still not `done` or `close`.

**Not built:** pictures or a link to the build in the card, a pull request button (#1).
