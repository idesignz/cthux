# cthux: one list of everything that waits for you — Design

**Date:** 2026-12-24 · **Status:** approved by the user, 2026-12-24 · **Issue:** #128
**Builds on:** `2026-12-23-plain-question-design.md`, `2026-12-24-orchestrator-default-design.md`, `2026-12-24-session-list-design.md` (drops its non-goal of a key for the next one that needs you)

**(user)** marks what the user decided or said. Everything else is a proposal they can still change.

## Intent

With several sessions running, some questions wait in the orchestrator and some in the sessions themselves, and it gets hard to keep track (user). An orchestrator asks questions of its own and passes on others' (user). There is no one place that shows everything the user still owes an answer to.

**Goals**
- Every open question of every workspace in one list, each with its own row.
- A question belongs visibly to the session it is about, also when the orchestrator asks it.
- A registered question never goes away just because Claude forgot a step.
- One click, or one key, leads to the terminal where it is answered (user: answers are given in the terminal).

**Non-goals:** answering in the list (user: later, perhaps); the signoff card (#129); judging by AI whether two questions are the same; notifications beyond one per new question.

**Anti-goals:** the view jumps by itself; text typed into a session for the user; the same question in two rows as a normal case; a question that vanishes because Claude forgot a step.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| 1 | Only a list of what cthux detects today | Smallest. A repeated question shows twice, and three questions in one message are one row. |
| 2 | 1, and orchestrators are told not to repeat open questions | Fewer duplicates. Still one row per message. |
| **3 ✔** | **Claude registers each question with a command** (user) | A row per question, tied to its session. The most work; needs detection as a fallback, and a way to tell which ones are answered. |

## Design

### 1. The commands

    cthux ask "<question>"                     registers a question to the user
    cthux ask --for <name> "<question>"        an orchestrator's, about a session it leads
    cthux ask --for <name> --anyway "<question>"
    cthux answered <number>…                   closes questions this session asked
    cthux questions                            lists the ones this session asked that are open

- They work inside a cthux session, known by its `CTHUX_SESSION_ID`, like `cthux done` and `cthux close`. They print one line and exit with 0 only if it was done. `ask` prints the number; `ask` and `answered` also print what else is open, so Claude finds the numbers again after its context was compacted.
- Numbers are unique across cthux, count up, and are never reused.
- `--for` needs the caller to be the nearest orchestrator of `<name>`, the same rule as `cthux done`.
- `--for` is refused while `<name>` has an open question or dialog of its own; the refusal quotes what is open. `--anyway` is for one that is really different.
- The check works in one direction: if the orchestrator asked first and `<name>` then asks the same, there are two rows. Refusing the session could block a real question.
- `answered` works only for the session that asked.
- The question is one line of plain text; longer than 500 characters is refused.
- `ask` doesn't wait for the answer. Claude still writes the question in its answer, with its context, and ends its turn.

### 2. From asking to closing

A question **counts** (needs you, number, notification, Next) once the turn it was asked in has ended, as Claude writes its context only then. Until then its row is there, dimmed, as "still writing". So it is also there if the turn breaks off. Several questions of one turn give one notification.

It closes:

- **By Claude:** `cthux answered`.
- **By the user:** ✓ on the row, or marking the asking session as done.
- **With its conversation:** `/clear`, another Claude conversation in that session, Claude quitting (not a restart by cthux), or the asking session closing. If the session a question is *about* closes, the question stays, under the asker.
- **Not by a prompt alone.** The user's next prompt in the asking session turns its questions to "replied": dimmed, not counted, skipped by Next. When that turn ends, those that Claude didn't close count again, without a second notification. So answering one of three leaves two, and a forgotten step leaves a row too many, never one too few. Only a prompt in the asking session does this; a reply given in the session the question is about doesn't.

Registered questions are saved and survive a restart of the service and of the Mac as a plain-text question does today.

### 3. What is detected, as a fallback

- Permission dialogs, `AskUserQuestion` dialogs and plain-text questions are found as today, and close as today. Each gives one row per session. A dialog with several questions shows the first and "+2".
- A plain-text question found at the end of a turn is dropped while the session has registered ones, as it mostly repeats them: Claude is told to write each question in its answer, too. One that was open before stays.
- **Known limit:** a dialog counts as answered at the first Enter, Esc or digit, as today. In one with several questions, the row goes at the first answer.

### 4. State

- An open registered question makes the asking session "needs you" wherever a plain-text question does: eye, card, badge, notification. For a `--for` question that is the orchestrator, where the answer is given, not the session it is about.
- It counts as an open question for `cthux done` and `cthux close`: both are refused for a session that asked one, or that one is about. One that was replied to but not closed still counts here, and for the refusal of `--for`.
- It doesn't block a restart of the session, which plain-text questions do: it is saved and still there afterwards.
- What may be typed into a session goes by its state alone, as today. Dropping an issue isn't blocked.

### 5. The list

At the top of the left menu, above Sessions:

```
▾ WAITING FOR YOU  4              Next ▸
  lead-92
    Merge #125 before #122?         4m  ✓
    gh-131 · asked by lead-92
      Is the new icon fine?         2m  ✓
  gh-140
    wants to use Bash               1m
```

- All workspaces. Questions stand under the session they are about; sessions under their orchestrator, if it has questions too.
- Groups are sorted by their longest-waiting question, so new ones come in at the bottom and rows don't change places.
- A row shows the question on up to two lines, the full text in the tooltip, and how long it has waited. ✓ is there for registered and plain-text questions, not for dialogs.
- A click opens the terminal of the session that **asked**, exactly as a click in the session list does, across workspaces and in full-size.
- With nothing waiting, the section is only its heading, "Nothing is waiting for you". It folds like the others and keeps its number when folded.

### 6. Next

- **Next ▸** in the list and in the full-size header, also **⌘J**. It opens the session with the longest-waiting question, and from there goes on by waiting time, then starts over. Several questions of one session are one stop.
- Nothing jumps by itself. After an answer, the user presses Next.

### 7. The question at its terminal

Above an open terminal, on the canvas and in full-size, a bar shows the open registered questions that session asked, numbered, each with ✓. At the session a question is about, the bar shows it as "asked by lead-92", and a click goes there. It is there only while there are any. Dialogs and plain-text questions are on the terminal's screen already.

### 8. What Claude is told

Orchestrators and the sessions below them are told, in cthux's fixed part: register each question to the user on its own, before ending the turn; close the answered ones first thing after the user's reply; an orchestrator doesn't repeat a question that is open in a session it leads, and names the session with `--for` when it passes one on. Permission prompts aren't registered.

Sessions with no orchestrator aren't told, and rely on detection. The commands work there too.

A running session learns this at its next restart; cthux doesn't ask for one, as with #114.

### 9. Permission to run the commands

Without a rule, Claude Code may ask the user to allow `cthux ask`: a dialog in order to ask a question. The settings that cthux gives each Claude it starts therefore allow `cthux ask`, `cthux answered` and `cthux questions`, and nothing else; not `done` or `close`. The user allowed this on 2026-12-24 (user).

## Constraints

- The control protocol only grows, and old `store.json` files load. `cthux-holder` doesn't change.
- Only the Claude adapter knows Claude's hooks and settings. The questions themselves are independent of the agent.
- Waiting times need a start time that isn't saved today, for dialogs and plain-text questions too.
- Buttons have a visible control and work with Tab; a press takes no focus from a terminal.
- Tests use no real Claude.

## To verify early

- The allow rule in §9 matches how Claude writes the command, including quotes in the question, and also in auto mode.
- Claude registers reliably enough: try it with one orchestrator and two sessions in the signoff build.

## Done when

- An orchestrator with two questions of its own and one passed on shows three rows, the third under the right session.
- Answering one of them leaves the other two, also after a restart of the service.
- The orchestrator repeating a session's open question is refused.
- Next walks through all waiting sessions across workspaces, from the canvas and from full-size.

## Left to the builder

Shape of the requests and of the saved data, wording of the texts and refusals, spacing, and the order in which the parts are built.
