# Restarts, and ending sessions

This chapter says what comes back after a restart, how cthux updates itself, and how to end what you no longer need. <!-- no claim -->

## When cthux restarts

A small service in the background keeps track of your sessions. An update of cthux replaces it. Your sessions run on their own meanwhile, and the new service finds them again, with their output. <!-- claim: restart.service -->

## Update cthux

cthux looks for a new version each time it starts, and once a day while it runs. <!-- claim: update.start, update.daily -->

When there is one, a badge such as **Update 0.2.0** takes the place of your version at the bottom of the left menu, next to **Settings**. With the left menu hidden, it stands in the bottom-left corner of the window. <!-- claim: update.badge --> cthux doesn't ask by itself: it waits until you click the badge. <!-- claim: update.quiet -->

1. Click the badge. cthux asks **Update cthux to 0.2.0? You have 0.1.0.**, says that your sessions keep running, and shows under **What's new** what the new version brings. <!-- claim: update.ask -->
2. Click **Update**. The same dialog shows how far the download is, for example **Loading… 40%**, then **Installing…**, and cthux restarts without asking again. <!-- claim: update.install -->
3. cthux closes and opens again. Your sessions run on meanwhile, as with every restart of cthux. <!-- untested: only the Mac app can replace itself; try it before a release -->

![The question Update cthux to 0.2.0? You have 0.1.0. Below it that cthux closes and opens again and your sessions keep running, three points under What's new, and the buttons Later and Update](images/update-question.png)

**Later** or Esc closes the question. The badge stays, and you can click it whenever it suits you. <!-- claim: update.later -->

While the new version loads, **Cancel** stops the update, and nothing has changed. <!-- claim: update.cancel --> While it installs, there is no way to stop it. <!-- claim: update.installing -->

If you wrote something in the panel and didn't send it, it is lost with the update, and the question says so. <!-- claim: update.unsent -->

If your account may not change the Applications folder, macOS asks for an administrator's password. <!-- untested: only macOS asks for it; try it before a release -->

If the update fails, the dialog says why, for example **The download broke off.** Click **Try again**, or **Close** and go on with the version you have. <!-- claim: update.failed -->

## After a restart of the Mac

A restart of the Mac ends every program, also the ones in your sessions. Afterwards: <!-- no claim -->

- Each session has its name, its place on the canvas, its workspace, its parent and its done mark again. <!-- claim: restart.canvas -->
- A workspace that you arranged with **Arrange** is still arranged, with its cards where they were. <!-- claim: restart.arranged -->
- A shell starts in the folder it was in last. <!-- claim: restart.folder -->
- Its earlier output is there, and below it the line **restored after a restart**. <!-- claim: restart.output -->
- A command that was running in a shell isn't started again. <!-- claim: restart.commands -->
- Claude goes on with its conversation. <!-- claim: restart.claude -->
- If your shell is zsh, as it is on a Mac unless you changed it, a Claude that you started by hand in a shell goes on, too. When you leave it, you are back in the shell. <!-- claim: restart.claude-typed -->

The same happens when you log out and in again. <!-- claim: restart.logout -->

The service starts when you log in, so your sessions are on their way before you open cthux. <!-- untested: only macOS starts it at login; try it before a release --> For that, cthux must be allowed in System Settings, under **General** → **Login Items**. <!-- untested: only macOS has this switch; try it before a release -->

### If something is missing

If a shell's folder is gone, the shell starts in the workspace's folder, and a line in its terminal names the folder that is gone. <!-- claim: restart.folder-gone -->

If the folder of a Claude session is gone, a shell starts in the workspace's folder instead of Claude. Its terminal says **couldn't resume Claude**, and shows the command that continues the conversation. <!-- claim: restart.claude-folder-gone -->

If a session can't be started at all, a line at the top of the window says **Couldn't restore**, with its name and the reason. cthux keeps the session and tries again when it next starts. <!-- claim: restart.failed --> Click **dismiss** to hide the line. <!-- claim: restart.dismiss -->

## Restart a Claude session

Claude reads some things only when it starts, such as whether it is an orchestrator. If you change that while it runs, its card says so, for example **Restart to become orchestrator**. <!-- claim: restart.line -->

1. Click that line. cthux asks first, as commands that Claude runs in the background end. <!-- claim: restart.ask -->
2. Click **Restart**. Claude starts again in the same session and goes on with its conversation. The line is gone. <!-- claim: restart.in-place -->

![The question Restart lead? Its conversation goes on. Commands it runs in the background end. Below it the buttons Cancel and Restart](images/restart-session.png)

You can restart it only while it is idle. <!-- claim: restart.idle-only -->

If you typed something there and didn't send it, cthux warns you that the text is lost. <!-- claim: restart.unsent -->

## End a session

- In a shell, type `exit` and press ↩. The session's card and its row in the left menu go away. <!-- claim: end.exit -->
- When you leave Claude, for example with `/exit`, its session ends, too. <!-- claim: end.claude -->

If Claude ends with an error, the session stays. Its terminal says **you're in a shell now**, so you can see what happened. <!-- claim: end.claude-error -->

Sessions below the one that ended go on. They move up to its parent, or stand on their own if it had none. <!-- claim: end.children -->

A session that you ended doesn't come back after a restart. <!-- claim: end.stays-gone -->

## Remove a workspace

1. Click the workspace in the left menu, then **Remove…** next to its name. Home, the first workspace, has no such button: it always stays. <!-- claim: remove.button, remove.home -->
2. cthux says how many sessions this ends, and names those that need you or are working. **Cancel** or Esc leaves everything as it is. <!-- claim: remove.ask, remove.cancel -->
3. Click **Remove**. The workspace is gone, and all its sessions end. <!-- claim: remove.ends -->

![The question Remove Website? This ends 3 sessions. It names fix-login, which needs you, and write-docs, which is working](images/remove-workspace.png)

The workspace's folder and its files stay as they are. <!-- claim: remove.keeps -->

Neither the workspace nor its sessions come back after a restart of the Mac. <!-- claim: remove.stays-gone -->
