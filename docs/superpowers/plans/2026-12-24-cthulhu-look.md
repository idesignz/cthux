# The Cthulhu look and cmux-like terminals: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** xterm.js by default with cmux-like colors and font, tapered tendrils instead of elbow connectors, status eyes instead of dots, and a `>_` tentacle icon.

**Architecture:** App-only, no Rust or protocol change. The tendril's geometry is a pure function in a new file, `tendril.ts`; `MessageEdge` draws it as a filled path and keeps the centre line for the pulse and the clicks. The eye is one small component used wherever a status dot is today. The icon comes from two SVG masters and a script.

**Tech Stack:** React 19, @xyflow/react 13, xterm.js 6, ghostty-web 0.4, Vitest, Tauri 2 CLI, `iconutil`.

**Spec:** `docs/superpowers/specs/2026-12-24-cthulhu-look-design.md`

## Global Constraints

- Work in `../cthux-look`, branch `cthulhu-look`. Don't touch the other `cthux*` worktrees.
- Palette: `#0f3b3a`, `#0a2b2a`, `#134846`, `#39ff9f`, `#ece6d6`, amber `#ffb347`. Terminals: background `#1e1e1e`, text `#ffffff`.
- Card 220×112 and live 720×460 stay. Layout rules and shortcuts stay. UI copy uses plain words.
- One new dependency: `@fontsource/jetbrains-mono` exactly `5.3.1` (OFL-1.1).
- No blinking or other new movement. The amber glow on "needs you" stays.
- Don't install the app, and don't start, stop or restart the user's running cthux or `rlyehd`, without asking.
- UI tests: `npm --prefix app test`. Type-check and build: `npm --prefix app run build`. Run `npm --prefix app ci` first, since this worktree has no `node_modules`.
- End commit messages with the attribution line the session gives you.

## Review Focus

1. **The font can't load or never answers:** terminals still open within 2 s, in Menlo. (Task 1)
2. **A child dragged above, beside or exactly onto its parent's port:** the line is still drawn, with no `NaN` in it. (Task 2)
3. **A parent with 10 or more children:** the roots stay under the card and don't cross. (Tasks 2 and 3)
4. **A Ghostty config with its own background:** the padding around the terminal has that color, not `#1e1e1e` or teal. (Task 1)
5. **A status read without color, or by a screen reader:** the four eyes differ in shape, and the brief panel's session list keeps its state labels. (Task 4)

## Files

```
app/package.json, package-lock.json   + @fontsource/jetbrains-mono
app/ui/src/engine.ts                  default engine, terminal colors, font stack
app/ui/src/termFont.ts                NEW: load the font before a terminal measures it
app/ui/src/{App,TerminalView}.tsx, debug/Stress.tsx   wait for the font; padding color
app/ui/src/tendril.ts                 NEW: tapered shape, suckers, label point, root offsets (pure)
app/ui/src/edgePath.ts                loses connectorPath; keeps trunkOnTheWay, faintPath, labelTime
app/ui/src/{graph.ts,Canvas.tsx,MessageEdge.tsx,CanvasCorner.tsx}   draw tendrils
app/ui/src/StatusEye.tsx              NEW: the eye for a session state
app/ui/src/{SessionNode,FullSize,BriefPanel}.tsx      use StatusEye
app/ui/src/styles.css                 port, tendril, eyes, terminal background
app/src-tauri/icon-src/{icon,icon-small}.svg, app/scripts/make-icons.sh   NEW: icon masters and generator
app/src-tauri/icons/*, cthux-naming.md, docs/spike/look-checklist.md
```

---

### Task 1: Terminals look like cmux

**Files:**
- Create: `app/ui/src/termFont.ts`, `app/ui/src/engine-options.test.ts`, `app/ui/src/termFont.test.ts`
- Modify: `app/package.json` and its lockfile, `app/ui/src/engine.ts:1-65`, `app/ui/src/App.tsx:86-88`, `app/ui/src/debug/Stress.tsx:346-348`, `app/ui/src/TerminalView.tsx` (host element), `app/ui/src/styles.css` (`.session-live`, `.full-body`)
- Test: also `app/ui/src/TerminalView.test.tsx`

**Interfaces — Produces:**
```ts
// engine.ts
export function savedEngine(): Engine;   // "ghostty" only when that is what is saved, else "xterm"
// TermOptions.theme gains the 16 ANSI colors under xterm.js's ITheme names, as one optional group:
//   theme: { background; foreground; cursor; selectionBackground } & Partial<AnsiColors>
// termFont.ts
export const FONT_WAIT_MS = 2000;
/** Resolves with `o` once its font is loaded in regular and bold, after FONT_WAIT_MS at the latest. Never rejects. */
export function withFont(o: TermOptions): Promise<TermOptions>;
```

