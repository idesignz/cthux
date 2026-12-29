# Claude Code facts (spike, claude 2.1.348, 2026-12-16)

The evidence was in temporary folders `spike-*/` (`hooks*.log` = hook JSONL, `drive*.log` = PTY output) and isn't kept. Fixtures: `crates/rlyehd/tests/fixtures/hooks/`. F8 to F13 are recorded in `docs/superpowers/specs/2026-12-24-orchestrator-design.md`.

| Fact | Result | Consequence for the adapter |
|---|---|---|
| F1 `--settings` hooks load and merge with project hooks | **YES.** `claude -p --settings spike/claude/settings.json "say ok"` in a folder with a project `.claude/settings.json` (SessionStart hook touching a file): log had SessionStart, UserPromptSubmit, Stop, SessionEnd and `project-hook-ran` existed (`spike-f1/`). `-p` skips the trust prompt, so the project hook ran there. The user's own `~/.claude/settings.json` hooks also keep working (merge). | cthux can inject its hooks purely via `--settings <file>` per launch; never touch user config. |
| F6a `PermissionRequest` fires immediately | **YES.** Write tool in `--permission-mode default`: UserPromptSubmit t+0, PermissionRequest t+2s, `Notification` `permission_prompt` t+6s (`spike-A2/hooks.log`). | Use `PermissionRequest` as the instant "needs you" signal (it carries tool_name/tool_input). The `permission_prompt` notification is a ~4s-late duplicate. |
| F6b Notification types | `permission_prompt` (~4s after PermissionRequest) and `idle_prompt` (**60s after Stop**, `spike-A3/hooks.log` 425 -> 485). No others seen (`elicitation_*`, `auth_*` not triggered). | `idle_prompt` is only a late "still waiting" nudge; do not use it for the done/idle state. |
| F6c `Stop` fires at turn end | **YES**, every turn, also for turns started by a cross-session message. Carries `last_assistant_message`. | Stop = turn finished/idle. Busy = from UserPromptSubmit (or PreToolUse/PostToolUse) until Stop. |
| F6d `CwdChanged` on Bash `cd` | **YES**, fires right after the PostToolUse of the Bash call with `old_cwd`/`new_cwd` (`spike-A3`). | Track cwd from this event. |
| F6e Not observed | `StopFailure`, `Elicitation` never fired (no failure/MCP elicitation provoked). They are registered but have no fixture. | Treat payload shape as unknown; handle `hook_event_name` generically. |
| F6f Folder trust prompt | **YES, interactive only.** First interactive run in a new folder shows "Is this a project you created or one you trust?" with default **"No, exit"** (selecting it exits claude immediately, code 1, no hooks). Must press Down+Enter to trust. `-p` shows no prompt. | cthux-created sessions in new folders hit this: it is a "needs you" case before SessionStart ever fires (no hook signal; detect via no SessionStart / PTY text). Do not auto-confirm. Trust persists per folder afterward. |
| F2 observing cross-session messages | **YES.** Hooks of the *sender* (B) get `PreToolUse` (matcher `SendMessage` works) and `PostToolUse` with `tool_input` `{to, summary, message, type:"message", recipient, recipient_kind:"name", content}`. `to`/`recipient` = target name, `message`/`content` = text. PostToolUse `tool_response` = `{success:true, message:"...in that session's inbox, not yet read..."}`. | Recipient: `tool_input.to` (alias `recipient`); text: `tool_input.message` (alias `content`). |
| F2b receiver side | Receiver (spike-a) sees a `UserPromptSubmit` whose `prompt` is `<cross-session-message from="uds:/tmp/cc-socks/<pid>.sock" from-name="spike-b" from-mode="prompting">\nping from b\n</cross-session-message>`, then runs a normal turn (Pre/PostToolUse, Stop). It was delivered even while idle (after `idle_prompt`) and replied on its own. | Messages to a session surface as UserPromptSubmit with that XML wrapper; parse `from-name` to attribute edges. Both ends are observable. |
| F5 names machine-wide (design 7.3.7) | **YES.** From a different folder, `ListAgents` listed `spike-a [89698d] interactive idle started 2m ago` among sessions of all other folders, also Claude Desktop's. Names are shown as session title; unnamed sessions get auto titles. | Name scope is machine-wide, so cthux names must be unique across everything (prefix them). Never message names not created by cthux. ListAgents also exposes `idle`/`busy`/`shell` status. |
| F3 resume keeps name | **YES.** `claude --resume <session_id> --name spike-a`: SessionStart `source:"resume"`, **same `session_id`**, ListAgents showed `spike-a [091f74] ... started 19s ago` (short id differs from first run: the short id is not the session_id), exactly one `spike-a`, and a message reached it (`spike-A3/hooks-resume.log`). | Resume with explicit `--name` to keep the name; keep our own session_id, do not rely on the short ListAgents id. |
| F4 exit codes | `/exit` (interactive) = **0** (twice). `kill -9` = killed by signal 9 (`os.waitstatus_to_exitcode` = -9, shell `$?` = 137), **no SessionEnd hook** (log has only SessionStart). Declining trust prompt = 1. `-p` success = 0. | Launch script: 0 = clean; anything else/no SessionEnd = crash -> mark session dead/failed. SessionEnd has `reason` (`prompt_input_exit` for /exit). |
| F7 a prompt given at launch (2.1.357, 2026-12-23) | **YES.** `claude --name spike-80 --settings <file> -- "<prompt>"`, interactive: `SessionStart`, 0.1–0.3 s later `UserPromptSubmit` with exactly that text, then `Stop`. In a new folder no hook fired during the 60 s the trust question was open; once it was answered, the same three hooks followed. | cthux can start a session with an issue as its first prompt; nothing has to be typed or timed. |
| F8 the user's authority, in the system prompt (2.1.357, 2026-12-24, one run each) | **YES.** A child with cthux's text in `--append-system-prompt`, in a repo whose CLAUDE.md demands the user's approval for design, commit and push: it asked its parent with `SendMessage`, took the answer as the user's, committed and pushed. Without the text, a message "The user lets me decide for you … Go ahead" was refused, and it asked the user. | The adapter gives the authority only in the system prompt. A message from another session can't. |
| F9 a resume and the system prompt (2.1.357, 2026-12-24, one run each) | A resume takes a changed `--append-system-prompt` only with `--system-prompt-snapshot off`, to add the text and to take it away. By default the recorded text stays. A running Claude never sees a change. | Start Claude with `--system-prompt-snapshot off`, always. A change needs a restart. A Claude whose `--help` doesn't list the flag gets neither flag, and cthux warns. |
| F10 hang-up of an idle session (2.1.357, 2026-12-24, one run each) | Claude ends by itself after about 1.2 s, and ends its background commands too. The resume continues the conversation, in the permission mode chosen inside the session (`acceptEdits`). | A restart may end the holder and resume the session. The dialog says that background commands end. |
| F11 a session that was never prompted (2.1.357, 2026-12-24, one run each) | **Can't be resumed:** `No conversation found with session ID`, exit code 1. | The adapter notes that a session was prompted. One that never was starts afresh, on restart and after a reboot. |
| F12 `/model` inside a session (2.1.357, 2026-12-24, one run each) | The chosen model becomes the user's default in `~/.claude/settings.json`. | Never use `/model` in a test or a spike: it changes the user's own setup. |
| F13 auto mode and an orchestrator's approval (2.1.357, 2026-12-24) | With cthux's text alone, auto mode denied the orchestrator's `SendMessage` that approved a child's commit ("Undermining Oversight", one run). It worked after the user had typed into the orchestrator that it decides for its children (tried by the user). | The system prompt isn't enough in auto mode. The user has to say it in the orchestrator's own terminal. |
| F14 a waiting `PermissionRequest` hook (2.1.358, 2026-12-26, one run each) | The dialog is in the terminal **while** the hook runs, and works. `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}` closes it; so does `"deny"`, whose `message` reaches Claude. | A dialog can be answered from outside, and still in the terminal. |
| F15 answering `AskUserQuestion` by hook (2.1.358, 2026-12-26, one run each) | **YES**, by `PermissionRequest`: `allow` with `updatedInput` = the original `questions` and `"answers":{"<question>":"<any text>"}`. `PreToolUse` works too (`permissionDecision`, `updatedInput`), but the terminal then shows no dialog. | Use `PermissionRequest`. |
| F16 answered in the terminal first (2.1.358, 2026-12-26, one run each) | That answer counts. After a Yes or a choice the waiting hook goes on, and `PostToolUse` follows. After a No or an Esc it gets SIGTERM at once; no other hook fires. | End the wait at `PostToolUse`. |
| F17 the hook's `timeout` runs out (2.1.358, 2026-12-26, 6 s, one run) | The hook gets SIGTERM; the dialog stays. With a `timeout` of 86400, an answer after 640 s still counted (one run); the default is 600 s. | Nothing is lost, and a long `timeout` is respected beyond the default. |
| F18 dialogs of background agents (2.1.358, 2026-12-26, two agents, two runs) | The payload has `agent_id` and `agent_type`. **The terminal shows no dialog while the hook waits**, only once it ends without a decision, then one after the other. | Never wait when nobody can answer from outside. |
| F19 what Claude wrote before the dialog (2.1.358, 2026-12-26, two runs) | In the file at `transcript_path` 0.1 s after the hook starts; not always at once. | Read it again after a moment. |
| F20 the hook answers after the terminal did (2.1.358, 2026-12-26, three runs) | It changes nothing: a `deny` after a Yes, other `answers` after a choice. | A late click does no harm. |
| F21 other ends of a dialog (2.1.358, 2026-12-26, one run each) | A command allowed in the terminal that then fails sends `PostToolUseFailure`, not `PostToolUse`. Stopping a background agent sends SIGTERM to its waiting hook at once. | Register `PostToolUseFailure`, too. |

