# Settings and shortcuts

In this chapter you change how cthux works, and find all its keyboard shortcuts in one table. <!-- no claim -->

## Open the settings

Click **Settings** at the bottom of the left menu, or press ⌘, (comma). <!-- claim: settings.open -->

![The dialog Settings with Children per row and Terminals per row at 3, Terminal at xterm.js, Briefs at Apple, Linear without a key, and Version 0.1.0 with the button Check for updates and the line cthux is up to date.](images/settings.png)

What you change applies at once, and cthux remembers it. <!-- claim: settings.at-once, settings.kept -->

Press Esc or click **Close** to leave. <!-- claim: settings.close --> If you were typing in a terminal, you can go on there. <!-- claim: settings.keyboard-back -->

## What you can set

- **Children per row**: how many of a session's children stand side by side in an arranged workspace, from 1 to 10, or **All**. Further ones start a new line. At first it is 3. <!-- claim: settings.per-row, settings.per-row-default -->
- **Terminals per row**: how many terminals stand side by side in the grid at most, from 1 to 6. At first it is 3. <!-- claim: settings.grid-per-row, settings.grid-per-row-default -->
- **Terminal**: the program part that draws your terminals, **ghostty** or **xterm.js**. At first it is xterm.js. Changing it reloads the window, and your sessions keep running. <!-- claim: settings.engine, settings.engine-default -->
- **Briefs**: who writes the briefs, **Apple** or **Claude**. <!-- claim: settings.writer --> The dialog says where each one works and what it costs. <!-- claim: settings.writer-cost --> If this Mac can't use Apple's, you can't choose it, and the dialog says why. <!-- claim: settings.writer-problem -->
- **Linear**: connects cthux to Linear, so that a workspace can show the issues of a Linear team. [How to set it up](06-issues.md#use-linear-instead-of-github). <!-- claim: settings.linear --> Click **Disconnect** to remove the key. <!-- claim: settings.linear-disconnect -->
- **Version**: the version of cthux that you have. It also stands at the bottom of the left menu, next to **Settings**; click it there to open this dialog. <!-- claim: settings.version-badge --> Click **Check for updates** to look for a newer one. <!-- claim: settings.version, settings.check --> A small wheel turns in the button while cthux looks. <!-- claim: settings.checking --> The line below then says what it found: **cthux is up to date.**, or for example **0.2.0 is available.**, or **Couldn't check:** and the reason. <!-- claim: settings.check-answer --> When there is a new version, the button is **Update…** and opens [the question](08-restarts.md#update-cthux). <!-- claim: settings.update -->

The font and the colours of the terminals aren't in this dialog. cthux takes them from Ghostty's settings file, `~/.config/ghostty/config`, when its window opens. <!-- claim: settings.terminal-look -->

**Stress test** opens a load check for the two terminal engines. You don't need it for daily work. <!-- claim: settings.stress-test -->

## Fold the left menu

Click **Sessions** or **Issues** in the left menu to fold that part, and click it again to unfold it. Your workspaces stay in view. cthux remembers what you have folded. <!-- claim: settings.folds, settings.folds-kept -->

## All keyboard shortcuts

| Key | What it does |
|---|---|
| ⌘T | Start a new session on the canvas <!-- claim: shortcuts.new-session --> |
| ⌘↩ | Show the selected session full-size, or go back to the canvas or the grid <!-- claim: shortcuts.full-size --> |
| ⌘0 | Show every session on the canvas <!-- claim: shortcuts.fit --> |
| ⌘1 to ⌘9 | Go to the first to ninth workspace <!-- claim: shortcuts.workspaces --> |
| ⌘J | Open the panel of the next session that waits for you <!-- claim: shortcuts.next-waiting --> |
| ⌘B | Hide the left menu, or show it again <!-- claim: shortcuts.left-menu --> |
| ⌘, | Open the settings <!-- claim: shortcuts.settings --> |
| ⌘C | In a terminal: copy the selected text <!-- claim: shortcuts.copy --> |
| ⌘V | In a terminal: paste <!-- claim: shortcuts.paste --> |
| ⌘← | In a terminal: go to the start of the line <!-- claim: shortcuts.line-start --> |
| ⌘→ | In a terminal: go to the end of the line <!-- claim: shortcuts.line-end --> |
| ⌥← | In a terminal: go one word to the left <!-- claim: shortcuts.word-left --> |
| ⌥→ | In a terminal: go one word to the right <!-- claim: shortcuts.word-right --> |
| ⌘⌫ | In a terminal: delete what you have typed on the line <!-- claim: shortcuts.delete-line --> |
| ⇧↩ | In a terminal: start a new line without sending <!-- claim: shortcuts.new-line --> |
| ⇧⇥ | In a terminal: goes to the program as Shift-Tab, which Claude Code uses to change its mode <!-- claim: shortcuts.back-tab --> |

The keys that move and delete work in the shell zsh and in programs that know the same keys. <!-- no claim -->

While a dialog is open, the shortcuts from ⌘T to ⌘, in the table do nothing. <!-- claim: shortcuts.dialog -->

In full-size, ⌘T goes back to the canvas and opens the dialog **New session** there. <!-- claim: shortcuts.new-from-full-size -->

In full-size you can also click a session of another workspace in the left menu. It is shown full-size, and you can type right away. <!-- claim: shortcuts.full-size-jump -->

### What the terminal gets

In a terminal, keys without ⌘ go to the program in it, such as Esc, ⌃C and ⌃V. <!-- claim: shortcuts.to-terminal --> Characters that you type with ⌥ arrive as such, for example @ on a German keyboard. <!-- claim: shortcuts.option-characters -->

⌘Q, ⌘H and ⌘M quit, hide and minimise cthux, as in other Mac apps. ⌘W closes the window, which quits cthux, too. <!-- untested: only the Mac app has the menu these keys belong to; try it before a release -->
