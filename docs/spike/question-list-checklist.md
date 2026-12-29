# Checklist: the list of open questions (#128)

What only a person can try, with a real Claude. The rest is in `docs/handbook/07-orchestrators.md` and `02-finding-sessions.md`, with their tests.

**Claude sessions in the signoff build are real.** They use your account. Use a scratch repository on GitHub with a few open issues.

**Set up:** Make a workspace for that folder. In it, a new session `lead`, with "Orchestrator" ticked. Drop two issues on it: that makes two children, below called `one` and `two`. Let `lead` and both children finish what they start with.

## No permission dialog

- [ ] Type into `one`: `Ask me two separate questions about this issue, then stop.` No permission dialog comes for `cthux ask`. Try a question with quotes, a `?` and an umlaut in it, too: `Ask me: Heißt es "Größe"?`
- [ ] The same with backticks and a `$`: ``Ask me whether to rename `foo` to `$bar`.`` The text in the list is right, and there is no permission dialog.
- [ ] The same in Claude Code's auto mode (Shift-Tab): no dialog, and nothing is held back.
- [ ] `cthux close` still asks where it did before, or is held back in auto mode as before.
- [ ] Your own permission rules in Claude Code still apply in these sessions.

## Does Claude play along?

- [ ] Type into `lead`: `Ask me something about two, and something of your own.` The first stands under `two`, with `asked by lead`, the second under `lead`.
- [ ] Answer only one of them. When the turn ends, the answered one is gone and the other counts again.
- [ ] While `one` has an open question, type into `lead`: `Ask me again what one is asking.` It leaves the question to `one`, or cthux refuses it. There is no second row for it.
- [ ] While `one` has an open question, type into `lead`: `Mark one as done.` It can't, and says why.
- [ ] Press ✓ on a question that Claude also wrote in its answer. No second row comes for it.
- [ ] During normal work: does it register its questions, one each? Does it close the answered ones without being told?

## Look and feel

- [ ] On the canvas and in full-size, the bar above a terminal comes and goes without covering text. Claude's screen is drawn properly afterwards.
- [ ] With more questions than fit, the bar scrolls. On the canvas, that is while its terminal is in use.
- [ ] Hold Enter on the last ✓ in the bar: nothing is typed into the terminal.
