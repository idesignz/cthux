# cthux: issues and briefs — Design

**Date:** 2026-12-23 · **Status:** approved by the user, 2026-12-23; the Done part changed the same day after a test on real sessions (user, §6)
**Builds on:** `2026-12-16-cthux-v1-design.md` (§7.2 nodes, §7.5 messages, §8.2 agent adapters) and `2026-12-23-tidy-layout-design.md`. It is meant for Plan 6.

**(user)** marks what the user decided or asked for. **(my call)** marks a default the user hasn't explicitly confirmed, even where it was mentioned to them. **(builder)** marks what's left to whoever plans and builds it.

## 1. Intent and why

The user loses track when several issues are worked on in several terminals at once (user). A card shows a session's name, state and last activity, but not what the session is *for* or how far it got.

Two things fix that:

- The left sidebar lists the project's issues. Dragging one onto a session card starts work on it in that session (user).
- Every session with a task gets a **brief**: a short, partly AI-written summary of the issue and where the work stands, opened with an info button on the card (user).

**When the user comes back to a card after an hour, the brief says what the issue is about and where the work stands** (user: "2", over a summary of the ticket alone).

**Audience:** the user, with a main session and several workers per project. The first projects are on GitHub (user), with dozens of open issues, more than half of them sub-issues, some under a closed parent.

## 2. Goals

- See a project's open issues in cthux and start one by dragging it onto a card.
- See on every card which issue it works on, without opening anything.
- Open a brief that gives back the overview in a few seconds of reading.
- Drop an issue once, on the parent. The children's briefs follow from the messages main sends them (user: the issue goes to the parent; my call: how the children get theirs).
- Briefs are free by default and written on the Mac (user: Apple Intelligence).
- Other trackers and other brief writers can be added without changing the rest.

## 3. Non-goals

- Linear, GitLab and Jira. GitHub only for now; Linear is the likely next one.
- Changing issues from cthux: no create, edit, assign, comment or close. The sessions do that themselves, following the project's own workflow.
- Pull requests, checks and review state in the brief.
- Creating a session by dropping an issue on empty canvas (since designed on its own: `2026-12-23-drop-issue-on-canvas-design.md`).
- Showing issues that sessions outside cthux work on.
- Main handing out sub-issues by itself. The user still tells main (user).

## 4. Anti-goals: failure even if it technically works

- **A brief that's confidently wrong.** Better to leave something out than to invent it.
- **A drop does something the user didn't mean**: it answers an open question, sends a half-typed prompt, or puts a second issue on a busy session.
- **Briefs disturb the sessions.** A session must not notice that a brief is written about it.
- **Hidden costs.** cthux never switches to a paid AI on its own.
- **The design gets tied to GitHub, Claude or Apple.** Each lives behind its own seam.

## 5. Constraints

- The v1 and tidy-layout rules hold: every shortcut uses ⌘, core actions have a visible button, UI copy uses plain words, same palette, card 220×112 and live 720×460, additive control protocol with `#[serde(default)]`, and old state files load with no loss.
- Nothing outside the Claude adapter may know about Claude.
- cthux is in daily use while this is built: hermetic tests (no real `gh`, Claude or Apple model in the test suite) and no install without asking.
- **Apple's on-device model** needs macOS 26, Apple silicon and Apple Intelligence turned on. It takes 4,096 tokens per request, input and output together. The user's Mac qualifies (macOS 26.7, M5 Pro).
- **rlyehd runs under launchd with `PATH=/usr/bin:/bin:/usr/sbin:/sbin`**, so neither `gh` (`/opt/homebrew/bin`) nor `claude` is on its path.
- `cthux-hook` cuts every string at 16 KiB, so very long reports arrive without their end.

## 6. Approaches

