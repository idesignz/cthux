# 1. A web UI in Tauri, with xterm.js

**Status:** Accepted, 2026-12-16. xterm.js by default since 2026-12-24.

## Context

The canvas is the new part of cthux; the terminals have to feel good enough to work in all day. A native Swift app with libghostty has the best terminal, but its embedding API is unstable, and the canvas would have to be built by hand.

## Decision

A Tauri app: Rust, and React in the system's web view. The service owns everything except drawing, so the window alone could be rebuilt natively if the terminals disappoint.

Two terminal engines sit behind one small API (`app/ui/src/engine.ts`). xterm.js is the default because the user found that it looks cleaner; ghostty-web can be chosen.

tmux as the background service was turned down: it would bring its own scrollback, mouse and copy into every terminal.

## Consequences

- Pan, zoom and cards are mostly off the shelf, and the UI can be tested in a browser (0008).
- Terminals are a notch below a native one.
- Every app shortcut uses ⌘, because terminal programs never receive it. Esc and ⌥ belong to the terminal.
- Each terminal feature has to work in two engines.
