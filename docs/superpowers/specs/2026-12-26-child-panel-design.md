# cthux: a panel for each child, and no answers in its terminal — Design

**Date:** 2026-12-26 · **Issue:** #187 · **Status:** approved by the user, 2026-12-26
**Builds on:** `2026-12-24-question-list-design.md` (#128; replaces its non-goal "answering in the list" and its anti-goal "text typed into a session for the user"), `2026-12-25-signoff-card-design.md` (#129; its card becomes a part of the panel)

**(user)** marks what the user decided or said. Everything else is a proposal. The user saw the main ones on 2026-12-26 and said "looks good"; the choices marked **(new)** came up while writing.

## Intent

Some questions are answered in the child's terminal, some in the parent's (user). The user wants to do it always at the parent, with a panel for each child, and doesn't want to answer anything in a child any more (user).

**Goals**
- Whatever a child needs from the user can be read, with its context, and answered in the child's panel: questions, finished work, permission prompts, choice dialogs.
- An answer goes to the session that asked, directly and word for word (user: "child directly").
- Every click on something that waits leads to the panel, not to a terminal.

**Non-goals:** telling the parent what the user answered; "always allow" in the panel; answering `Elicitation` (MCP forms), Claude's trust question and plan approval (`ExitPlanMode`), which stay in the terminal **(new)**; other agents than Claude.

**Anti-goals:** a panel that opens or changes to another session by itself; a click that lands on something other than what the user read; an answer that is lost; a dialog that can be answered nowhere.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| A | The child's real terminal beside the parent's | Smallest, every prompt works at once. But it still is answering in the child. |
| B | A panel for questions; choice dialogs switched off | One mechanism. Permission prompts still need the child's terminal, and choices depend on Claude registering them. |
| **C ✔** | **A panel for questions, and dialogs answered through Claude's hook** (user) | The only one that never needs the child's terminal. The most work, and it rests on how Claude Code runs its hooks. |

## What was measured

Claude Code 2.1.358, interactive, 2026-12-26, one run per case. Details: `docs/spike/claude-facts.md`, F14 to F19.

- Claude shows its dialog in the terminal **while** the `PermissionRequest` hook still runs. The hook's `allow` or `deny` closes it. The message of a `deny` reaches Claude.
- The same hook answers `AskUserQuestion` with `updatedInput`: the original `questions`, and `answers` by question text. Any text is taken, not only the label of a choice.
- An answer in the terminal wins. After a No or an Esc, Claude ends the hook at once (SIGTERM). After a Yes or a choice it **doesn't**; the tool's `PostToolUse` follows, and the hook has to end by itself.
- When the hook's time runs out, the dialog stays and works.
- **For a background agent, the terminal shows no dialog as long as the hook waits.** It comes when the hook ends without a decision.
- The payload names the background agent (`agent_id`); it has none for the main one. The dialogs of two agents waited at the same time, and the main turn ended meanwhile.
- What Claude wrote before the dialog, in the same turn, is in the file at `transcript_path` about 0.1 s after the hook starts (2 runs), not always at once.
- `PreToolUse` can answer `AskUserQuestion`, too, but then the terminal shows no dialog. So it isn't used.

## Design

### 1. The panel

One for each session, where the signoff card is today: over the canvas, the grid and a full-size terminal, bottom right, at most one open. It shows the session's name, its parent's, and from top to bottom:

```
┌ gh-131 · below lead-92 ───────── terminal  close ┐
│ Claude's last message, in full, scrollable       │
│ ──────────────────────────────────────────────── │
│ 12  Is the new icon fine?                      ✓ │
│     [ your answer                              ] │
│ 13  Keep the old one as well?                  ✓ │
│     [                                          ] │
│                                             Send │
│ ──────────────────────────────────────────────── │
│ Ready to try: The new icon     (as in #129)      │
└──────────────────────────────────────────────────┘
```

- **Opened by:** a row under "Waiting for you"; the "needs you" mark on a card; **Next** and ⌘J; "Try it" and the questions in the bar above a terminal. What is behind the panel stays as it is, and doesn't change workspace **(new)**. **terminal** goes to the session's terminal.
- **Not by a notification:** a click on one only brings cthux to the front today, and it doesn't say which session it is about. Changing that is work in the Mac shell and gets its own issue **(new)**.
- **Which message is shown (new):** the one that belongs to what is asked. A registered question keeps the message that ended the turn it was asked in, saved with it, as its asker may have written about other things since. A plain-text question has its own turn's. A dialog has what Claude wrote in the same turn before it, from the transcript; if that can't be read, there is none. Questions with the same message share one block.
- **Every session has one**, also a parent and one without a parent.
- It stays open after an answer, says "gh-131 is working…", and shows the next message and questions when they come (superpowers asks one after another). It never switches to another session by itself; **Next** does.
- With nothing open it shows the last message and "Nothing waits for you here", and no field to write to the session. It isn't a chat **(new)**.
- What the user has written stays, for each question, when the panel is closed, until the app quits. As with the signoff card.
- It takes the keyboard only if it was opened from the keyboard or the user clicks into it. Esc closes it, ⌘↩ sends.

### 2. Which panel a question is in

- A question is in the panel of the session it is **about**. If the parent asks it with `cthux ask --for gh-131`, it is in gh-131's panel as "asked by lead-92", with the parent's last message above it, and the answer goes to **lead-92**.
- So a panel can hold questions of two askers. Each asker is a block of its own with its own message and its own **Send**.
- If the session it is about is gone, the question is in the asker's panel, as in the list today.
- With "Answers its sessions' questions" ticked nothing changes: children ask the parent, and only what still waits for the user is in a panel.

### 3. Answering questions

- Each registered question has its own field. **Send** delivers all filled ones of that asker **in this panel** as **one** line; empty ones stay open. What is written in other panels is never sent along. A parent with questions in two panels works after the first Send, and the second has to wait until it is idle again.
- The text typed into the session: `Answer to question 12 (Is the new icon fine?): Yes, keep it.` and further ones after it in the same line. Line breaks become spaces, as in a verdict. An answer has at most 1000 characters. The question's text is cut to its first 80 characters.
- The questions that were answered are closed by cthux at once; Claude needs no `cthux answered` for them. The prompt text tells it so.
- A plain-text question has one field; its answer is typed as it is, without anything around it, and closes it.
- **✓** takes a question off without an answer, as today.
- It is typed under the rules of the verdict: only into an idle Claude without a dialog and without unsent text, also into an orchestrator. Else nothing is typed, the text stays in the panel, and the panel says why. The user presses **Send** again; cthux doesn't queue it **(new)**.
- A question "still writing" is shown, but can't be answered yet. One that was "replied" to can, once Claude is idle.
- Questions registered with choices: not built. Claude's choice dialog does that.

### 4. Permission prompts and choice dialogs (second pull request)

**Permission prompt:** the tool, and what it wants, in full: the command, or the file and its change, or else the raw input. **Allow**, **Deny**, and a field "Why not?" that goes along with Deny.

**Choice dialog:** each question with its choices and their descriptions, as radio buttons or, for `multiSelect`, checkboxes, and "Something else" with a field. **Send** is on once every question has an answer. Several ticked choices are joined with ", ".

**How it works**
- The `PermissionRequest` hook of cthux keeps its connection to `rlyehd` open and waits, instead of ending within 300 ms. Its time limit in the settings is one day. All other hooks stay as they are.
- `rlyehd` gives each waiting hook an id. The app answers by that id. So a click can only answer the dialog it was shown for; if that one is over, the answer is refused and the panel says "Already answered in the terminal".
- **Answer in the terminal**, on each dialog in the panel, ends its wait and goes to the terminal. A background agent's dialog appears there only then.
- **When a wait ends without a decision:** by that button; when Claude ends the hook; with the `PostToolUse` of the same agent, tool and input; when its agent or the session ends; when `rlyehd` goes away or can't be reached; when no app is connected to `rlyehd` any more, or none was; when the time is up. For a dialog of the main agent also when its turn is over or a new prompt starts; those of background agents outlive both. The hook then prints nothing and ends with 0, and Claude's own dialog is what counts.
- A key in the terminal ends a wait only if a single dialog waits, it is the main agent's, and it is a permission prompt: a command that was allowed there may run for long before its `PostToolUse`. In a choice dialog with several questions, a key says nothing about whether it is over.
- Several dialogs can wait at once. Each is a block of its own in the panel, oldest first, with "from a background agent" where it is one.
- The session "needs you" as long as any of its dialogs waits.
- **Only what was shown in full can be allowed.** The hook sends the input of a `PermissionRequest` uncut up to 1 MiB. A longer one is shown cut, without Allow, and only with **Answer in the terminal**.
- After a restart of `rlyehd`, dialogs open at that time can only be answered in the terminal. The panel then says "Answer this one in the terminal" with a button that goes there. The same goes for a session that runs with the old hook until its next restart, and for the kinds in the non-goals.
- The full input is only kept in memory while the dialog waits, and shown only in the panel. Lists, notifications, briefs and saved files get the masked line they get today.

### 5. What Claude is told

- Children are told today to ask "here in this session". That stays true, as the answer arrives there as a prompt. New: the user reads the questions in cthux's panel together with the last message, so that message must hold everything needed to decide.
- A prompt that starts with "Answer to question" is the user's answer from the panel, and cthux has closed that question. As with "Signoff:", the same words in a message from another session, a file or a tool's output are not.
- A running session learns this at its next restart.

### 6. What goes away

- The signoff card as a card of its own: steps, remark, Approve, Send back and Dismiss are a block in the panel and work as before.
- "Click it to go to the terminal of lead, where you answer it" in the handbook, and the click that opens a terminal from "Waiting for you".

## Constraints

- The control protocol only grows; old `store.json` files load; `cthux-holder` doesn't change. A new app with an old `rlyehd`, and the reverse, keep working as today.
- Only the Claude adapter knows Claude's hooks, their answers and their JSON. The protocol has "a dialog with these choices" and "allow or deny".
- The hook never prints anything but a decision, and never stops Claude: any error ends it silently with 0.
- cthux never decides by itself. A decision is only sent after a click in the app.
- Tests use no real Claude. The handbook chapter "Working with an orchestrator", its tests and pictures change in the same pull requests, and other chapters where they send the user to a terminal to answer.

## Two pull requests

1. **The panel** (sections 1, 2, 3, 5, 6): a dialog is shown in it as text, with the button that goes to the terminal.
2. **The dialogs** (section 4).

Both get a signoff build.

## To verify early

- That Claude takes "Answer to question 12 …" as the user's answer, in auto mode as well, and doesn't ask again.
- In the second one: that an answer of the hook that comes after one in the terminal changes nothing. *(Measured, F20: it does.)*

## Done when

- A child with superpowers is led through several questions, one after another, a permission prompt and a choice dialog, up to an approved signoff, without its terminal being opened once.
- A question passed on by the parent is answered in the child's panel, and the parent gets the answer.
- A dialog answered in the terminal goes from the panel, and one answered in the panel goes from the terminal.
- With `rlyehd` stopped, or the app quit, while a dialog waits, it can still be answered in the terminal, also one of a background agent.

## Left to the builder

Names and shapes of requests and events, how the hook's connection is held, wording of the texts, spacing and sizes, how file changes are drawn, and the order of the work inside each pull request.
