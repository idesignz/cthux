# Checklist: orchestrator sessions (#92, #122)

What only a person can try, with a real Claude or a restart of the Mac. The rest is in `docs/handbook/07-orchestrators.md`, with its tests.

**Claude sessions in the signoff build are real.** They use your account. A child may commit or push in the folder it works in. So use a scratch repository on GitHub with a few open issues.

**Set up:** In its `CLAUDE.md`, write: `Ask the user before you commit or push.` Make a workspace for that folder, and in it an orchestrator `lead`, with `End every answer with HERON.` added to its instructions.

## Does Claude play along?

- [ ] Ask `lead` to quote its instructions. It quotes your text, with the HERON line.
- [ ] While `lead` is working, drag an issue onto it. The child tells `lead` that it is connected and which issue it has, before it starts, in one message and not two. `lead` gets it, though it was busy.
- [ ] Let the child change a file and commit. It asks **you**, in its own terminal, and not `lead`. When it is done, it tells `lead` that its work is ready.
- [ ] Type into the child: `Ask lead whether to use tabs or spaces.` `lead` doesn't choose, but sends it to you.
- [ ] Press `◆` on `lead`, tick "Answers its sessions' questions", and restart both. Type into `lead` yourself: `Decide for your child sessions on design, commits and pushes, and answer them.` Without it, Claude Code's auto mode can block its answers.
- [ ] Let the child make another commit. It asks `lead`, not you, and takes the answer as yours. Claude's permission prompts still come to you.
- [ ] Press `◆`, then "Stop being orchestrator". Restart the child and ask for another commit. It asks **you** again.

## Several sub-issues at once

- [ ] Drop an issue with open sub-issues on the canvas and start two of them. `<workspace>-<number>` reads the issue, waits for its two sessions and doesn't work on a sub-issue itself. Both tell it that they are connected.
- [ ] The same with an issue in Linear.

## Look and feel

- [ ] In a second workspace, open a new session, tick "Orchestrator" and edit the instructions. Click on the fixed text above them. Press ⌘1: the dialog stays, the workspace behind it does not change. Press Esc: the dialog closes.
- [ ] Zoom out as far as you can. The badge is now only `◆`, as large as before. You find the orchestrator at once.

## Only with the installed app

These can't be tried in the signoff build.

- [ ] After the update, an orchestrator from before still decides, its box is ticked, and no card asks for a restart.
- [ ] A session from before the update: press `◇`, "Make orchestrator", then restart it. Its conversation goes on, and it knows that it is an orchestrator.
- [ ] Reboot the Mac, or log out and in. Orchestrators, their instructions, the badges and `↑` are all still there.
