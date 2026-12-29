# cthux v1 — Design

**Date:** 2026-12-16 · **Status:** approved by the user, 2026-12-16
**Related:** `cthux-naming.md` (name, vocabulary, palette)

Throughout, **(user)** marks decisions the user made; **(my call)** marks defaults Claude proposed that the user hasn't explicitly confirmed; **(builder)** marks what's left to whoever plans and builds it.

---

## 1. Intent and why

The user works on one large project in **cmux** (a Ghostty-based macOS terminal for AI agents) with several Claude Code sessions. For an issue with sub-issues, they:

1. create one session per sub-issue by hand and name it (`issue-1` … `issue-5`),
2. tell a **main** session to dispatch each sub-issue's task to those sessions through Claude Code's cross-session messaging,
3. have the workers report back to main.

They do this instead of letting Claude spawn subagents because it gives them **more control**: each worker is a real terminal they can watch, type into, and correct (as understood; the user didn't object).

**The pain:** it's hard to keep track of where each session is. Reports arrive in main, sometimes simultaneously, and following them is difficult.

**cthux** is a terminal app where sessions are nodes on a canvas. Dragging an edge out of a session creates a child session. The canvas shows each session's state at a glance and the messages flowing between them. It **replaces cmux** for daily work (user).

**Audience:** the user alone for v1; other people later, once the user is happy with it (user).

## 2. Goals (v1)

- A Mac app the user can live in all day instead of cmux.
- Workspaces (one per project) in a left sidebar, as in cmux; the canvas with all of that workspace's terminals on the right (user).
- Nodes show state at a glance; "needs you" stands out the most.
- Dragging an edge out of a node creates a named child session (user).
- Messages between sessions are visible on their edges.
- The whole canvas and all sessions survive quitting the app and restarting the Mac; Claude conversations are resumed (user).
- Agent-agnostic architecture: the user uses only Claude today but wants to be able to switch to OpenAI or local models later (user). v1 ships only the **Claude** and **plain shell** agent types.

## 3. Non-goals (v1)

- Main dispatching to new sessions automatically. The user tells main by hand for now (user).
- Messaging between different agent types (e.g. Claude ↔ Codex).
- Linux and Windows.
- The extra CLI verbs from the naming doc (`rise`, `fhtagn`, `banish`, `chant`, `whispers`, `ritual`), plugins ("cults"), and the sanity meter (my call; the user accepted the scope summary).
- cmux's built-in browser, and tabs/splits. The canvas replaces tabs and splits (my call: the user named only workspaces as a day-one must-have).
- Creating or managing git worktrees. The user's project workflows already do it (user).

## 4. Anti-goals: failure even if it technically works

- **Typing feels noticeably worse than cmux.** The user goes back to cmux.
- **cthux steals keys that terminal programs need.** Esc is the known case: in Claude Code, Esc interrupts and Esc-Esc rewinds (user). On a German Mac layout, ⌥ produces `@ [ ] { } | ~`, so ⌥ must type characters and not act as Meta by default (my call; the user's system is German).
- **The design gets tied to Claude.** Claude-specific behavior lives only in the Claude agent adapter.
- **cthux edits the user's own Claude settings files.** It injects what it needs per session instead (my call, see §7.4).
- **A quit, crash or restart loses sessions or canvas layout.**

## 5. Constraints

- macOS only for v1.
- Claude Code CLI ≥ 2.1.224 (needed for cross-session messaging; the user's local version is 2.1.348).
- **Every app shortcut uses ⌘**, because terminal programs on macOS never receive ⌘ (my call, prompted by the user's Esc point).
- The palette follows `cthux-naming.md`: abyssal teal `#0f3b3a`, bioluminescent green `#39ff9f`, bone white `#ece6d6`.

## 6. Approaches considered

| | Approach | Trade-off |
|---|---|---|
| A | **Native Swift app with embedded libghostty**, like cmux | Exactly Ghostty's terminal feel. But libghostty's embedding API is officially unstable and changes between releases, the canvas has to be built by hand (slow), and it's Mac-only, so other platforms later mean rebuilding the UI. |
| **B ✔** | **Tauri desktop app** (Rust plus the system webview) with **ghostty-web** terminals (Ghostty's VT engine compiled to WASM, xterm.js-compatible API) and a node-graph library for the canvas | The canvas (the novel part) comes fastest: pan, zoom, edges, drag-to-connect and cards are mostly off the shelf. Terminal feel is in the same class as VS Code's terminal but a notch below native Ghostty. Other platforms later come mostly free. Claude can drive and screenshot the UI while building. |
| — | Native app with **tmux as the background service** (dropped) | Persistence for free, but tmux would sit inside every terminal with its own scrollback, mouse and copy behavior, which is what cthux is meant to replace. |

**Picked: B (user).** Escape hatch: the background service owns everything except drawing pixels, so if the terminal feel disappoints after real daily use, only the window gets rebuilt natively (approach A). The service, the agent adapters and the saved state carry over.

## 7. Design

### 7.1 Layout (user)

```
┌──────────────┬────────────────────────────────────────────────────┐
│ WORKSPACES   │                 ┌──────────────────┐               │
│ ▸ cthux   !1 │                 │ main  (live)     │               │
│   shop    3  │                 │ ← issue-2: 4/9 … │               │
│   docs    1  │                 └─┬──┬──┬──┬──┬────┘               │
│              │   ┌───────┐ ┌─────┘  │  │  │  └─────┐  ┌────────┐  │
│              │   │✓ iss-1│ │⟳ iss-2 │  │  │        │  │■ iss-5 │  │
│              │   └───────┘ └────────┘  │  │        │  └────────┘  │
│              │         ┌───────────────┴┐ │                       │
│              │         │ issue-3 (live) │ ┌┴───────┐              │
│ + workspace  │         │ ! Edit schema? │ │⟳ iss-4 │              │
└──────────────┴─────────┴────────────────┴─┴────────┴──────────────┘
```

- **Left:** a workspaces sidebar, one entry per project, like cmux's. Each entry shows its session count and a "needs you" badge count.
- **Right:** the canvas for the selected workspace, with all its terminals as nodes and edges between them.

### 7.2 Nodes: cards by default, live when you want (user picked "B, with A where you want it")

- **Card (default):** name, agent type, state icon, and one line of the latest activity or report. Cards keep a 10+ session tree readable.
- **⌘-click a card:** it opens as a live, typeable terminal in place on the canvas, and neighbors make room. Several can be open at once (e.g. main and the session that needs you).
- **⌘↩:** toggles the focused node between full-size (filling the canvas area, with a mini-map of the tree in a corner) and its place on the canvas.
- **⌘0:** zoom to fit the whole canvas.
- **No bare-key app shortcuts.** In particular, Esc always goes to the terminal (user).
- The canvas pans and zooms; node positions are the user's and are persisted.

### 7.3 Creating sessions (user, except where marked)

1. The user drags an edge out of a node. A **name dialog** appears immediately.
2. The dialog has a **Name** field and an **Agent** picker that defaults to the parent's agent type.
   ```
   ┌ New session from main ─────────┐
   │ Name:   [ issue-6            ] │
   │ Agent:  [ Claude ▾ ]           │
   │              [Cancel] [Create] │
   └────────────────────────────────┘
   ```
3. **Claude parent → Claude child:** the child starts Claude already named: `claude --name <name>` (the launch-time equivalent of `/rename`). The node name, the Claude session name, and the address main uses for cross-session messages are always identical.
4. **Plain-shell parent:** the name dialog still appears; the child is a plain shell (the Agent picker can override this).
5. **Main is not told automatically.** The user tells main to dispatch to `issue-6`; main reaches it by name.
6. (my call) The child starts in the **parent's current working directory**.
7. (my call) **Names are unique across all workspaces.** Claude's cross-session messaging reaches every Claude session on the machine, so two `main`s in two projects would be ambiguous. The dialog refuses a taken name and suggests a free one (e.g. `main-shop`). The spike (§8.4) confirms the scope. If messaging turns out to be per folder, relax this to per workspace.
8. (my call) **Cancel** removes the edge again; nothing is created.
9. (my call) **Any node can have children**, so trees can be deeper than one level.
10. (my call) **Root sessions:** ⌘T, or double-clicking empty canvas, opens the same dialog without a parent. It asks for a name, an agent (default: Claude) and a folder (default: the workspace's folder).
11. (my call) A **workspace** is a name plus a default folder.

**Every node is a shell underneath** (my call). This keeps the cmux habit of opening a terminal and typing `claude`:

- A Claude node is a shell that immediately runs `claude --name <node name> --settings <cthux file>`.
- cthux shells put a small `claude` wrapper first on PATH. It adds `--settings` and forces `--name <node name>`, then runs the real `claude`. Typing `claude` by hand in any node therefore gives full state, messages on edges, and resume.
- The card shows whichever agent is currently running in the node. What happens when Claude exits is described under "Closing" below.
- The agent adapter therefore attaches to *what's running in a node*, reported by the wrapper, not to a type fixed when the node was created. The Agent picker in the dialog only decides what starts first.

**Closing works like a normal terminal (user).** In a Claude node, `/exit` removes the node directly (user). In a shell node, `exit` removes it. There is no separate close command, archive or "closed" list.

- A node *created* as Claude runs Claude as its main program, so a clean `/exit` ends the node.
- (my call) If Claude was typed by hand in a shell node, `/exit` returns to that shell, as in any terminal.
- (my call) If Claude **crashes** (non-zero exit) in a Claude node, the node is kept and drops to a shell, so the error stays visible and the conversation can be resumed. Only a clean `/exit` removes it.

- The node disappears from the canvas along with its edges, its name becomes free again, and it is not restored at the next login.
- The Claude conversation itself isn't lost. Claude keeps it, and `claude --resume` finds it as usual.
- (my call) **Children of a removed node keep running.** Their edge reattaches to the removed node's parent, or they become roots if it had none. An exiting parent never takes children down with it.
- (my call) Any shell exit removes the node, including a crash, the same as a terminal tab closing.

**Git worktrees are out of scope (user).** The user's project workflows already handle them. cthux never creates worktrees. A child opens in its parent's current folder; when Claude is running in the parent, that means Claude's working directory (from its `CwdChanged` hook), not the shell's (builder: the exact rule).

### 7.4 States

| State | Meaning | Claude source (hook events, §8.3) |
|---|---|---|
| **working** | the agent is busy | `UserPromptSubmit`, tool activity |
| **needs you** | blocked on a permission prompt or question | `PermissionRequest` (fires immediately); `Notification` as backup |
| **idle** | finished its turn, waiting for input | `Stop`; `Notification` (`idle_prompt`) |

There is no "exited" state. Exiting removes the node, except for the crash and typed-by-hand cases in §7.3.

- "Needs you" is the most prominent: an amber glow on the card, a count on the workspace entry, and (my call) a macOS notification when the app is in the background.
- (my call) **"Done" is still a manual mark**, for a session the user keeps around after its work is finished.
- Plain shells: working while a foreground process runs, idle at the prompt (builder decides the detection).

### 7.5 Messages on edges

- When one session messages another, cthux records it on the edge between them. The edge animates while a message passes, and clicking the edge shows that pair's message history in order, separate from every other pair's.
- cthux only **observes**: Claude's own messaging delivers the message as usual, and main still receives everything.
- (my call) For a message between two sessions with no edge (e.g. siblings), show a faint temporary line and record it in both nodes' history.
- The card's "latest report" line shows the most recent message the node sent.

### 7.6 Persistence (user)

- **App quits or crashes:** sessions keep running in the background service, and Claude keeps working. Reopening the app shows everything live, as it was.
- **The service restarts or is upgraded** (my call): sessions keep running too. cthux will be rebuilt and updated constantly, and an update must never kill the user's running work (see §8.1, session holders).
- **Mac restart:** on next start, cthux rebuilds every workspace, node, edge, name and position. Each shell reopens in its last folder with its saved scrollback shown above a fresh prompt (my call). If Claude was running in a node, it is resumed inside that shell with `claude --resume <session-id> --name <name>`, run from the folder the session started in.
- (my call) The service starts at login (a launchd agent), so sessions are restored even before the app window opens.

## 8. Architecture

### 8.1 Processes

```
┌─────────────── cthux.app (Tauri) ───────────────┐
│ Web UI: sidebar · canvas · ghostty-web terms   │
└───────────────▲─────────────────────────────────┘
                │ local Unix socket (terminal bytes, events, commands)
┌───────────────┴──── rlyehd (Rust) ──────────────┐
│ PTYs · scrollback · workspaces/canvas state     │
│ agent adapters (Claude, Shell) · persistence    │
└───────▲───────────────────────────▲─────────────┘
        │ hook reports              │ spawn / resume
   ┌────┴────┐                ┌─────┴─────┐
   │ claude  │ …              │ zsh       │ …
   └─────────┘                └───────────┘
```

- **`rlyehd`** (the service, named after R'lyeh in the naming doc): owns the workspace/canvas model, the agent adapters and persistence, and connects the UI to the sessions. The UI is a client of it: closing the UI doesn't affect any session.
- **Session holders** (my call): each session's PTY is owned by its own tiny holder process (the dtach/abduco/shpool pattern), which also keeps a scrollback ring. `rlyehd` connects to the holders, and after its own restart it finds and reattaches to them. Restarting or upgrading `rlyehd` or the app never kills a session; only a Mac restart or an explicit close does. Keep the holders minimal and stable, because changing them is the one upgrade that does end sessions.
- **App:** draws the sidebar, canvas and terminals, and sends user actions to the service.
- **Protocol:** local Unix socket. (builder: the wire format, and whether a single client or multiple clients are supported.)

### 8.2 Agent adapters (the agent-agnostic seam)

Each agent type implements:

- **launch**(name, cwd) → the command, args and env to start a new session,
- **resume**(saved info) → the command to restore it after a restart,
- **state events** → working / needs you / idle,
- **message events** → messages this session sends (from, to, text, time), where the agent supports messaging,
- **persisted info** → whatever it needs saved to resume (e.g. the Claude session ID).

v1 ships **Claude** and **Shell**. Nothing outside the Claude adapter may know about Claude.

### 8.3 Claude adapter

- **Launch:** `claude --name <name> --settings <cthux-generated settings file>`. The generated file adds cthux's hooks for this session only; the user's own `~/.claude/settings.json` is never edited.
- **Hooks** (each runs a small `cthux-hook` helper that forwards the hook's JSON input to `rlyehd`):
  - `SessionStart` → save `session_id` (needed for resume) and `transcript_path`,
  - `UserPromptSubmit` → working,
  - `PermissionRequest` → needs you; `Notification` → needs you or idle, depending on type,
  - `Stop` → idle,
  - `PreToolUse` with matcher `SendMessage` → message event (recipient and text from `tool_input`),
  - `SessionEnd` → Claude ended. Remove the node, or drop it to its shell, per the closing rules in §7.3,
  - `CwdChanged` → track Claude's working directory, used as the folder for new children.
- **Resume:** `claude --resume <session_id> --name <name>`.
- **Fallback for messages:** if the `SendMessage` hook doesn't expose recipient and text, read the `SendMessage` tool calls from the session's transcript JSONL (`transcript_path`).

### 8.4 Verify first: a spike before the real build

These are documented but not demonstrated, and the design depends on them:

1. Hooks supplied through `--settings` load, and they **merge** with the user's own hooks rather than replacing them.
2. A `PreToolUse` hook matching `SendMessage` fires and its `tool_input` carries the recipient and text. Otherwise, use the transcript fallback.
3. After `--resume`, the session still has its name and is still reachable by cross-session messages under that name.
4. ghostty-web in Tauri's WKWebView runs Claude Code's TUI well: rendering, colors, mouse, scrollback, typing latency, ⌥ on a German layout, and IME.
5. Several live terminals on a pan/zoom canvas stay smooth, including text sharpness at non-100% zoom.

The order after the spike (my call):

- If ghostty-web falls short, **xterm.js** (VS Code's terminal) is the first fallback. It has the same API, so the swap is cheap.
- Only if both fall short, go back to approach A (native) before building the canvas.
- **User sign-off:** before canvas work starts, the user gets a test build with one or two cthux terminals running real Claude sessions and uses it for a day. The canvas gets built only after they're happy with how typing feels.

## 9. Left to the builder

- The canvas/node-graph library, the UI framework, and the exact visual design within the palette.
- Where new child nodes are placed, and how neighbors make room when a card opens live.
- Storage locations and formats for state and scrollback. Config, when needed, goes in `~/.config/cthux/necronomicon.toml` (from the naming doc).
- The service ↔ UI protocol.
- Shell state detection.
- Scrollback limits.
- (my call) **Plain words in the UI** (session, edge, workspace). The mythos names stay for the service, the config and the future CLI (`rlyehd`, `necronomicon.toml`).

## 10. Later (explicitly after v1)

- **Folder choice in the new-session dialog** (user request, 2026-12-16): choose the starting folder with a folder picker, or type the path with Tab completion. Fold this into Plan 2's dialog work.
- Main is told automatically when a child is created, and dispatches by itself.
- cthux carries messages itself, so different agent types can talk to each other.
- More agent adapters (Codex, local models).
- The CLI verbs, rituals (saved layouts), broadcast input ("chant"), plugins, and the sanity meter from the naming doc.
- Linux and Windows.
