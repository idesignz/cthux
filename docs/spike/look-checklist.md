# The Cthulhu look: checklist

For the user, in the real app. Design: `docs/superpowers/specs/2026-12-24-cthulhu-look-design.md`.

| # | What | How | Expected |
|---|---|---|---|
| 6 | Smoothness | With ten or more sessions and four or five live terminals: arrange, open and close terminals, drag cards, change **Children per row**, also with the message panel open. | Cards slide smoothly. No terminal flickers or loses text. |
| 10 | Icon | Look at the Dock and Finder. | A `>` with a tentacle. macOS may show the old icon until the Dock restarts. |

## Known limits

- **Hand-placed workspaces:** a child above or beside its parent gets a line that loops into its top and can pass behind cards.
- **Many children:** with ten or more, the lines merge into one thick base under the parent.

## What I checked

- **Tests:** the UI tests and build, every Rust test, and the Swift type-check, which are the parts of `scripts/check.sh`.
- **Screenshots in Chrome** of the real UI with a fake backend: 4 and 10 children arranged, a live terminal in a parent row in both engines, and a hand-placed workspace with children above and beside the parent.
- **Icons:** every size is generated, and the `.icns` holds all ten images.

**Not checked:** the app in its own window (macOS WebKit instead of Chrome), smoothness, dragging, and the icon in the Dock. Your cthux is running, so I didn't start another one.
