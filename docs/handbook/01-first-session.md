# Your first session

In this chapter you install cthux, make a workspace for a project, start a session in it and use its terminal. <!-- no claim -->

## Install cthux

cthux needs a Mac with Apple silicon and macOS 26 or later. <!-- untested: only macOS checks it; try it before a release -->

1. Download cthux from [cthux.app](https://cthux.app/). <!-- no claim -->
2. Open **cthux.dmg** and drag cthux to **Applications**. <!-- untested: only macOS can install an app; try it before a release -->
3. Open cthux from **Applications**, not from the window that you dragged it from. <!-- untested: only macOS can install an app; try it before a release -->

If you open cthux from somewhere else, it starts nothing and only says **Move cthux to Applications first**. Click **Quit cthux**, and go on with step 2. <!-- claim: install.move -->

![cthux says: Move cthux to Applications first. Below it is the button Quit cthux](images/move-first.png)

## Make a workspace

1. Click **+ workspace** in the left menu. cthux asks for a **Name** and a **Folder**. New sessions of the workspace start in that folder. <!-- claim: workspace.ask, workspace.folder -->
2. Click **Create**. cthux shows the new workspace. <!-- claim: workspace.create -->

![The dialog New workspace, with the name Website and the folder ~/website](images/new-workspace.png)

Each name can be used once. Otherwise cthux says **A workspace with that name exists.** <!-- claim: workspace.name-taken -->

## Start a session

1. Press ⌘T. The dialog **New session** opens, and you can type the name at once. <!-- claim: session.new-key -->
2. Choose **Claude** to start Claude Code in the session, or **Shell** for a plain terminal. Claude is chosen at first. <!-- claim: session.agent -->
3. Leave the folder as it is to start in the workspace's folder, or enter another one. <!-- claim: session.folder -->
4. Click **Create**. The session appears as a card on the canvas and in the left menu. <!-- claim: session.card -->

A double-click on an empty spot of the canvas opens the dialog, too. <!-- claim: session.new-canvas -->

![The dialog New session, with the name fix-login, Claude chosen and the folder ~/website](images/new-session.png)

If something is wrong, the dialog stays open and says what: <!-- claim: session.dialog-stays -->

- **That folder doesn't exist.** Enter one that does. <!-- claim: session.folder-missing -->
- **That name is taken.** Click **Use …** next to it to take the free name that cthux offers. <!-- claim: session.name-taken -->

If a new session or workspace takes longer than 15 seconds, **Cancel** becomes **Hide**. Hide closes the dialog, and cthux goes on in the background. <!-- claim: session.hide --> If it fails after that, cthux tells you why. <!-- claim: session.hide-failed -->

![A workspace with one session: its card in the middle of the canvas, and its row in the left menu](images/session-card.png)

## Use its terminal

Double-click the card, or click **open** on it. The card becomes a terminal, and you can type right away. <!-- claim: terminal.open -->

![The session build as an open terminal on the canvas, after the command echo Hello from cthux](images/session-terminal.png)

Click **close** to turn it back into a card. The session keeps running: whatever you started in it goes on. <!-- claim: terminal.close -->

## Leave cthux

Your sessions don't need cthux's window. They go on without it, and are there again when it is back. <!-- claim: app.keeps-running -->

So you can quit the app and open it again later. <!-- untested: only the Mac app can quit; try it before a release -->