- [ ] **Step 1: Write the failing tests.**

`engine-options.test.ts` (jsdom):
```ts
it("xterm_is_the_default", () => { localStorage.clear(); expect(savedEngine()).toBe("xterm"); });
it("a_saved_choice_is_kept", () => {
  saveEngine("ghostty"); expect(savedEngine()).toBe("ghostty");
  saveEngine("xterm"); expect(savedEngine()).toBe("xterm");
});
it("defaults_look_like_cmux", () => {
  const o = termOptions(null);
  expect(o.theme).toEqual({
    background: "#1e1e1e", foreground: "#ffffff", cursor: "#39ff9f", selectionBackground: "rgba(57, 255, 159, 0.3)",
    black: "#1d1f21", red: "#cc6666", green: "#b5bd68", yellow: "#f0c674",
    blue: "#81a2be", magenta: "#b294bb", cyan: "#8abeb7", white: "#c5c8c6",
    brightBlack: "#666666", brightRed: "#d54e53", brightGreen: "#b9ca4a", brightYellow: "#e7c547",
    brightBlue: "#7aa6da", brightMagenta: "#c397d8", brightCyan: "#70c0b1", brightWhite: "#eaeaea",
  });
  expect(o.fontFamily).toBe('"JetBrains Mono", Menlo, monospace');
  expect(o.fontSize).toBe(13);
});
it("the_ghostty_config_wins", () => {
  const o = termOptions({ font_family: "Iosevka", font_size: 15, background: "#101010", foreground: "#dddddd" });
  expect(o.theme.background).toBe("#101010");
  expect(o.theme.foreground).toBe("#dddddd");
  expect(o.fontFamily).toBe('"Iosevka", "JetBrains Mono", Menlo, monospace');
  expect(o.fontSize).toBe(15);
});
```
`termFont.test.ts` (jsdom, stubbing `document.fonts`, which jsdom lacks; fake timers for the third):
```ts
it("loads_regular_and_bold", ...)            // load called with `13px <fontFamily>` and `bold 13px <fontFamily>`; resolves with the same object
it("opens_without_the_fonts_api", ...)       // document.fonts undefined → resolves with the same object
it("a_font_that_never_answers_waits_2_s", ...) // load never settles → pending at 1999 ms, resolved at 2000 ms
it("a_font_that_fails_still_opens", ...)     // load rejects → resolves
```
`TerminalView.test.tsx`: `the_padding_has_the_terminals_background`: the `.term-host` element's `style.backgroundColor` is the `options.theme.background` it was given. Use a color other than `#1e1e1e`.

- [ ] **Step 2:** `npm --prefix app ci && npm --prefix app test` → the new tests FAIL.
- [ ] **Step 3: Implement.**
  - `npm --prefix app install --save-exact @fontsource/jetbrains-mono@5.3.1`. In `termFont.ts`, import `@fontsource/jetbrains-mono/latin-400.css` and `latin-700.css`. Use these, not `400.css`: the `latin-` files declare no `unicode-range`, so their box-drawing and block characters (checked: `─│╭╰█▌✻❯●`) are used.
  - `App.tsx` and `Stress.tsx`: `setOptions` runs with the result of `withFont(termOptions(…))` on both the success and failure path. Ignore a result that arrives after the effect was cleaned up.
  - `TerminalView`: inline background on the `.term-host` element. In `styles.css`, `.session-live` and `.full-body` get `#1e1e1e` instead of `var(--bg)`, so there is no teal flash before the terminal mounts.
  - Update the header comment of `engine.ts`, which names ghostty-web as the default.
- [ ] **Step 4:** `npm --prefix app test && npm --prefix app run build` → PASS, and `app/dist/assets` contains two `jetbrains-mono-latin-*.woff2` files.
- [ ] **Step 5: Commit** `feat(app): xterm.js by default, terminals look like cmux`.

---

### Task 2: The tendril's shape

**Files:**
- Create: `app/ui/src/tendril.ts`, `app/ui/src/tendril.test.ts`

