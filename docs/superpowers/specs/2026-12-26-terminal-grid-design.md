# cthux: all terminals of a workspace in a grid — Design

**Date:** 2026-12-26 · **Status:** approved by the user in the chat, 2026-12-26 · **Issue:** #184

## Intent

Get an overview of what is happening in a workspace (user): all its sessions as open terminals, some per row, with scrolling for the rest and nothing of the canvas visible (user).

**Goals:** the terminals can be read, and it shows which orchestrator leads whom.

**Non-goals:** sessions of other workspaces; sorting, filtering or resizing tiles; changes to the service or the protocol.

**It has failed if** opening the grid freezes the window, "needs you" is lost among the colours, or the canvas isn't as you left it afterwards.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **Real terminals at the tile's width** (user) | Readable, and you can type. Short lines at 3 per row; programs redraw when you enter and leave. |
| 2 | Canvas-size terminals, scaled down | No redraw, but text at about 40 % at 3 per row, and typing needs a zoom first. |
| 3 | Tiles with status and last line | Cheap, but the cards with **Fit to view** nearly do that. |

## Decided by the user

- All sessions of the workspace, not only child sessions.
- The button is next to **Fit to view**. At most 3 per row at first (fewer sessions share the whole width), can be changed in the settings.
- Coloured by orchestrator.

## Design (my calls, unless listed above)

- **In and out:** the button **Grid** replaces the canvas, as full-size does. In the grid, a bar at the top names the workspace and has **Back to canvas**. The canvas comes back with its view and its open terminals as they were. The grid isn't remembered over a restart of the app; changing the workspace leaves it.
- **Order:** as in the left menu (`sessionRows`): parents before their children, siblings oldest first. Tiles don't move when a state changes. Sessions marked ✓ stay in place, dimmed.
- **Tile:** a header with eye, name, orchestrator badge and state, and the bar for a question (`AskedBar`); the terminal below. All tiles have the same size: the width shared by the row, the height so that two rows fit in the window, but at least 280 px.
- **Setting:** **Terminals per row**, 1 to 6, 3 at first, kept in localStorage like **Children per row**, and separate from it.
- **Colour:** a stripe down the tile's left side. An orchestrator and the sessions whose nearest orchestrator it is (`orchestratorOf`) share one; an orchestrator below another has its own. No orchestrator: a neutral stripe. Six colours from blue to pink, given in the order of the left menu, then repeated. Green, amber and red keep their meaning, and the borders for "selected" and "needs you" stay as on the canvas. The badge and the tile's tooltip name the orchestrator, so colour is never the only sign.
- **Connecting:** a terminal connects when its tile comes near the visible part, one per frame (`InTurn`), and stays connected until you leave the grid. The canvas is unmounted, so each session still has one client.
- **Scrolling:** the focused terminal scrolls itself; over any other, the grid scrolls (the rule of `canvasWheel.ts`).
- **Working in it:** a click selects a tile and gives its terminal the keyboard. ⌘↩ shows it full-size, and again goes back to the grid at the same scroll position. The left menu and ⌘J scroll to a session's tile and select it. ⌘0 and ⌘T do nothing, as in full-size (#46).
- **Safety:** the selected tile counts as the terminal in use (`inUse`), so an orchestrator's notice is never typed into it.
- **Changes meanwhile:** a new session appears at its place in the order; an ended one goes away. An empty workspace says so.

## Handbook and tests

- Chapter 03 gets a section on the grid with a picture, chapter 09 the setting; each claim with its test.
- Unit tests: order, colours (nested, none, more than six), the saved setting, connecting only near the visible part, wheel, ⌘↩ there and back, `inUse`.
- Signoff build: try it with an orchestrator and at least seven sessions.

## Left to the builder

The exact colours, spacing, and how near is "near".
