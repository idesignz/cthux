# Canvas: checklist

The canvas and child sessions: `docs/handbook/03-canvas.md`, with tests. These need the real Claude or macOS itself.

| # | What | How | Expected |
|---|---|---|---|
| 1 | No false "needs you" | Put cthux in the background and let a Claude session start in a folder that Claude already trusts (for example with ⌘T just before you switch away). | No "needs you" notification. |
| 2 | Trust prompt in a new folder | Start a Claude session in a folder that Claude hasn't trusted yet. | While Claude asks, the card turns to "needs you" after about 5 seconds. |
| 3 | The folder picker | Click **Choose…** in the new-session dialog. | The macOS folder picker opens, in the folder from the field. |