**Interfaces:**
- Consumes: `Pos` (`protocol.ts`), `EdgeShape` (`edgePath.ts`), `TRUNK_DROP` = 24 (`tidy.ts`).
- Produces:
```ts
export const ROOT_WIDTH = 9, TIP_WIDTH = 2, ROOT_SPREAD = 96;
/** `path`: the centre line, for the pulse and clicks. `outline`: the closed shape to fill. */
export type Tendril = EdgeShape & { outline: string; suckers: { x: number; y: number; r: number }[] };
/** `drop`: the trunk's distance below `from` (tidy, already through trunkOnTheWay), else null. `root`: sideways offset of the start. */
export function tendril(from: Pos, to: Pos, drop: number | null, root: number): Tendril;
/** Offset of child `i` of `n`, in left-to-right order: 9 px apart, less when n children would spread over more than ROOT_SPREAD. */
export function rootOffset(i: number, n: number): number;
```

**Geometry** (the signature and tests don't settle it):
1. Start `S = (from.x + root, from.y)`. Knee `K = (S.x, from.y + max(0, (drop ?? 0) - TRUNK_DROP))`. In a tidy row this is the bottom of the parent's row.
2. Centre line: straight from `S` to `K` (left out when they are equal), then one cubic from `K` to `to` with control points `(K.x, K.y + k)` and `(to.x, to.y - k)`. With `H = to.y - K.y`: `k = H > 0 ? min(H, max(0.62 * H, 32)) : max(32, 0.3 * |H|)`. When `H <= 0` and `|to.x - K.x| < 40`, move both control points 60 px to the right, so the line loops out beside the cards and doesn't fold onto itself.
3. Sample the centre line (24 steps on the cubic). With `s` as the share of its length, the width is `9 + (2 - 9) * s^0.8`. The outline is the samples offset by half the width along the normal, one side out and the other back, closed. A zero-length tangent takes the previous sample's normal, or `(1, 0)` for the first.
4. Suckers: `clamp(floor(length / 32), 2, 12)` of them, evenly from `s = 0.08` to `s = 0.5`, radius 0.24 × the width there, shifted 0.16 × the width toward the lower side.
5. Label: the cubic's point at `t = 0.85`. It is on the line and close to the child.
6. `path` uses only absolute `M`, `L` and `C` with `x,y` pairs, because `canvas.test.tsx` parses it that way.

- [ ] **Step 1: Write the failing tests** (`from = {x: 362, y: 112}`; a small `bez(path, t)` helper evaluates the path's cubic):
  - `starts_and_ends_at_the_ports`: for `to = {x: 110, y: 184.5}`, `drop` 24, `root` −9, the first point of `path` is `[353, 112]` and the last is `[110, 184.5]`.
  - `tapers_from_9_to_2`: for a child straight below (`root` 0), the outline is 9 px wide at the parent's end and 2 px at the child's, and never gets wider on the way.
  - `stays_in_the_gap_between_rows`: `drop` 372 (a live terminal beside the parent), `to.y = from.y + 420.5`. Every point of the line left or right of its start by more than 0.5 px has `y >= from.y + 348`, and no point has `y > to.y`.
  - `siblings_never_cross`: 10 children 252 px apart, `drop` 24, `root = rootOffset(i, 10)`. At 50 values of `t`, the centre lines keep their left-to-right order.
  - `suckers_shrink_and_stop_half_way`: between 2 and 12 suckers, radii strictly falling, all inside the outline's width, and the last at 0.5 of the length (±0.02).
  - `the_label_is_on_the_line_near_the_child`: equals `bez(path, 0.85)`, and its `y` is between `to.y - 30` and `to.y` for a tidy gap of 72.5.
  - `any_position_gives_a_finite_shape` *(Review Focus 2)*: for `to` equal to `from`, 1 px below, level and beside, straight above, and above to the left, each with `drop` null and `trunkOnTheWay(24, to.y - from.y)`: no `NaN` or `Infinity` in `path`, `outline`, `suckers` or `label`, and `path` still ends at `to`.
  - `roots_spread_over_96_px_at_most` *(Review Focus 3)*: `rootOffset(0, 1)` is 0; for n = 3 the offsets are −9, 0, 9; for n = 30 they run from −48 to 48, strictly rising.
- [ ] **Step 2:** `npm --prefix app test -- tendril` → FAIL (no module).
- [ ] **Step 3:** Implement `tendril.ts` as above.
- [ ] **Step 4:** `npm --prefix app test -- tendril` → PASS.
- [ ] **Step 5: Commit** `feat(app): geometry for tapered connectors`.

---

### Task 3: Draw the tendrils

**Files:**
- Modify: `app/ui/src/graph.ts`, `app/ui/src/Canvas.tsx:82,165-190,456`, `app/ui/src/MessageEdge.tsx`, `app/ui/src/edgePath.ts`, `app/ui/src/CanvasCorner.tsx`, `app/ui/src/styles.css`
- Test: `app/ui/src/{graph,edgePath}.test.ts`, `app/ui/src/canvas.test.tsx`

**Interfaces:**
- Consumes: `tendril`, `rootOffset`, `Tendril` (Task 2); `trunkOnTheWay` (`edgePath.ts`, unchanged).
- Produces: `FlowEdge` and `MessageEdgeData` gain `root: number` (0 for a ghost). `connectorPath` and `CORNER` are deleted.

- [ ] **Step 1: Write the failing tests.**
  - `graph.test.ts` `roots_follow_the_children_on_screen`: three children listed as c, a, b but standing at x = 0 (b), 300 (c), 600 (a) get roots b −9, c 0, a 9. Order is by the shown centre x, ties by id. An only child gets 0.
  - `canvas.test.tsx`:
    - `a_connector_is_a_tendril`: the edge `main->a` has one `path.tendril` with a closed `d`, at least two `circle.sucker`, and its `.react-flow__edge-path` has `stroke: none`.
    - `a_faint_line_stays_a_dashed_line`: a `ghost:` edge has no `.tendril` and keeps its dashes.
    - `the_legend_shows_a_tapered_line`: the "parent and child" row has a filled path; the messages row still has the dashed line.
  - Keep `cards_slide_over_200_ms`, `a_connector_never_runs_below_a_card_on_its_way`, the pulse tests and `clicking_the_edge_line_opens_the_pair_history` unchanged. They must pass as they are.
  - Delete the `connectorPath` tests; Task 2 replaces them.
- [ ] **Step 2:** `npm --prefix app test` → the new tests FAIL.
- [ ] **Step 3: Implement.**
  - `graph.ts`: compute `root` per parent from the shown positions.
  - `MessageEdge`: a tree edge renders `BaseEdge` with the centre `path` and `stroke: "none"` (it keeps the 16 px clickable width), then `<path className="tendril" d={outline}>` and the suckers as `<circle className="sucker">`. Both classes have `pointer-events: none`. The pulse runs along `path`, drawn on top. Memoize the tendril on its numbers, so a message doesn't recompute it.
  - CSS: `.tendril { fill: var(--accent) }`, `.sucker { fill: var(--bg) }`. The pulse is green on green now, so `.msg-pulse` becomes `var(--text)` with its green glow kept.
  - `Canvas.tsx`: `EDGE_STYLE` now applies to ghosts and the line you drag out. Tree edges don't use it.
  - The port `.handle-out`: same 9×9 size and hover; a ring in `--accent` on `--bg`, with a 3 px `--accent` dot in the middle (a radial gradient).
  - `CanvasCorner`: the first legend line becomes a 26×6 filled shape tapering from 5 px to 1 px.
- [ ] **Step 4:** `npm --prefix app test && npm --prefix app run build` → PASS.
- [ ] **Step 5: Commit** `feat(app): connectors are tendrils`.

---

### Task 4: Status eyes

**Files:**
- Create: `app/ui/src/StatusEye.tsx`, `app/ui/src/status-eye.test.tsx`
- Modify: `app/ui/src/SessionNode.tsx:134`, `app/ui/src/FullSize.tsx:61`, `app/ui/src/BriefPanel.tsx:52,217`, `app/ui/src/styles.css:142-175,1432,1598`, `app/ui/src/canvas.test.tsx:451`

**Interfaces — Produces:**
```tsx
/** A session's state as an eye. With `label` it is an image with that name; without, hidden from screen readers (the words stand beside it). */
export function StatusEye(props: { state: SessionState; label?: string }): ReactNode;   // <svg class="eye {state}" width=18 height=12 viewBox="0 0 18 12">
```
Shapes, from the approved mockup:
- **Lid** (open eye): `M1 6Q9 -3 17 6Q9 15 1 6Z`
- **working:** lid filled `--accent`, round pupil r 2.4 at (9, 6) in `--bg-deep`
- **needs_you:** lid filled `--amber`, slit pupil `rx` 1.3 `ry` 4 in `--bg-deep`; today's glow as a `drop-shadow` animation with the same 1.6 s timing
- **idle:** only the line `M1.5 5Q9 11.5 16.5 5`, `--text` at 0.5 opacity, 1.5 px, round caps
- **unknown:** lid as an outline, `--text` at 0.35 opacity, 1 px, no pupil

- [ ] **Step 1: Write the failing tests.**
  - `each_state_has_its_own_shape` *(Review Focus 5)*: rendered for the four states, with `class` attributes removed, all four `innerHTML`s differ.
  - `with_a_label_it_is_a_named_image`: `getByRole("img", { name: "needs you" })`. Without a label it has `aria-hidden="true"` and no role.
  - `canvas.test.tsx:451`: `.dot.working` → `.eye.working`.
  - In `brief-panel.test.tsx`, `a_childs_state_is_named`: a child row in the "Sessions" part has an `img` named with its `STATE_WORDS` entry.
- [ ] **Step 2:** `npm --prefix app test` → FAIL.
- [ ] **Step 3:** Implement, replace the four dots, and delete the `.dot` rules and the `glow` keyframes if nothing else uses them (`grep -rn '"dot\|\.dot\|glow' app/ui/src`). The eye never shrinks (`flex: none`). `.brief-who` and `.brief-kid` keep their spacing, with the kid's eye centred on its first text line.
- [ ] **Step 4:** `npm --prefix app test && npm --prefix app run build` → PASS.
- [ ] **Step 5: Commit** `feat(app): a session's state is an eye`.

---

### Task 5: The icon

**Files:**
- Create: `app/src-tauri/icon-src/icon.svg`, `app/src-tauri/icon-src/icon-small.svg`, `app/scripts/make-icons.sh`
- Modify: everything in `app/src-tauri/icons/`, `cthux-naming.md` (Logo section)

**Source:** `icon("c")` in the approved mockup, `.superpowers/brainstorm/39877-1798065829/content/look-v1.html`. Run its `limb`, `base` and `icon` functions in Node and save the result as a standalone 1024×1024 SVG with an `xmlns`. `icon-small.svg` is the same with `suck: 0`.

- [ ] **Step 1:** Write the two SVGs. Check: `xmllint --noout` passes for both, `icon.svg` has 6 `<circle>` and `icon-small.svg` has none.
- [ ] **Step 2: Write `make-icons.sh`** (`set -euo pipefail`, works in a `mktemp -d` it removes on exit):
  1. `tauri icon icon.svg -o $tmp/full` and `tauri icon icon-small.svg -o $tmp/small`.
  2. Copy into `icons/` only the file names already there. `32x32.png`, `Square30x30Logo.png` and `icon.ico` come from `small`, the rest from `full`. (The `.ico` is Windows-only, and one master per file keeps this simple.)
  3. Build `icon.icns` from an iconset with `tauri icon -p` sizes: 16 and 32 (including `16x16@2x`) from `small`; 64, 128, 256, 512 and 1024 from `full`; then `iconutil -c icns`.
- [ ] **Step 3:** Run it. Check: `git status --short app/src-tauri/icons` shows only modified files, none added or deleted; `sips -g pixelWidth` gives 32, 128 and 256 for the three bundled PNGs; `iconutil -c iconset` on the new `.icns` gives 10 images. Open `128x128@2x.png` and `32x32.png` and look at them: a white `>` and a green tentacle, not cut off.
- [ ] **Step 4:** In `cthux-naming.md`, the Logo section describes the new icon: "A `>_` prompt whose underscore is a tentacle curling up." The three colors stay.
- [ ] **Step 5:** `cargo build -p cthux-app` → builds with the new icons. **Commit** `feat(app): a prompt with a tentacle as the icon`.

---

### Task 6: Check the whole and write the checklist

**Files:**
- Create: `docs/spike/look-checklist.md`

- [ ] **Step 1:** `scripts/check.sh` → passes.
- [ ] **Step 2: Look at it in a browser without touching the running cthux.** Make a throwaway page outside the repo, or a Vite page that isn't committed, that renders the canvas with the same fakes `canvas.test.tsx` uses. Take screenshots of a tidy tree with 10 children, a live terminal beside a card in a parent row, and a free workspace with a child above its parent. Check that tendrils don't cross cards or each other, that message counts sit on their line and don't touch cards, and that all four eyes can be told apart at 100% and at 50% zoom. Fix what's wrong, with a test where one can catch it.
- [ ] **Step 3: Write `look-checklist.md`** in the form of `docs/spike/tidy-checklist.md`, for the user to run in the real app:
  - terminal colors and font beside cmux;
  - Claude's box drawing without gaps, in both engines;
  - the engine switch, and that the choice survives a restart;
  - 10 children, arranged; opening a terminal in a parent row;
  - sliding and dragging as smooth as before with 10 or more sessions;
  - dragging a new session out of the port; a message pulse on a tendril;
  - the icon in the Dock and Finder (macOS may show the old one until the Dock restarts).

  Say what was checked here and what wasn't.
- [ ] **Step 4: Commit** `docs: checklist for the Cthulhu look`.
