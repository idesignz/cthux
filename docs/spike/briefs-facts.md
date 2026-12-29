# Facts for issues and briefs (Plan 6, Task 1; 2026-12-23)

macOS 26.7.3, Apple M5 Pro, Claude Code as installed, `gh` 2.106.1. The programs and raw output were in a scratchpad and aren't kept.

| Fact | Result | Consequence |
|---|---|---|
| Apple's model from a launchd job | **YES.** A temporary `gui/$UID` LaunchAgent (`ProcessType` Interactive, as rlyehd's) started a script that ran a Swift helper 10 times in a row: 10 of 10 answered, 1.9–3.8 s each. Not tested: a locked screen. | rlyehd runs the helper itself. The fallback in design §8.3 isn't needed. |
| `gh` from the same job | **YES.** The job's own `PATH` is `/usr/bin:/bin:/usr/sbin:/sbin`. `zsh -l -i -c` gives the user's, with `/opt/homebrew/bin` and `~/.local/bin`. `gh api graphql` then works with no keychain prompt. | Take `PATH` from the login shell. |
| `gh`'s errors | A pull request's number in `issue(number:)`: exit 1, stdout has `"issue":null` and `"type":"NOT_FOUND"`. Signed out: exit 4. | As planned in Task 3. |
| Typing into Claude | **YES.** Text as one `Input` frame, 100 ms pause, `\r` as a second frame, from a second client while another was attached. Plain text, no bracketed paste. A 190-character line arrives whole. | `type_and_send`: text, 100 ms, `\r`. |
| Typing while Claude works | It's taken. `UserPromptSubmit` fires within a second, in the middle of the turn, and Claude answers it in the same turn: 2 `Stop`s for 3 prompts. | A prompt isn't always followed by its own `Stop`. |
| A question with choices | `PermissionRequest` with `tool_name` `AskUserQuestion`; `tool_input.questions[]` has `question`, `header`, `options[]{label, description}`, `multiSelect`. Fires at once, state goes to "needs you". Fixture: `PermissionRequest-AskUserQuestion.json`. | Questions come word for word from this hook. |
| `background_tasks` in `Stop` | Lists background shells (`"type": "shell"`, with `command`) and background agents (`"type": "subagent"`, with `agent_type`), both `"status": "running"`. Fixture: `Stop-background_tasks.json`. | Only a task that isn't a shell may still have a dialog open, so only then a `Stop` leaves `asking` unknown. |
| Claude's own notices | A background command that finishes fires `UserPromptSubmit` with a prompt that starts with `<task-notification>`. Fixture: `UserPromptSubmit-task-notification.json`. A finished background agent fires none, only the `Stop` of the turn that follows. | A prompt that starts with such a tag isn't the user's, so it says nothing about the task. |
| `claude -p` with `--system-prompt` and `--json-schema` | Works. 6–9 s, about $0.0012–0.0015 per brief with up to 9,000 characters of reports. | As planned in Task 4. |

## Quality on real sessions

Five past sessions of another project, only their end-of-turn messages, cut as the plan says (the newest that fit 9,000 characters). Read with the user's OK.

| Writer and job | Result |
|---|---|
| Apple, About (3 issues) | Right. The length guide is ignored when it says "at most 2 sentences" (3–5 come back). "One sentence of at most 25 words" is kept. |
| Apple, Done from all reports | **Not good enough.** Of 30 points, 4 were wrong (planned steps shown as done, a bug "fixed" that the report says didn't exist), 8 were repeats, and two sessions missed their main result. |
| Apple, one line per report | **Worse.** About 7 of 27 lines were wrong, mostly "merged" or "closed" for a pull request that was only open. |
| Haiku, Done and Next | Good, no wrong point found. Points are long (up to 60 words) and need a limit. |
| No AI: the first sentence of each report | Claude opens its reports with the result (such as "The first part is merged and cleaned up."). Of 27, 1 says nothing useful alone, none is wrong, since it's a quote. |

A session often starts with a question like "what's a good next issue?", so the prompt names no issue. The worktree folder (design §7.3, source 4) is what links those sessions.