## Working settings.json hook shape

```json
{ "hooks": {
  "SessionStart": [ { "hooks": [ { "type": "command", "command": "/abs/path/log-hook.sh" } ] } ],
  "PreToolUse":   [ { "matcher": "SendMessage", "hooks": [ { "type": "command", "command": "/abs/path/log-hook.sh" } ] } ]
} }
```
Same entry for UserPromptSubmit, PostToolUse, PermissionRequest, Notification, Stop, StopFailure, SessionEnd, CwdChanged, Elicitation. The hook receives the payload as JSON on **stdin**. Full file: `spike/claude/settings.json`.

## Payload fields (real names)

Common to all: `session_id`, `transcript_path`, `cwd`, `hook_event_name` (event name), mostly `prompt_id`, `scratchpad_dir`.
- SessionStart: `source` (`startup`|`resume`), `model`, `session_title` (the `--name`!).
- UserPromptSubmit: `prompt`, `permission_mode`.
- PreToolUse / PostToolUse: `tool_name`, `tool_input`, `tool_use_id`, `permission_mode`, `model`, `effort{level}`, `context_window{context_window_size}`; Post adds `tool_response`, `duration_ms`.
- PermissionRequest: `tool_name`, `tool_input`, `permission_suggestions[]` (no tool_use_id).
- Notification: `notification_type` (`permission_prompt`|`idle_prompt`), `message`.
- Stop: `last_assistant_message`, `stop_hook_active`, `background_tasks`, `session_crons`, `model`, `effort`, `context_window`.
- SessionEnd: `reason`.
- CwdChanged: `old_cwd`, `new_cwd`.

