# Finding your sessions

With many sessions, two things matter: which one needs you, and how you get there. <!-- no claim -->

## See what each one does

Under **Sessions**, the left menu lists the sessions of all your workspaces. A session that was started from another one stands below it, one step to the right. <!-- claim: sessions.list -->

![The left menu with two workspaces; in Website, fix-login needs you and write-docs is working, both below lead. The canvas shows the same three sessions as cards](images/session-list.png)

**>_** in front of a name marks a shell. <!-- claim: sessions.shell --> Start Claude in it, and the mark goes away until Claude ends. <!-- claim: sessions.shell-changes -->

The words mean: <!-- no claim -->

- **working**: Claude is busy, or a command is running. <!-- claim: sessions.working -->
- **needs you**: Claude asks something and waits for your answer. <!-- claim: sessions.needs-you -->
- **idle**: Claude or the command has finished. <!-- claim: sessions.idle -->

The amber number next to a workspace says how many of its sessions need you. <!-- claim: sessions.badge -->

Click the arrow in front of a workspace to hide its sessions. The number stays, and cthux remembers what you have hidden. <!-- claim: sessions.fold, sessions.badge-folded -->

## See what each one is about

Next to the name of a session stands a title: what its [issue](06-issues.md) or its task is about. You see it in the left menu, above its terminal and under **Waiting for you**. <!-- claim: titles.automatic, titles.places --> Point at a title that is cut off to read all of it. <!-- claim: titles.hover -->

![The left menu with three sessions named for their issues, each with its title after the name; the second one has a title of the user's own](images/session-titles.png)

To write your own: <!-- no claim -->

1. Right-click the session in the left menu, its card, or the bar above its terminal, and choose **Rename…**. <!-- claim: titles.menu --> On the canvas you can also double-click the name above a terminal, or click **✎** next to it. <!-- claim: titles.double-click, titles.pencil -->
2. Type the title and press ↩. <!-- claim: titles.save --> Esc leaves it as it was. <!-- claim: titles.cancel -->

Delete all of the text to get the automatic title back. <!-- claim: titles.clear -->

Your title stays when cthux restarts. <!-- claim: titles.kept --> The name of the session stays, too: other sessions send their messages to it. <!-- claim: titles.name-stays -->

## Go to a session

Click a session in the left menu. Its terminal opens, and you can type right away. <!-- claim: sessions.jump -->

If it is in another workspace, cthux goes there first. <!-- claim: sessions.jump-workspace -->

## Answer what waits for you

**Waiting for you**, in the left menu, lists what your sessions ask, each question below the name of its session. <!-- claim: waiting.list -->

![Waiting for you, with one question from fix-login: Keep the old login page, or remove it?](images/waiting-for-you.png)

Click a question to open the session's panel. There you read what Claude wrote and send your answer, without going to its terminal. <!-- claim: waiting.opens-panel, waiting.answer --> [Working with an orchestrator](07-orchestrators.md) shows it in detail. <!-- no claim -->

When Claude Code itself asks, as for a permission or with choices, you answer that in the panel, too. <!-- claim: waiting.dialog -->

Click **needs you** on a card to open its panel, too. <!-- claim: waiting.mark -->

Click **Next**, or press ⌘J, to go from one panel to the next. <!-- claim: waiting.next -->

While you work in another app, cthux sends you a notification when a session needs you. <!-- claim: waiting.notice --> macOS shows it if you allow notifications for cthux. <!-- untested: only macOS can show it; try it before a release -->

## Give one session all the space

Press ⌘↩ to show the selected session full-size. Press it again to go back to the canvas. <!-- claim: fullsize.toggle -->

![The session fix-login full-size, with its terminal next to the left menu](images/full-size.png)

Click another session in the left menu to show that one full-size instead. <!-- claim: fullsize.jump -->

## Handy keys

| Key | What it does |
|---|---|
| ⌘1 to ⌘9 | Go to the first to ninth workspace <!-- claim: workspace.keys --> |
| ⌘B | Hide the left menu, or show it again <!-- claim: sidebar.hide --> |
