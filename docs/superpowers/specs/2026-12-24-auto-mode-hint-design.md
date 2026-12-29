# Auto mode hint for orchestrators (#109)

**Why:** in Claude Code's auto mode, an orchestrator's answers to its children can be blocked, as cthux's system prompt doesn't count as the user's permission. The child then waits for nothing. It works once the user has typed into the orchestrator that it decides for its children. This rests on one blocked run and one successful try, with Claude Code 2.1.357 (F13 in `docs/spike/claude-facts.md`).

**What:** the new-session dialog with "Orchestrator" ticked, and the dialog behind ◆, say so under the line on what an orchestrator does:

> In auto mode, Claude Code can block its answers to its child sessions, because what cthux tells it doesn't count as your permission. Type this once in its terminal:
>
> Decide for your child sessions on design, commits and pushes, and answer them. [Copy]

- Copy puts the sentence on the clipboard and reads "Copied" for a moment. cthux never types or sends it: it has to be the user's own word.
- It stays findable: the dialog behind ◆ shows it before and after the session is made an orchestrator, from the card, the open terminal and full-size.
- It shows also when the instructions can't be read.
- The prefilled instructions don't change: that would ask running orchestrators for a restart.

**Not on the card, nor in the tooltip of ◆:** cthux can't know whether the sentence is still needed. Typing something isn't typing this, a message from another session arrives as a prompt too (F2b), and not everyone uses auto mode.

**Approaches:** a hint in both dialogs (picked: there before and after creation, nothing to dismiss). A notice after creation is gone when it's needed later. The sentence in the instructions would only reach the system prompt, which isn't enough.