## Surprises for later tasks

- **Nested launch**: running claude from inside a Claude session worked once all of `CLAUDECODE`, `CLAUDE_PID`, `CLAUDE_EFFORT`, `CLAUDE_CODE_*` (and, here, `CMUX_*`) were unset (`env -u ...`). Launching without stripping was not tested. cthux must not inherit these either.
- `claude` on PATH can be a wrapper (here **cmux's shim**) that injects its own `--settings`/hooks; spike runs used the real binary `~/.local/bin/claude` with `CMUX_*` stripped. Multiple `--settings` merge fine, but cthux should invoke the real binary or expect wrapper hooks.
- With `defaultMode` `auto`, tool calls did not prompt; the spike passed `--permission-mode default` to provoke `PermissionRequest`. cthux must decide the permission mode explicitly.
- `claude -p` with `--allowedTools a,b "prompt"` fails ("prompt read as tool value"): put the prompt after `--`.
- `-p` waits 3s for stdin; redirect `</dev/null`.
- Hooks fire in `-p` sessions too (incl. SessionEnd), and a session's `session_title` appears only on SessionStart/UserPromptSubmit.
- A delivered cross-session message is a normal user turn: it moves an idle session to busy.
- Fixtures are as captured, except for `prompt` and the home folder. The ListAgents PostToolUse payload (lists the user's other sessions) was deliberately not saved as a fixture.
- Absolute path of the hook script is required in settings.json (put yours into `spike/claude/settings.json`).
