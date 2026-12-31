# Working with an orchestrator

When several sessions work on one project, one of them can keep an eye on the others: an orchestrator. In this chapter you make one, choose who decides, answer questions, try finished work, and see which sessions would get in each other's way. <!-- no claim -->

## Make an orchestrator

1. Press ⌘T, enter a name and leave **Claude** chosen. A **Shell** can't be an orchestrator. <!-- claim: orchestrator.only-claude -->
2. Tick **Orchestrator**. <!-- no claim -->
3. If you like, change the **Instructions**. They say how it is to work with its sessions. **Reset** brings back the ones from cthux. <!-- claim: orchestrator.instructions, orchestrator.reset -->
4. Click **Create**. The card of an orchestrator has the badge **◆ ORCHESTRATOR**. <!-- claim: orchestrator.new -->

![The dialog New session, with the name lead, Orchestrator ticked and the instructions below it](images/new-orchestrator.png)

To make a session that already runs an orchestrator, click **◇** on its card, then **Make orchestrator**. <!-- claim: orchestrator.make -->

An orchestrator leads the sessions below it. Their cards show its name with an arrow, such as **↑ lead**. <!-- claim: orchestrator.led-by -->

![The orchestrator lead with its badge, and below it the session fix-login, which shows ↑ lead](images/orchestrator.png)

Drag an issue from the list onto an orchestrator to give it one more session. The new one appears below it and starts on the issue, even while the orchestrator is busy. <!-- claim: orchestrator.issue-drop --> It is told to report to the orchestrator first. <!-- claim: orchestrator.issue-report -->

