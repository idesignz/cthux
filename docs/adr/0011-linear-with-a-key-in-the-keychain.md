# 11. Linear per workspace, with a key in the Keychain

**Status:** Accepted, 2026-12-29

## Context

Some projects are planned in Linear, with their code on GitHub or elsewhere. A folder doesn't tell its Linear team, as its git remote tells the GitHub repository. And Linear has no program like `gh` that the user is signed in to already, so cthux needs access of its own.

## Decision

The issue tracker is chosen per workspace: GitHub by the folder's repository, or a Linear team that the user picks. Pull requests are followed on GitHub, whatever the tracker.

The user enters a personal API key once. Only `rlyehd` has it: it keeps it in the macOS Keychain, reads with it, and gives it to nobody, not even back to the app. macOS's own `curl` sends the requests and gets the key on its standard input.

Another source for a workspace makes its sessions forget their issues.

Turned down:

- Claude's own connection to Linear: slow, costs money for each list, and needs a session.
- Signing in with OAuth: needs an app registered with Linear, and a way back from the browser.
- A key in a file or a variable: every program of the user could read it.
- `/usr/bin/security` for the Keychain: macOS would then give the key to every program that calls it.
- Guessing the team from branches: a wrong guess shows the wrong issues without a word.
- A file in the repository that names the team: possible later (#76).

## Consequences

- That cthux never sees a token (0005) holds for GitHub only.
- An organisation can forbid its members such keys. Then there is no Linear in cthux.
- The key belongs to a state folder, so a signoff build asks for its own.
- Linear limits what a key may ask in an hour. A list must not ask for the sub-issues of each issue; they are counted by a query of their own.
- A key works for one organisation. Several at once would need a key per workspace.