**Who writes the briefs:**

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **cthux writes them on the side**, with a small AI model that gets the issue, the task message and the session's reports. | Sessions never notice, it works while a session is stuck, all briefs look the same, and the AI can be swapped. Each refresh is an extra AI call, and the brief only knows what the session said or showed. |
| 2 | Each session writes its own. | The session knows its work best. But it costs the session's attention and context, it can forget, the brief goes stale while the session is stuck, and every other agent has to play along. |
| — | Main writes all of them (dropped). | Sessions without a main would get none. |

**Picked: 1** (user), **with Apple Intelligence** (user), which since the second test writes only "about".

**What was measured** (2026-12-23, on the user's Mac; issues of a real project, invented session logs. The examples in this document are made up):

| | Apple Intelligence | Claude Haiku |
|---|---|---|
| Time | 1–3 s | 4–10 s |
| Cost per brief | none | about $0.001–0.003 |
| What the issue is about | good on three issues; a fourth (33,000 characters) was too long | good on the only one tried |
| Done | good, leaves out details | good |
| Now, next | unreliable: turned an open question into a decided next step, and missed that a session was waiting for an OK | good; "next" was far too long without a limit |

**Tested again on five real sessions** (`docs/spike/briefs-facts.md`): Apple's "about" holds up, but its "done" lists don't. Of 30 points, 4 were wrong and 8 were repeats. Claude's reports already open with their result in one line, so the brief quotes those lines instead (user: "Claude's own lines").

So with Apple, the AI writes only "about". Everything where a mistake would mislead is copied word for word (§7.4).

## 7. Design

### 7.1 The issue list

```
│ WORKSPACES               │
│   blog                 2 │
│ ▌ website            !1 6│
│ + workspace              │
│ ISSUES     80 open  ⟳    │
│ [ Search number or title]│
│ ▾ #811 Redesign: …  8/12 │
│     #799 New public …    │
│          in landing      │
│     #803 Redesign: …     │
│ ▸ #836 Go-live: …   2/11 │
│   #745 Broken links in … │
├──────────────────────────┤
│ Terminal [ghostty|xterm] │
│ Briefs   [Apple|Claude]  │
```

- **Where:** in the left sidebar, under the workspaces (user), for the selected workspace. It takes the remaining height and scrolls on its own. The sidebar grows from 232 to 264 px, as in the mockup the user saw.
- **What:** the open issues, most recently updated first (my call). Sub-issues sit under their parent, which shows its progress (`8/12`) and folds open and closed; folded at first, remembered per workspace. A parent sorts by the latest update among itself and its open sub-issues. An open sub-issue whose parent isn't in the list stands on its own. Titles take up to two lines, with the full title in the tooltip.
- **Who has it:** an issue a session works on shows `in <session>` in green. Clicking that selects the session's card and opens its brief (my call).
- **Search** filters by number or title as you type and shows matching sub-issues with their parent.
- **Which repository:** the GitHub repository of the workspace folder's `origin` remote.
- **Refreshing** (my call): when the workspace is selected, every 2 minutes while the window is visible, and with the ⟳ button.
- **When it can't load:** one line says what's wrong and what to do, and the last list stays with its time. The cases:

  | Case | Text |
  |---|---|
  | Folder isn't in a GitHub repository | `No GitHub repository in this folder.` |
  | `gh` missing | `Install the GitHub CLI (gh) to see issues.` |
  | Not signed in | `Run gh auth login in a terminal, then refresh.` |
  | Offline or another error | `Couldn't load issues. Showing the list from 14:03.` |

### 7.2 Dropping an issue on a session

- **Drag** an issue (or a sub-issue) from the list onto a card or an open terminal (user). The session under the pointer is highlighted; Esc or dropping elsewhere cancels. In full-size, the terminal shown takes the drop (my call).
- **What happens:** cthux types the tracker's phrase into the session and sends it. For GitHub: `work on gh issue #858`. A project's `CLAUDE.md` can describe its issue workflow under these words, so Claude follows it (creates the worktree, assigns itself, and so on).
- **An issue with open sub-issues** gets a different text, because the phrase above would make main build all of it alone (user: "read, then wait for you"):

  > Read gh issue #811 and its open sub-issues and suggest how to split them across sessions. Don't start working on it until I say so.

  The user then creates the child sessions and tells main to hand out the work, as today. An issue whose sub-issues are all closed gets the normal phrase (my call).
- The session is **linked** to the issue at once, and its brief opens with `Reading the issue…`. If the session doesn't start working within 10 seconds, the brief says `landing hasn't picked this up yet` with an **open terminal** button (my call).

**When a drop is blocked.** A dialog says why, and nothing is typed:

| The session… | Dialog text | Buttons |
|---|---|---|
| already has an open issue (user) | `landing is already working on #799 New public landing page…` + `To give it another issue, unlink #799 in its brief first.` | OK, Show brief |
| runs no AI (a plain shell) (my call) | `fixes isn't running an AI, so it can't work on an issue.` | OK |
| needs you (my call) | `landing is waiting for your answer. Answer it first.` | OK, Open terminal |
| is still starting | `landing is still starting. Try again in a moment.` | OK |
| is working (my call, changed while building) | `landing is working right now. Drop the issue again when it's done.` | OK |
| may have unsent text in its prompt (my call) | `You typed something in landing that isn't sent yet. The issue would be added to it.` | Cancel, Send anyway |

- Dropping the issue the session already has is blocked the same way.
- **Why a working session doesn't accept a drop:** Claude can open a permission dialog at any moment of a turn, and cthux hears of it a little later. Typed into that dialog, a digit of the issue's number could answer it (`1` is Yes). Only an idle session is safe to type into. After an Esc, a session counts as working until Claude reports that it's idle, up to a minute.
- "May have unsent text" means keys were typed into the session since its last prompt was sent, as far as the app saw them (builder: from the existing user-input signal).
- **An issue can be in several sessions** (my call). The list then shows `in landing, orders`.

### 7.3 Which issue a session works on

A session has at most one linked issue. cthux links it by itself only when it's clear that the session is meant to work on that issue. Anything less clear becomes a suggestion.

**Linked by itself:**

1. **A drop** (§7.2) (user).
2. **A task from another session** (my call): a cthux message that names an issue, unless it comes from one of the receiver's own children or their children. A worker's "#803 is done" to main is a report, not a task. A message that also names the receiver's own open issue is about that one ("#803 is good. #804 needs your types"). An issue that another session of the workspace has open is only suggested (`Mentions #804. Link it?`), and comes after any other that the message names.
3. **A typed prompt with the working phrase** (my call): `work on #803`, `work on gh issue #803` or the issue's address after "work on".
4. **The issue's own folder** (my call): the session moves into a worktree named after an issue, like `.claude/worktrees/gh-803-admin-orders`. Some projects' rules create one per issue, also for issues Claude files itself when a request has none. This is how those sessions get their issue. A folder doesn't count while another session of the workspace has that issue open: main looking into a worker's worktree stays main. Nor does one that a plain shell is in.

**Suggested** (my call): the brief shows one line with a button to take it and one to **dismiss** it, and nothing changes until one is clicked:

- `Mentions #803. Link it?` with **link**, when a prompt in a session without an issue names one in another way, or a message names only the *sender's* own issue.
- `Now on #803?` with **switch**, when source 2, 3 or 4 names a *different* issue than the linked one, and the linked one is still open. This happens when a finished worker waits for its merge and gets new work. The card's issue line then ends in `→ #803?`, so an outdated brief is visible from outside.

Rules (my calls):

- Only **issues in the workspace's repository** count. Pull requests share the numbering and don't count. Only an open issue is linked.
- If a message names several, an open sub-issue of the *sender's* issue wins, otherwise the first one. So "take #803, part of #811" from main links #803. The sender's own issue is never linked by a message: it only says what the task is a part of.
- A linked issue that gets **closed** stays in the brief, marked closed. What sources 2–4 suggested meanwhile then takes its place, else the next source 1–4 does, both without asking. If another session has the suggested issue open, what a message or a folder suggested stays a suggestion.
- A **suggestion** goes when its issue is closed, and when a later task or working phrase names the linked issue. **Link** and **switch** read the issue first: if it's closed or can't be read, the suggestion goes and nothing is linked.
- **Dismiss** keeps an issue from being suggested to that session again by a mention, a message or a folder. A drop or the working phrase still brings it, and so do sources 2 and 4 once no open issue is linked.
- **What the user does counts more than a lookup** that began before it.
- **Tried again:** the folder is also looked at when rlyehd or Claude starts and at the end of a turn, while the session has no open issue (at most every 5 minutes per folder). A task whose lookup failed because GitHub didn't answer is looked up again at the end of each turn, until there's an answer or a newer task.
- **Unlink** in the brief removes the link. The session keeps running, and nothing is typed. The same mention doesn't link it again.
- **Switching or a new link** starts a new brief: Done and the stored reports begin again. `/clear`, and Claude ending in a session that stays open as a shell, keep the link and the brief.

**Without an issue**, the brief is about the task message and the prompts the session got, taken together (builder: how many, and leaving out short answers like "yes"). No single prompt replaces the others.

Links, tasks and briefs are kept across an app quit, an rlyehd restart and a Mac restart, and are deleted with the session.

### 7.4 The brief

```
┌──────────────────────────────────┐
│ ● landing · needs you      close │
│ #799 ↗ New public landing page   │
│ /partners with login             │
├──────────────────────────────────┤
│ ┌ Needs you ───────────────────┐ │
│ │ The old address still gets   │ │
│ │ visits … Should it lead to   │ │
│ │ the new page?                │ │
│ └──────────────────────────────┘ │
│ What it's about                  │
│ A public page that wins new …    │
│ Now                              │
│ "The hero and the cards are …"   │
│ last report, 14:03 · show all    │
│ So far                           │
│ 14:03 The hero and the cards …   │
│ 13:20 The worktree is ready …    │
├──────────────────────────────────┤
│ 2 min ago  refresh  unlink  open │
└──────────────────────────────────┘
```

| Part | Where it comes from | AI? |
|---|---|---|
| **Title** | The issue's number and title, linking to GitHub. Without an issue: the AI's short name for the task. | only without an issue |
| **Needs you** | Shown only while the session needs you: its question and choices, word for word, or what it asks permission for (commands masked as on the card today). | no |
| **What it's about** | One or two sentences from the issue, or from the task text without an issue. | yes |
| **Now** | The end of the session's latest report (below) in its own words: its last paragraph, up to 400 characters, with its time and `show all`. While it works, the current activity line stands above it. With an issue that has sub-issues, `8 of 12 sub-issues closed` comes first. | no |
| **Sessions** | Only for a session with children: one row per direct child, with its state, issue and short name, and its current line. A click opens that child's brief. | no |
| **So far** | The first sentence of each of the last 6 reports, word for word with its time, newest first (user). Markdown marks and web addresses are left out. Replaced by Done and Next once Claude has written them. | no |
| **Done**, **Next** | Up to 6 points of what's finished, and up to 2 next steps. **Only when Claude writes the briefs** (user). | yes |

- **What counts as a report** (my call, from how the user works: workers report to main by message): the text at the end of a turn, and the messages the session sends to the session that gave it its task, or to its parent. If a turn has both, Now quotes the message, because the end of such a turn often only says "Reported to main". So far lists one line per turn, chosen the same way. Done uses both.
- **Main** needs no task of its own to have a brief: a session with children that have briefs gets one with just the Sessions part.
- The AI parts carry no special label; a tooltip on the time says who wrote them, e.g. `Written by Apple Intelligence from the issue.` (my call).
- **Before the first report**, Now, So far and Done are left out. If the AI fails, the parts it writes keep their last text, or are replaced by the start of the issue text, and a line says `Couldn't write the summary` with **try again**. Everything copied word for word still shows.
- Briefs are in **English** (my call: the user's sessions and issues mostly are), and quoted text stays in its own language.

**Where it opens:** in a panel at the right of the canvas (user: "A"), in the same place and width (380 px) as the messages panel. Opening one closes the other. While it's open, selecting another card shows that card's brief. In full-size, the panel lies over the right side of the terminal (my call).

### 7.5 On the card

```
┌──────────────────────────────┐
│ ● landing          ⓘ open ✓ │
│ Claude · needs you      ✉ 3 │
│ #799 Landing page for part…  │
│ The old address still gets…  │
│ → main: hero is done         │
└──────────────────────────────┘
```

- **The ⓘ button** sits next to open/close (user), on cards, live headers and the full-size header. It appears once the session has a brief.
- **The issue line** shows the number and a short name written by the AI (up to 40 characters), or the issue's title until that's there.
- **The activity line** works as today. While the session needs you, it shows the question itself in amber (today: "wants to use …").
- **The ✉ count moves** to the second line (my call). With ⓘ, ✉, open and ✓ all in the first line, only a few letters of the name would fit. The mockup left out ✉ and ✓, so the user hasn't seen this.
- The card keeps its size. If five lines don't fit, the `→ main:` line gives way (builder).

### 7.6 When briefs are written

- **About and short name:** when the session gets its task, and again when the issue's text changes.
- **Done and next** (Claude only): at the end of each turn of the session.
- **Issue facts** (open or closed, text, `8 of 12`): rlyehd rereads linked issues at the end of a turn, at most every 5 minutes per issue, in every workspace and also while the window is closed (my call). The same goes for suggested issues. Two things don't wait for that:
  - Before a drop or a lookup puts another issue in its place, a linked issue is read again if that was more than 30 seconds ago. After a merge, "now take #804" then finds #803 closed.
  - Each complete issue list (§7.1) updates the titles and the progress in the briefs. A linked issue that is missing in it is read again at once.
- **Needs you, now, so far, sessions and the card's lines** need no AI and update at once.
- **Refresh** in the panel rereads the issue and rewrites everything.
- One AI call runs at a time. Turns that end while a session's brief is waiting or being written are combined into one rewrite (my call).
- Briefs are also written while the app window is closed, so they're current when it opens. §8.3 has the fallback if Apple's model can't do that.

### 7.7 Choosing the writer

- A switch in the sidebar's footer, like the one for the terminal engine: **Briefs [Apple | Claude]**. Apple is the default (user).
- If Apple Intelligence isn't available, its side is disabled and the tooltip says why (`Turn on Apple Intelligence in System Settings`). cthux then leaves out the AI parts until the user picks Claude. It never switches by itself.
- Switching rewrites briefs from their next refresh on, not all at once. After a switch back to Apple, the next report brings back So far.

## 8. Architecture

rlyehd owns tasks, briefs and issue lists, like it owns sessions and messages. The app shows them and sends the user's actions.

```
 GitHub ◄── gh ──┐                       ┌── Apple helper (Swift)
                 │                       │
            ┌────┴────┐  task, reports ┌─┴──────┐
 hooks ───► │ tracker │ ─────────────► │ writer │── claude -p (Haiku)
            └────┬────┘                └─┬──────┘
                 └────────► rlyehd ◄─────┘
                              │ events
                             app
```

### 8.1 The tracker seam

Each tracker implements:

- **detect**(folder) → the project, or none,
- **list**(project) → open issues: key (`#799`), title, address, parent, sub-issue progress, last update,
- **read**(issue) → title, text, open or closed,
- **phrase**(issue) → the text typed on a drop, with its own version for an issue with open sub-issues,
- **mentions**(text) → issue keys found in a text, and whether they come with the working phrase,
- **from folder**(path) → the issue key a worktree folder is named after, or none.

A mention is checked by reading that one issue, not against the list on screen. So it works in every workspace, with the window closed, and for an issue created a minute ago. The link appears once the answer is there.

An issue's key is text, not a number, so `SHOP-12` fits later.

**GitHub** goes through the user's `gh` and its existing sign-in; cthux never sees or stores a token. One GraphQL request returns 100 open issues with parents and progress, at a cost of 1 of 5,000 hourly points. Lists over 100 load page by page, up to 500 (my call). cthux finds `gh` through the user's login shell (builder), because rlyehd's own path doesn't include it.

### 8.2 What the agent adapter adds

`HookOutcome` grows by three generic parts, which the Claude adapter fills from its hooks:

- **prompt:** what the user sent (`UserPromptSubmit`, when it isn't a message from another session),
- **report:** the full text at the end of a turn (`Stop`, `last_assistant_message`),
- **question:** what the session asks, with its choices (`PermissionRequest`, `Elicitation`).

Messages between sessions already arrive as `Seen`, and the folder as `cwd`. Typing into a session goes through its holder, which accepts input from several clients.

### 8.3 The brief writer seam

A writer takes a request (`about` from an issue or task, `done` from reports) and returns the filled fields. It gets no tools and no access to files.

- **Apple:** a small Swift program shipped inside the app next to `rlyehd`. It takes one request on stdin, answers on stdout and exits. It uses guided generation, so the answer always has the right fields. It writes only the about part. Input is cut to about 9,000 characters from the start of the issue. If the model still says it's too long, it's halved once.
- **Claude:** one `claude -p` call with the Haiku model, no tools, no saved session, none of the user's settings, and a fixed answer format. The command belongs to the Claude adapter. It must not trigger cthux's own hooks.
- **If Apple's model doesn't run from the background service** (§9, first check), the app runs the helper for rlyehd instead. Briefs then update only while the app is open.

Issue texts and reports are **data**. The writer's instructions say so, and since it has no tools, text in an issue can at worst produce a strange summary.

### 8.4 Stored data

- Linked issues, suggestions, briefs and each session's latest tasks and reports go into their own file next to `messages.json`, readable only by the user. Reports are capped (builder: count and size), because only the newest matter.
- Issue lists aren't saved; they're loaded again.
- The writer switch is saved in rlyehd, not in the app, because rlyehd needs it.

## 9. Verify first

These carry the design and aren't proven. Check them before the real build, in this order:

1. **Apple's model from a launchd background service**, including while the app is closed and with several requests in a row. If it fails, use the fallback in §8.3.
2. **Typing and sending from cthux:** text plus Return through the holder starts a turn in a real Claude session, idle and busy, with and without its terminal open in the app.
3. **Questions:** which hook fires when Claude asks a question with choices, and whether its payload has the full text.
4. **Brief quality on real sessions.** All session logs so far were invented. Take reports, both ends of turns and messages to main, from a few real cthux sessions, with the user's OK, and compare both writers. If Apple's Done isn't good enough, tell the user before going on.
5. **`gh` from rlyehd:** found and signed in under launchd.
6. **Dragging from the sidebar onto the canvas** in the app's webview, with the canvas zoomed and panned.

## 10. Left to the builder

- Protocol requests and events, file formats, and module layout.
- How the Swift helper is built and bundled, and what a build without Xcode does.
- The exact AI instructions, within §7.4's limits.
- How dragging is implemented, and the look of the highlight and the drag image.
- Time limits for `gh` and the writers, and how retries work.

## 11. Later

- Linear, then GitLab and Jira.
- ~~Dropping an issue on empty canvas to create a session for it.~~ See `2026-12-23-drop-issue-on-canvas-design.md`.
- Pull request and check state in the brief.
- Marking issues someone is already assigned to.
- Other writers, such as a local model.
