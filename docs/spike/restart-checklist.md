# Checklist: a restart of the Mac

What only a person can try, with the installed cthux. What comes back, and what cthux says when something is missing, is in the handbook, chapter 8, with its tests.

| # | Check | What to do |
|---|---|---|
| A | A real restart | Open a few sessions: a shell where you `cd` somewhere, a Claude session, a `claude` typed by hand in another shell, a child of one of them, and one marked done. Restart the Mac. After login, **don't open the app yet**: wait a few seconds. Then open it. Every session is back, with its output, and both Claudes show the earlier turns of their conversation. |
| B | Logout and login | Log out and back in, without a restart. The sessions come back, too. |
| C | App quit, not Mac | Quit and reopen the app: nothing changes, and no line "restored after a restart" is added. |

## The launch agent

- On first start the app installs `~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist`. macOS shows a "Background Items Added" notice. **Leave cthux allowed** under System Settings → General → Login Items, or sessions won't come back after a restart.
- **To turn it off:** in System Settings → General → Login Items, switch cthux off under "Allow in the Background".
- **To keep it off for good:** run these three commands:
  - `touch ~/.local/state/cthux/no-launch-agent`
  - `launchctl bootout gui/$UID/org.idesignz.cthux.rlyehd`
  - `rm ~/Library/LaunchAgents/org.idesignz.cthux.rlyehd.plist`

  The marker file stops the app from installing the agent again. Plain `bootout` and `rm` alone get undone the next time the app starts.

## Things to know

- **The end grace:** a session, or a Claude in a shell, that you end less than 10 s before a restart may come back.
- **Saved output is a file on disk.** It lives in `~/.local/state/cthux/sessions/<id>/` (only you can read it) until the session ends. Anything printed in a terminal, secrets included, is on disk until then, and lands in Time Machine backups.
- **bash and fish sessions** don't resume a hand-typed Claude. A note in the session shows the command to run.
- **A disk that isn't mounted yet at login** counts as a gone folder. The session starts in the fallback folder, and doesn't move back when the disk appears.