If the issue has open sub-issues, you can [start several of them at once](06-issues.md#start-several-sub-issues-at-once). <!-- no claim -->

If one of its sessions already works on that issue, cthux says so. **Show that session** takes you there, **New child anyway** starts another one. <!-- claim: orchestrator.issue-taken -->

## Choose who decides

The box **Answers its sessions' questions** says who decides for the sessions below: <!-- no claim -->

- **Off**, as it is at first: cthux tells them to ask you, each in its own terminal. The orchestrator only coordinates. <!-- claim: orchestrator.you-decide -->
- **On**: cthux tells them to ask the orchestrator about the design, the branch, commits, pushes and pull requests. <!-- claim: orchestrator.decides -->

Even then they are told that merging and installing aren't theirs to do, and that Claude Code's permission prompts still go to you. <!-- claim: orchestrator.stays-yours -->

In its auto mode, Claude Code can block an orchestrator's answers. <!-- untested: only a real Claude Code can show it --> When you tick the box, cthux shows a sentence that you can type once into the orchestrator's terminal. **Copy** copies it. <!-- claim: orchestrator.auto-mode -->

## Change or stop it

Click **◆** on the card to change the box or the instructions, then **Save**. <!-- claim: orchestrator.edit -->

A Claude that is running has already been told something else. Its card then says what a restart would change, such as **Restart to let lead decide** on a session below. <!-- claim: orchestrator.restart-line -->

**Stop being orchestrator**, in the same dialog, ends it. The dialog names the sessions that it can still decide for until they restart. <!-- claim: orchestrator.stop, orchestrator.still-decides -->

## Answer questions

cthux tells an orchestrator and the sessions below it to register each question for you. <!-- claim: questions.told --> So two questions from one session are two rows under **Waiting for you**. <!-- claim: questions.separate -->

![Waiting for you: fix-login asks a question of its own, and lead asks one about it](images/registered-questions.png)

- A question marked **still writing** doesn't count yet: Claude is still working on the answer that explains it. <!-- claim: questions.writing -->
- An orchestrator can ask about a session below it. The question stands under that session, with **asked by lead**. <!-- claim: questions.passed-on -->

Click a question to open the panel of the session it is about. You stay where you are. <!-- claim: questions.panel -->

![The panel of fix-login: what Claude wrote, and below it two questions, each with a field for the answer](images/question-panel.png)

1. Read what Claude wrote when it asked. <!-- claim: questions.context --> Lists, tables, code and bold text look as Claude meant them. <!-- claim: questions.formatted --> Click a web address, or a number like **#12**, to open it in your browser. <!-- claim: questions.links --> The number is that of an issue or a pull request in the repository the session works in, on GitHub or GitLab. A merge request is **!12**. <!-- claim: questions.numbers, questions.merge-requests -->
2. Write your answer below a question. You can answer one and leave the others for later. <!-- claim: questions.some -->
3. Click **Send**, or press ⌘↩. <!-- claim: questions.send -->

cthux types your answers into the terminal of the session that asked, and those questions leave the list. <!-- claim: questions.typed --> An answer to **lead** goes to **lead**, also from the panel of **fix-login**. <!-- claim: questions.answers-asker -->

The panel stays open. When Claude asks again, the next question appears in it. <!-- claim: questions.stays-open -->

If you have typed something in the terminal without sending it, cthux types nothing, and the panel says why. <!-- claim: questions.unsent --> What you wrote stays, also when you close the panel. <!-- claim: questions.draft -->

**terminal**, at the top of the panel, takes you to the session's terminal. <!-- claim: questions.terminal --> There, a bar shows the open questions with their numbers. Click one to open the panel again. <!-- claim: questions.bar -->

![The open terminal of fix-login, with two numbered questions above it](images/question-bar.png)

You can still answer in the terminal. After your reply, the questions say **replied** while Claude works. Those it has closed go. The others wait for you again when it has finished. <!-- claim: questions.replied, questions.left-open -->

Click **✓** next to a question to take it off the list yourself. <!-- claim: questions.tick -->

Questions stay when you restart the session. They go when you type `/clear` in it. <!-- claim: questions.kept, questions.cleared -->

## Allow what Claude wants to do

When Claude Code needs your permission, the session's panel shows the whole command, or the change to a file, and what Claude wrote before it. <!-- claim: dialogs.permission, dialogs.said -->

![The panel of fix-login: Claude wants to use Bash, with the command, a field for a reason, and the buttons Deny and Allow](images/permission-panel.png)

- **Allow** lets Claude do it this once. If there is more than fits, scroll to its end first. <!-- claim: dialogs.allow, dialogs.read-first -->
- **Deny** says no. Write your reason under **Why not?** before, and Claude reads it. <!-- claim: dialogs.deny -->

Claude Code can also let you choose. Pick an answer for each question, or write your own under **Something else**, then click **Send**. <!-- claim: dialogs.choose, dialogs.own-words -->

![The panel of fix-login: Claude asks for a colour, with two choices and a field for something else](images/choice-panel.png)

When several of them wait, they stand below each other. After you answer one, the buttons of the others do nothing for half a second, so that a second click doesn't allow what you haven't read. <!-- claim: dialogs.several -->

You can still answer in the terminal. The dialog then leaves the panel. <!-- claim: dialogs.terminal-first --> **Answer in the terminal** takes you there. <!-- claim: dialogs.terminal -->

An agent that Claude runs in the background shows its dialog only in the panel. When you quit cthux, it moves to the terminal after a few seconds. <!-- claim: dialogs.background, dialogs.app-closed -->

Some things you can only answer in the terminal: <!-- no claim -->

- a plan that Claude wants you to approve <!-- claim: dialogs.plan -->
- a command or a change that is too long to show in full <!-- claim: dialogs.too-long -->
- Claude Code's question whether you trust a folder, and forms of MCP servers <!-- untested: only a real Claude Code asks them -->

## Try finished work

A session can also register work that is ready for you to try. Its row under **Waiting for you** starts with **Ready to try:**. Click it: the work is in the session's panel, too. <!-- claim: signoff.row -->

![The panel of fix-login with finished work: three steps to try, the first one ticked](images/signoff-panel.png)

1. Go through the steps and tick what you have tried. You can close the panel in between: your ticks and your remark stay. <!-- claim: signoff.steps -->
2. Click a web address in a step to open it in your browser. <!-- claim: signoff.link -->
3. If all is well, click **Approve**. Otherwise write what isn't right and click **Send back**, or press ⌘↩. <!-- claim: signoff.approve, signoff.send-back -->

cthux types your verdict into the session's terminal, and the work leaves the list. <!-- claim: signoff.typed -->

If you have typed something there without sending it, cthux types nothing, and the panel says why. <!-- claim: signoff.unsent -->

**Try it**, above the session's terminal, opens the panel, too. <!-- claim: signoff.bar --> **Dismiss** takes the work off the list without a verdict. <!-- claim: signoff.dismiss -->

## See who would conflict

Sessions often work on the same repository, each in a git worktree of its own. cthux keeps trying whether their changes would fit together. Changes that aren't committed count, too. <!-- claim: conflicts.uncommitted -->

If they wouldn't, a red line joins the two cards. It says in how many files, such as **⚡ 1 file**. Click that to see which ones. <!-- claim: conflicts.line, conflicts.files -->

![The sessions fix-login and write-docs, joined by a red line with ⚡ 1 file](images/conflict.png)

- Changes in different places of one file don't conflict, and there is no line. <!-- claim: conflicts.separate -->
- When the conflict is over, the line goes. <!-- claim: conflicts.gone -->
- If the other session is in another workspace, the card shows **⚡** and its name instead. Click it to go there. <!-- claim: conflicts.elsewhere -->

If a conflict lasts, cthux tells the orchestrator of the sessions once, so that it can decide who goes first. It types nothing into a terminal that you are using. <!-- claim: conflicts.told, conflicts.not-while-used -->

cthux only tries this out: your files and what git says about them stay as they are. <!-- claim: conflicts.untouched -->
