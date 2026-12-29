# Messages and `claude` typed by hand: checklist

For the user, in the real app. How messages show, their history and the report line are in the handbook, with tests: [Messages between sessions](../handbook/05-messages.md). This is what is left.

| # | Check | What to do |
|---|---|---|
| 1 | Real messages | Ask a real Claude session to message its child. The line's ✉ counts it, and the message is marked "read" once the child has it. Try it with a busy child, too (#4). |
| 2 | Typing `claude` in a shell session | Start a new **shell** session and type `claude`. The card switches to "Claude". When Claude is up it goes to idle, and another session can message it by the shell session's name. `/exit` brings you back to the shell: the card says "Shell · idle" again, with Claude's last line gone. |
| 3 | Your shell still feels the same | In a new session, check that your prompt, aliases and `PATH` are as before, and that there's no delay at the prompt. `echo $ZDOTDIR` prints what it printed before (empty, or your own). |
| 4 | Shell states and folder | In a shell session, run `sleep 5`: the card shows working, then idle. `cd` somewhere, then drag a child out of that card: the dialog's folder is where you `cd`-ed to. |
| 5 | `claude` that isn't a session | In a shell session, `claude -p "hi"` or `claude mcp list` run as usual, and the card stays "Shell". |
| 6 | Your `claude` alias | If you have a `claude` alias or function, the Claude sessions cthux starts use it, and they are still named and tracked. |
| 7 | Needs you only clears on an answer | When a session asks for a permission, arrow keys in its menu keep "needs you". Enter, Esc or a digit clears it. |
| 8 | Activity lines | File names like `task-8-report-2026-12-17.md` show instead of `…`. Keys and tokens are hidden. |

## Known gaps

- **bash and fish sessions** get none of the shell integration. Only zsh does.
- **A one-word lowercase prompt** like `claude hello` looks like a subcommand, so it runs untracked. Add a second word: `claude "hello there"`.
- **Typing `claude` goes untracked** when your `.zshrc` defines a `claude` alias or function that runs it by absolute path.
- **These remove the shell integration from a session, so typing `claude` isn't tracked there:**
  - `exec zsh` (the card also stays "working");
  - a `.zshrc` that sets `precmd_functions=(…)` outright.
- **Tools that add their own prompt hook later** (mise, direnv, nvm) can put another `claude` ahead of cthux's.
- **Messages to sessions outside cthux** (cmux, say) don't show on the sender's side.
- **A message to a busy session** may never show "read". This depends on how Claude delivers it mid-turn, and it isn't verified yet (#4).
- **Names are shared with cmux:** cthux only checks its own sessions for a name that's taken.
