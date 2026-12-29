# Hide the sidebar — Implementation Plan

**Goal:** hide and show the sidebar by button and ⌘B (#85).
**Spec:** `docs/superpowers/specs/2026-12-23-hide-sidebar-design.md`
**Architecture:** `App` holds the state and saves it. The sidebar stays mounted as `display: none`; `ShowSidebar` is the button in the main area. CSS under `.app.sidebar-hidden` makes room for it.

**Review focus:** the focus left inside a hidden sidebar; ⌘B in a dialog; a service failure while hidden; the button under the warnings strip; the canvas remounting or refitting on a toggle.

- [x] **1. Key.** `keymap.ts`: action `"toggle-sidebar"` for ⌘B; Ctrl-B still goes to the terminal. Test: `keymap.test.ts`.
- [x] **2. Hide and show.** `WorkspaceSidebar` gets `hidden` and `onHide`; new `ShowSidebar.tsx` with `needsYou` and `onShow`; `App.tsx` state, storage, focus. Test: `hide-sidebar.test.tsx`.
- [x] **3. Problems.** `WarningsBanner` gets `status: Status | null`, passed only while hidden. Test: same file.
- [x] **4. Styles.** The button, and room for it in `.full-header` and `.warning`.
- [x] **5. Check** in a real browser engine: layout, Tab order, canvas viewport. Then `scripts/check.sh`, push, PR.
