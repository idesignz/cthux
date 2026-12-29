# cthux: hiding the sidebar — Design

**Date:** 2026-12-23 · **Status:** approved by the user · **Issue:** #85

## Intent

The sidebar always takes 264 px, which the canvas and full-size terminals miss on a small screen. One click hides it, one brings it back, and nothing that needs the user goes unseen meanwhile.

**Non-goals:** resizing the sidebar; dragging an issue while it is hidden (show it first).

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **Hide it completely, a small button at the top left** | All the space; the button needs room in the full-size header and next to the warnings. |
| 2 | A narrow strip always stays | Simpler, but the issue asks for "completely". |
| 3 | The sidebar slides over the canvas on hover | Hard to discover, and it covers terminals. |

## Design

- **Buttons:** one in the sidebar's header hides it; one at the top left of the main area brings it back. ⌘B does both, also from inside a terminal, but not from inside a dialog.
- **Needs you:** the button shows how many sessions need you in all workspaces, and nothing at 0.
- **Problems:** the sidebar's status (such as "Can't reach the session service…") and its details show in the strip at the top, with the warnings. It can't be dismissed. The button stays clickable beside it.
- **Issue list problems** stay in the sidebar: they matter only when using the list.
- **Full-size:** the header line and the warnings move right, so that the button covers nothing. The terminal gets the extra columns.
- **Canvas:** its pan and zoom stay as they are; the new room is on the right.
- **Keyboard:** a terminal in use keeps the focus. The hidden sidebar stays mounted (search and loaded issues survive) as `display: none`, so nothing in it takes the focus or is reached with Tab. If the focus was in it, or on the button, it goes to the other button.
- **Remembered** in `localStorage["cthux.sidebar"]`, `"hidden"` or absent, like the legend. No animation, so terminals resize once.
