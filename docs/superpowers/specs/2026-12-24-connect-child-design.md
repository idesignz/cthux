# cthux: a new child connects with its orchestrator — Design

**Date:** 2026-12-24 · **Status:** approved by the orchestrator for the user, 2026-12-24 · **Issue:** #112
**Builds on:** `2026-12-24-orchestrator-design.md` (§2, §5)

**(user)** marks what the user asked for, **(orchestrator)** what it decided for them, **(my call)** a default that can still change.

## Intent

"When dropping an issue on an orchestrator, send a message to the new terminal to make sure they are connected" (user). Until now the child's first prompt was only `work on gh issue #858`. That it reports to its orchestrator stood only in its system prompt, where the user doesn't see it.

**Non-goals** (orchestrator): sessions not started from an issue, as a first prompt there would start a turn nobody asked for; a sign on the card; changes to the orchestrator's instructions, which would ask running orchestrators for a restart.

**Anti-goals:** text typed into an orchestrator's prompt (user, #92); authority given by a prompt.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **Add it to the first prompt Claude is launched with** (orchestrator) | Visible in the new terminal, nothing to type or to time (F7 in `claude-facts.md`). The child writes first; the orchestrator's answer shows the way back. |
| 2 | Type a second message into the child | Only possible once it is idle, so after its first turn: too late. |
| 3 | The orchestrator writes first | Something would have to be typed into it. |

## Design

After the tracker's phrase, the first prompt goes on (`NAME` is the orchestrator):

> Your orchestrator in cthux is "NAME". Before anything else, tell it in one message with SendMessage that you are connected and which issue you have. That is also your message about what you start on: don't send a second one for it.

- **When** (orchestrator): the session is started from an issue and an orchestrator decides for it, however far above. So also after a drop on the canvas that lands below one. Otherwise the prompt stays exactly as it was.
- **One message, not two:** the system prompt already asks for a message "when you start on a task or an issue". It stays, as it also covers later tasks and sessions without an issue. The last sentence of the new text says that this message is that one.
- **Issue with open sub-issues:** the text follows "Don't start working on it until I say so." The message doesn't count as starting.
- **No authority:** the text only names the orchestrator. What it may decide stays in the system prompt.
- **Once:** only the first launch gets a first prompt. A restart or a restore doesn't send it again.
- The text belongs to the Claude adapter, as it names Claude's tool.

## Not known yet

Whether real children follow the text, and send one message. To be tried in the signoff build.
