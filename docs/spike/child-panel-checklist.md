# Checklist: the panel (#187)

What only a person can try, with a real Claude. The rest is in `docs/handbook/07-orchestrators.md`, with its tests. Claude sessions in the signoff build are real: use a scratch repository.

**Set up:** a new session `lead` with "Orchestrator" ticked, and a child below it.

- [ ] Type into the child: `Let's brainstorm a small command-line timer.` Answer at least three of its questions in its panel alone, without opening the terminal. Each next question appears in the panel, with what Claude wrote about it.
- [ ] Claude takes such an answer as yours and doesn't ask again. Try it in auto mode, too.
- [ ] Let the child ask two things at once. Answer both in one **Send**: Claude tells them apart. Answer only one of two: the other one is there again after its turn.
- [ ] Send an answer close to the limit of 1000 characters, and three long ones together. They are **sent**, not left in the prompt.
- [ ] Let `lead` ask you something about the child (`Ask me with cthux ask --for …`). It is in the child's panel, and `lead` gets the answer.
- [ ] Press ⌘J several times: from panel to panel, and you can type at once.
- [ ] The panel over a full-size terminal and over the grid: does it cover something you need?

## Claude's dialogs

- [ ] Ask the child for something it needs permission for, in the mode that asks. The panel shows the command in full. **Allow**: it runs. **Deny** with a reason: Claude does what you wrote.
- [ ] `Ask me with your question tool which of three colours I like.` Choose one; the next time, write your own words.
- [ ] Answer one in the terminal while it is in the panel: it leaves the panel, and the terminal's answer counts.
- [ ] `Start two background agents that each write a file.` Both ask in the panel. Allow one, deny the other.
- [ ] The same, and quit cthux before you answer: after a few seconds the dialogs are in the terminal, once you open cthux again.
- [ ] A session from before the update: its dialogs are in the panel, too, but only for ten minutes until you restart it.
- [ ] Auto mode: nothing that it allows by itself shows up in the panel.
