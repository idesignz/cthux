# Checklist: the pull request on the card (#1)

What the button says and does is in [Working on issues](../handbook/06-issues.md), and tested there. This list keeps what only a person can try, with the real Claude and GitHub.

Try this in the signoff build. Claude sessions in it are real: use a scratch repository on GitHub.

- [ ] Let a session change a file on a branch and create a pull request. `PR #N` appears on its card within seconds.
- [ ] Create one by hand for the branch of a session's worktree. It appears within two minutes.
- [ ] Merge one on github.com while the session is idle and another app is in front. Within two minutes the card says `PR #N merged`, and there is one notification.
- [ ] Remove the worktree and the branch, and restart the build: it still says so.
- [ ] An orchestrator doesn't show its sessions' pull requests.
- [ ] On a card with a long issue title, the title gets shorter, and the button stays whole.
