# Fit to view button (#88)

**Why:** ⌘0 shows every session on the canvas, but nothing on screen says so.

**What:** a "Fit to view" button next to Arrange, bottom left, under the legend. It does what ⌘0 does, and its tooltip names the shortcut: "Show every session on this canvas (⌘0)".

- Cards don't move. Open terminals count with their full size.
- Zoom stays between 20 % and 100 %: above that a terminal's text blurs, and a very large tree may still not fit.
- Pressing it leaves the keyboard in the terminal. An empty canvas has no button.
- Same look as Arrange, without a pressed state. #84's button can go third in the row.

**Approaches:** calling the `fit` that ⌘0 calls (picked: one behaviour, and it handles cards still sliding). React Flow's own controls bypass the slide and look out of place; an icon alone is harder to discover.

**Not here:** the fit ignores an open side panel, with ⌘0 too (own issue); #77.
