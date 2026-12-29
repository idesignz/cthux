# Decisions

Why cthux is built the way it is. One file per decision, `NNNN-title.md`, numbered in order.

- **Write one** only if the choice is hard to reverse, or if somebody would miss the reason later. Most changes need none.
- **One page:** a status with the date, then Context, Decision and Consequences. Name what was turned down, and why.
- **An accepted one doesn't change.** A new decision gets a new file, and the old one's status becomes "Superseded by" with a link.
- **No specs and no plans in git.** They stay in `.superpowers/`, which git ignores.

0001 to 0010 were written on 2026-12-29 from the designs of that time. Those are in the history: `git show 5cca898:docs/superpowers/specs/<file>`.
