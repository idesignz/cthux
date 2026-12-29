# Open terminals follow the size of the window (#175)

**Why:** an open terminal is always 720 × 460. In a big window most of the canvas stays empty while the text wraps early.

**Goal:** one open terminal fills most of the canvas, with the edges of its neighbours still visible.
**Not a goal:** resizing a terminal by hand; fitting several at a readable size side by side.

## Approaches

1. **Follow the window** (picked by the user). Best use of the room; with several open you pan or zoom out.
2. A bigger fixed size. Simpler, but still leaves a large screen empty and can be too big for a small window.

## Design

- An open terminal is 80 % of the canvas's width and 80 % of its height, in whole pixels, and never less than 720 × 460. All open terminals have the same size.
- "The canvas" is the area beside the sidebar. Hiding or showing the sidebar therefore changes the size.
- The size is measured once for the app, so the canvas and the small map in full-size agree, and is passed to `toFlow`, `roomFor` and so on in place of the constant `LIVE`, which stays as the minimum.
- While the window is being resized, terminals keep their size. They change once it has been still for 150 ms, so programs redraw once.
- After such a change, the terminal in use is panned into view if part of it would be outside. Otherwise the view stays as it is.

## Calls made here, not by the user

- A side panel (brief, messages) doesn't change the size: it comes and goes, and each time every program would redraw. It can cover the right part of a terminal, as it can today.
- The canvas's smallest zoom goes from 20 % to 10 %. With terminals this wide, five or more side by side wouldn't fit into view any more.

## Tests

- Unit: the size for a big, a small and a not yet measured canvas; layout with that size, tidy and free.
- Canvas: a resize changes open terminals once, after the pause; the terminal in use stays in view; the small map agrees.
- Handbook: a sentence in `03-canvas.md` with its claim and test, and new screenshots where an open terminal shows.
