# cthux: tell terminals from Claude in the session list — Design

**Date:** 2026-12-25 · **Status:** approved by the user in the chat, 2026-12-25 · **Issue:** #176

## Intent

In the left menu, a plain terminal and a Claude session look the same (user). A row must say which it is, also after that changes (user).

**Non-goals:** the canvas and full-size, which already say "Claude" or "Shell"; how the service notices the change (#6: only zsh; #8: a late report).

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **`>_` before the name of terminals only** (user) | Quiet: most rows are Claude and stay as they are. |
| 2 | A mark on both | More explicit, but clutter next to the eye and ◆. |
| 3 | Words, "Claude · working" | Clearest, but takes room from names that are already cut. |

## Design

- A row shows `>_` between the eye (and ◆) and the name while a shell runs in the session. It goes by `runningAgent`, not by `agent`: it goes away when Claude is started by hand, and comes back when Claude ends.
- The tooltip's second line says "Shell" or "Claude", the words the cards use (`AGENT_WORDS`). Screen readers read it as the row's description; the row's name stays "name state".
- Dim text colour, and dimmed further with a done row.
- UI only: nothing changes in the service or the protocol.
- The handbook's chapter 02 explains the mark; its pictures with a shell in the left menu are retaken after #149, #150 and #151 are merged.
