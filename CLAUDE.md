# cthux

A Mac app that keeps terminal sessions, mostly Claude Code, on a canvas. A Tauri/React app talks to a Rust service, `rlyehd`. Each session runs in its own small process, a holder, so it survives a restart of both.

- `crates/`: `rlyehd` (service), `cthux-holder` (one terminal session), `cthux-hook` (called by Claude's hooks), `cthux-proto` (what they say to each other, and file paths)
- `app/`: `ui/` (React), `src-tauri/` (Rust shell), `scripts/copy-sidecars.sh` (puts the service into the bundle)
- `docs/handbook`: the handbook for users. Every claim in it has a test. `e2e/`: those tests, the real UI in a browser against a real service (`crates/cthux-test-bridge`)
- `helpers/cthux-brief`: Swift, Apple's on-device model
- `docs/adr`: decisions and their reasons. `docs/spike`: measured facts (`*-facts.md`) and checklists to try a build (`*-checklist.md`)
- `scripts/`: the check, worktrees, signoff builds, releases
- `app/scripts/licenses.mjs`: the licences of everything in the app. It stops a build on a licence that nobody has looked at

GitHub Issues are the backlog: https://github.com/idesignz/cthux/issues

## Commands

- App: `npm --prefix app run build` (type check and bundle), `npm --prefix app test`
- Rust: `cargo build --workspace`, `cargo test -p <crate> <name>`
- Handbook: `npm --prefix e2e test`, `npm --prefix e2e run check` (claims without a test), `npm --prefix e2e run screenshots`
- Workflow scripts and hooks: `scripts/tests/workflow.test.sh`
- **Full check** before a PR: `scripts/check.sh`

Several sessions build on this Mac, so heavy cargo runs take a lock: `RUST_TEST_THREADS=4 lockf -k /private/tmp/cthux-check.lock cargo …`. `check.sh` and `signoff.sh` take it themselves; under `lockf` they would wait for themselves. A test that still fails with the lock and 4 threads is a real failure. Never raise a time limit to get to green.

## Working on an issue

1. **No work without an issue.** A request in the chat isn't one: if none covers it, `gh issue create` first. Then `git fetch origin` and `gh issue view <N>`. Stop and say so if it is assigned to someone else, or has a worktree (`git worktree list`) or an open PR that isn't yours. All sessions use the same GitHub account, so "assigned to you" can mean another session; go on if the user or your orchestrator gave you the issue.
2. **Assign yourself** before anything else: `gh issue edit <N> --add-assignee @me`.
3. **Make a worktree:** `scripts/worktree.sh new <N> <slug>`, and `cd` into the path it prints. Never work in the main checkout; other sessions use it. (The `after-merge` skill is the one exception.) If local `main` and `origin/main` have diverged, the script stops: ask.
4. **Choose the way:** a bug → `superpowers:systematic-debugging`. Anything else → `superpowers:brainstorming`, which decides whether a spec and a plan are needed. They aren't committed: see "Decisions, not plans".
5. **Test first** (`superpowers:test-driven-development`). If a chapter in `docs/handbook` describes what you change, change the chapter, its test and its screenshots in the same pull request (`docs/handbook/README.md`).
6. **Signoff** for every change the user can see or feel: `scripts/signoff.sh up`, then ask the user to try it, and name what to try. Green tests are not a signoff. Fix what they find and run `up` again; its sessions stay. A change nobody can see needs none.
7. **Open the PR** once they agree: push the branch, `gh pr create` with `Closes #<N>` in the body. Then try the merge: `git fetch origin && git merge --no-commit --no-ff origin/main`, and `git merge --abort`. Read both sides of a conflict, and ask when it isn't trivial.
8. **After the merge on GitHub:** the `after-merge` skill, right away.

### Decisions, not plans

Only decisions go into git, as ADRs in `docs/adr` (how: its `README.md`). Write one only if the choice is hard to reverse or somebody would miss the reason; it goes into the pull request that carries it out. Never rewrite an accepted one: supersede it.

Specs, plans and other working papers go into `.superpowers/specs` and `.superpowers/plans` of the worktree, which git ignores. This also holds where a skill says to save them in `docs/superpowers` or to commit them. Nothing in git may refer to them.

### main changes by pull request only

Never merge, rebase or commit into `main` locally, even if a skill offers it (as `superpowers:finishing-a-development-branch` does). If you can't push, ask. The user merges the PR; an orchestrator merges only if the user asked it to.

The hooks in `.githooks` enforce this; `scripts/worktree.sh new` turns them on. Never get past them (`core.hooksPath`, `--no-verify`), and never move `main` or `origin/main` by hand.

### With an orchestrator

You have one if your system prompt or the user says so. Without one, do all of the above yourself.

**The child** asks the user about design, branch, commits, push and PR. Only if its system prompt says that the orchestrator decides for the user, it asks the orchestrator instead. It makes no signoff build. When its work is done and checked, it reports its branch to the orchestrator as ready, with what to try, and waits.

**The orchestrator** reviews the branches and makes one signoff build of all that are ready: `scripts/signoff.sh up <branch>…`. It asks the user to try it. Problems go back to the child, and the build is made again. Once the user agrees, it tells the children to open their PRs. After each merge it runs the `after-merge` skill for the child; the child doesn't. The skill also closes the child.

## Signoff builds

`scripts/signoff.sh up` builds a debug app, `cthux gh-<N>`, that runs next to the installed cthux, with its own service, state folder and sessions in `~/.local/state/cthux-signoff/gh-<N>`. With branches, it merges them into a detached worktree first. `status` lists the builds; `destroy [gh-<N>]` ends one with its sessions and removes it. `up --update` also builds a higher version, which the build can really update itself to.

Installing a build into `~/Applications` and restarting the real cthux: only when the user says so, following "Updating the build" in `docs/spike/briefs-checklist.md`.

## Releases

`scripts/release.sh prepare <version>`, `build`, `publish`: see `docs/releases/README.md`. It always builds `origin/main`. The pull request of `prepare` needs no issue.

Run `publish`, and open or install a release build, only when the user says so: it is the real cthux, not one beside it.

## Safety

The user works in the installed cthux, and you may run inside it.

- Never signal or restart the user's `cthux`, `rlyehd` or holders, and never touch `~/.local/state/cthux`. No `pkill` or `killall` by name.
- Start a service by hand only with its own `CTHUX_HOME`. In a cthux session that variable points to the real one.
- Tests use no real `claude` and no real `gh`.
- Never use `/model` in a Claude you started for a test: it changes the user's default.

## Code

- A comment only gives a reason that the code can't show. If nobody would miss it, delete it.
- Do what the issue asks, no more. Other findings become issues.
- Look for how the code already does it before you invent a way.
- A red test gets fixed, whoever broke it. "It was red before" is no excuse.
