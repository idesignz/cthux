# Checklist: the signoff in the panel (#129)

What only a person can try, with a real Claude. The rest is in `docs/handbook/07-orchestrators.md`, with its tests. Claude sessions in the signoff build are real: use a scratch repository.

**Set up:** a new session `lead` with "Orchestrator" ticked, and an issue dropped on it, which makes a child.

- [ ] Type into the child: `Pretend you finished something. Register it for me to try, with three steps, one with a web address.` No permission dialog comes for `cthux ready`.
- [ ] Write a remark and press "Send back". The child starts on it. When it is done, it registers the work again.
- [ ] Press "Approve". The child takes it as your approval, for this work only. Try it in auto mode, too.
- [ ] Let `lead` register something and press "Approve": it takes the verdict, too.
- [ ] Send back a long remark, close to the limit of 1000 characters, and one with several lines. It arrives as one line **and is sent**, not left in the prompt.
- [ ] Does the panel cover something you need while you try the work? Look in full-size, too, where it lies over the mini-map.
