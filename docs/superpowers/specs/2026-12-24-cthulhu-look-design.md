# cthux: the Cthulhu look and cmux-like terminals — Design

**Date:** 2026-12-24 · **Status:** approved by the user, 2026-12-24
**Builds on:** `cthux-naming.md` (palette, tendrils, suckers) and `2026-12-23-tidy-layout-design.md` (§7, connectors).

**(user)** marks what the user decided or asked for. **(my call)** marks a default the user can still change. **(builder)** marks what is left to whoever builds it.

## 1. Intent

The app should feel "clean, with minor details Cthulhu themed" (user). Terminals should look like the user's cmux, and xterm.js should be the default because "it looks cleaner" (user).

**Failure even if it works:** decoration that makes text, status or the tree harder to read, or canvas movement that gets less smooth.

## 2. Approaches

The user chose from mockups on 2026-12-23.

| Canvas | Trade-off |
|---|---|
| A · Whisper: thin tapering curves, status dots | Cleanest, but barely themed |
| **B ✔ · Tendril** (user): tapered lines with small suckers, status as an eye | Clearly themed, and still quiet |
| C · Grasp: thick tentacles that also grip the terminals | Most themed, but busy and it covers terminal edges |

| Icon | Trade-off |
|---|---|
| 1 · Head whose tentacles end in terminals | The naming doc's idea; blurs when small |
| 2 · Head only | Readable when small, but says nothing about terminals |
| **3 ✔ · Prompt** (user): `>_` with a curling tentacle as the underscore | Says terminal first, Cthulhu second. Replaces the head in the naming doc |

Drawing the tendrils (my call): each is one filled SVG shape computed in `edgePath.ts`. A plain SVG stroke can't taper, and image assets would stretch as cards move. No drawing library is needed.

## 3. Design

### 3.1 Terminals

- **Default engine:** xterm.js (user). ghostty-web stays selectable in the sidebar (my call). A saved choice is kept, so an install that saved ghostty-web stays on it until switched.
- **Colors:** background `#1e1e1e`, text `#ffffff` (from the user's screenshot). The 16 ANSI colors are Ghostty's defaults, for both engines (my call). The cursor stays green `#39ff9f` and the selection stays green (my call).
- **Font:** JetBrains Mono, regular and bold, bundled with the app under its open font license, then Menlo (my call, matched by eye from the screenshot). The complete official files are in the repo, because the npm packages leave out box-drawing characters; no new dependency. The font must have loaded before a terminal opens, because the terminal measures it once.
- **Ghostty config:** its font, size, background and foreground still win when set. The user's sets none.
- The padding around a terminal has the terminal's background color, on the canvas and at full size, so no teal shows around it.

### 3.2 Tendrils

- A parent-child line is a smooth curve that tapers from about 9 px at the parent to 2 px at the child, in green. Small dark suckers run along its first half and shrink with it.
- **This replaces the elbow connectors with a shared trunk** that the user asked for on 2026-12-22. The mockups showed curves for every option.
- In a tidy workspace the line first runs straight down past its parent's row, then curves within the gap between the rows. It never crosses a card or terminal in the parent's row.
- Siblings leave the parent side by side, in the children's left-to-right order, so they don't cross at the root. The roots spread over at most 96 px (my call), and with many children they overlap into one thick base.
- In a free workspace the same shape follows a curve that may pass behind cards, as today.
- Message counts stay near the child. The message pulse travels along the centre of the tendril. The clickable area stays 16 px wide.
- The faint dashed line between sessions that aren't parent and child stays as it is, so the two kinds are easy to tell apart. The legend's sample line shows the tapered shape.
- The port under a card is drawn as a sucker, a ring with a dot. It keeps its size and still drags out a new session.

### 3.3 Status eyes

An eye replaces the dot on cards, terminal headers, the full-size view and the brief panel:

| State | Eye |
|---|---|
| working | open, green, round pupil |
| needs you | open, amber, slit pupil, with today's glow |
| idle | shut, a dim curved line |
| unknown | a dim outline without a pupil |

It takes 18×12 px where the dot took 8×8, so names on cards lose about 10 px. The words for each state stay beside it. No blinking or other new movement (my call).

### 3.4 Icon

The icon shows a bone-white `>` and a green tentacle curling up as the underscore, on the teal gradient. One SVG master is kept in the repo, and every size, `.icns` and `.ico` is generated from it. At 32 px and below the suckers are left out (my call), because they turn to noise. It replaces the stock Tauri logo, and the naming doc's logo section is updated.

## 4. Not changing

Palette, card and terminal sizes, layout rules, shortcuts, and plain words in the UI.

## 5. Checks

- Tests cover the default engine and a kept saved choice, the terminal defaults and the Ghostty override, tendril geometry (starts and ends at the ports, tapers, stays in the row gap, siblings don't cross), and the eye for each state.
- By eye in the running app: a tidy tree with 10 children, a live terminal beside a card in a parent row, a free workspace, and the icon in the Dock and Finder.
- Sliding cards and dragging stay as smooth as before with 10 or more sessions.

## 6. Working alongside other branches

Open branches (#45, #80, #82, #85, #87, #88, #89) touch some of the same files, mainly `styles.css`, `Canvas.tsx`, `CanvasCorner.tsx`, `SessionNode.tsx` and `TerminalView.tsx`. This work is on `cthulhu-look`, from `main`. The shape code goes in its own files where possible to keep conflicts small (builder).
