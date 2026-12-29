# An orchestrator merges and coordinates by default (#122)

**Status:** approved by the user, 2026-12-24 · **Changes:** `2026-12-24-orchestrator-design.md` §2 and §4

**Why:** every orchestrator decides for the sessions below it. That is too much for a default: the user wants it to merge and coordinate, and to get the children's questions themselves, unless its system prompt says otherwise.

**What:** a checkbox "Answers its sessions' questions", off by default, in the new-session dialog and the dialog behind ◆. It is saved with the session and sets both the orchestrator's text and its children's.

- **Off:** a child asks the user, in its own terminal, about the design, branch, commits, pushes and the pull request. It tells the orchestrator only what it starts on and when it is ready. The orchestrator merges in order, has heavy test runs go one at a time, builds once at the end and cleans up. It sends a child that asks it something to the user.
- **On:** as before, and cthux's fixed part says so. Only then do the dialogs show the auto mode hint.
- **Card and full-size:** `↑ lead-92` in both cases; the tooltip says "coordinates" or "decides for this session".
- **Changed later:** the orchestrator and its children need a restart, and their cards say so, as with other changes. Until then a child follows what it was told at its start.
- **Existing orchestrators** keep deciding until the user unticks the box. A Claude that reports in the old form was told that its orchestrator decides.
- **Own instructions** are used word for word and don't tick the box. cthux's fixed part says whether it decides, so that instructions edited before the box was ticked don't contradict it.
- **Nested:** a session follows the nearest orchestrator above it, by that one's box. Only the topmost merges.
- `cthux done` and `cthux close` work with the box on or off: they are coordination.
- `CLAUDE.md` of this repository: a child asks the user, unless its system prompt says that the orchestrator decides.
- The first prompt of a dropped issue no longer says that the message at the start is the only one expected: the child also tells when it is ready.

**Approaches:** the checkbox (picked). Only new default instructions: they never reach the children, which would go on asking the orchestrator. Guessing from edited instructions whether it may decide: unreliable, and it is about authority.
