# Writing the handbook

The handbook is for people who don't know cthux. It is also a safety net: every claim in it has a test, and `scripts/check.sh` fails without one. Why it is made like this: `docs/superpowers/specs/2026-12-25-handbook-design.md`.

A change to what a chapter describes changes the chapter, its test and its pictures in the same pull request.

## Chapters

- A chapter is `NN-<topic>.md`, linked in `index.md`. It follows what the reader wants to do, step by step.
- Plain English. UI texts exact and in **bold**, as cthux shows them.
- Only what works today. A bug you find becomes an issue, and the chapter leaves it out.
- Example data is made up and neutral: no real names, projects or folders. Folders in pictures start with `~`.

## Marks

Every paragraph, list item and table row says in a comment how it is proven:

| Mark | For |
|---|---|
| `<!-- claim: session.agent -->` | A test names this ID. More than one: `a.b, a.c`. |
| `<!-- untested: only macOS can show it -->` | No test can reach it. Say why. "Not written yet" is no reason: then the sentence waits. |
| `<!-- no claim -->` | It says nothing about what cthux does. |

An ID is `area.fact` and is defined once. It stays when the wording changes. Two facts in one block are two IDs. Headings, pictures and code blocks need no mark. `index.md` is checked, too; this file isn't.

## Tests

- The tests of a chapter are in `e2e/handbook/NN-<topic>.spec.ts`. A test names its claims at the end of its title: `test("Claude or a shell [session.agent]", …)`.
- Do what the reader does, with the mouse and the keyboard. `cthux.invoke` only sets the scene.
- Assert the effect that the sentence promises, and each UI text it quotes. Turn the expectation wrong once and see the test fail: the check can't tell whether a test proves its sentence.
- The app is the real one, with a real service and real shells. `claude` and `gh` are stand-ins: `claude("fix-login").asks(…)` plays Claude's part.
- A UI test (`[session.agent]` at the end of its title) or a Rust test (`/// claim: session.agent` above `#[test]`) can prove a claim, too, where it is the better place. A test that is skipped or expected to fail proves nothing.

## Pictures

- `capture(page, "session-card")` in a test takes `images/session-card.png`. Describe the picture in its alt text.
- Later runs compare with the saved picture and fail if it changed. Look at every new one before you commit it.
- Fonts come with macOS, so pictures are only compared on the versions in `images/taken-with.json`. After an update of macOS or Playwright, retake all in a pull request of their own.
- While the screen is locked, WebKit gets no mouse from macOS. The tests then run in Chromium, compare no pictures, and say so at the end. Before a pull request, run them once with the screen unlocked.
- A Claude session's terminal shows short neutral text. It doesn't imitate Claude Code.

## Commands

    npm --prefix e2e test                                tests and pictures
    npm --prefix e2e test -- e2e/handbook/01                 one chapter
    npm --prefix e2e run check                           claims without a test (-- --list: all that is untested)
    npm --prefix e2e run screenshots                     retake the pictures that changed
    CHAPTER=01 npm --prefix e2e run screenshots          of one chapter
    npm --prefix e2e run site                            the start page and the handbook, in e2e/site/out, to look at
    npm --prefix e2e run site -- "Name <address>"        the same as published, with counting and the privacy page.
                                                         Open them as files: from a local web server, visits really count
    scripts/publish-handbook.sh                          publishes both, as on origin/main, at cthux.app

The tests need `npm --prefix app run build` and the Rust programs. `scripts/check.sh` builds both.
