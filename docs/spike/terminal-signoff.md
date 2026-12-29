# The terminal: checklist

What only a person can try, before a release. The rest is in the handbook, `docs/handbook/04-terminal.md`, with a test for every claim.

| # | Check | What to do |
|---|---|---|
| 1 | Typing feel | Work in a Claude session for a while. Pay attention to latency, key repeat, and how the cursor follows. |
| 2 | Claude's screen | Start a Claude session. Look at the prompt box, tables, status line, diffs and spinners, in both engines: lines join up and down as well as sideways. A few symbols (`✻`, `⏺`, `⎿`) aren't in JetBrains Mono and come from another font. |
| 3 | The real clipboard | ⌘C in a terminal, then paste in another app, and the reverse. Take a screenshot to the clipboard and press ⌘V in Claude. |
| 4 | ⌥ on a German keyboard | ⌥L ⌥5 ⌥6 ⌥8 ⌥9 ⌥7 give `@ [ ] { } \|`; ⌥N then Space gives `~`; ⌥⇧7 gives `\`. |
| 5 | Dead keys and umlauts | `^` then `a` (â), `´` then `e` (é), `^` then Space (`^`), and `ü ö ä ß Ü`, in a shell and in Claude. Open cthux from Finder for this: at the shell prompt they must show as letters. |
| 6 | Esc in Claude | Esc stops a running turn; Esc twice on an empty prompt opens the rewind menu. |
| 7 | Trackpad | Scroll back in a shell and in Claude after a long answer. |
| 8 | Window edge | Drag it with Claude running: the terminal follows at once, and Claude redraws once. |
| 9 | Frame rate | **Settings**, **Stress test**, **Run both engines**, with the window in front. |

## Echo of the two engines

Measured on 2026-12-16 with the stress view, six busy shells, 50 probes a run, three runs each. The time from a key's bytes to their echo in the page, without drawing:

| Engine | Median | p95 | Mean |
|---|---|---|---|
| ghostty-web | 0 to 1 ms | 1 ms | 0.5 to 0.8 ms |
| xterm.js | 1 ms | 2 to 3 ms | 1.0 to 1.4 ms |

The frame rate wasn't measured: the screen was locked.
