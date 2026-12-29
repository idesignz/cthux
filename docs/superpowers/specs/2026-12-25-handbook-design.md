# cthux handbook: every claim has a test — Design

**Date:** 2026-12-25 · **Status:** approved by the user, 2026-12-25 · **Issue:** #141

**(user)** marks what the user decided or asked for. Everything else is a default they can still change.

## Intent

cthux will be open source and downloadable (user). It needs a handbook for people who don't know it, and the same handbook should be the safety net against regressions: every claim in it has a proper test (user). The model is another project's handbook, in which each chapter is paired with a Playwright spec that also takes its screenshots (user). There, nothing notices a sentence without a test, the specs run only at a release, and old screenshots stay. This design closes those three gaps.

**Goals**
- Task-based chapters with screenshots, for new users.
- Every claim names a test, or says why it can't have one. The full check fails otherwise.
- The tests run in `scripts/check.sh`, so before every pull request.
- Screenshots come from the tests, and an outdated one is noticed.

**Non-goals:** licence, README, signing, notarizing, the download itself, a website, and checking the repository for private information (a project of its own, after this one); a developer handbook; translations; testing the native Mac window; replacing the existing Rust and UI tests.

**Anti-goals:** a test that names a claim without proving it; tests that fail now and then; anything that touches the user's running cthux; text written only to please the checker.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **1 ✔** | **The real UI in a test browser, with a real, separate service** (user) | Covers saving, restarting and typing. Needs a small test-only program, and is slower than 2. |
| 2 | The real UI with a simulated service | Fastest, but the simulation can differ from the service: a claim could pass while cthux is broken. |
| 3 | The real app window, through macOS accessibility | Closest to the user, with notifications. Slow, takes over the screen, fragile on the canvas. |

## Design

### 1. The parts

```
Playwright (WebKit)                 test bridge (Rust)            separate CTHUX_HOME in /tmp
┌───────────────────────┐  WebSocket ┌───────────────┐  sockets  ┌──────────────────────────┐
│ app/dist, unchanged,  │◀──────────▶│ RlyehClient   │◀─────────▶│ rlyehd, holders, hook    │
│ with a stand-in for   │            │ term_bridge   │           │ stub claude, stub gh     │
│ Tauri's `invoke`      │            └───────────────┘           │ its own HOME and ZDOTDIR │
└───────────────────────┘                                        └──────────────────────────┘
```

- **The UI** is the normal production bundle. The page gets a stand-in for Tauri's IPC before it loads (`window.__TAURI_INTERNALS__`, and `window.Notification`, which Tauri replaces in the app), so the UI's code doesn't change for the tests.
- **The test bridge** is a program that is never bundled into the app. It runs the app's own Tauri commands from `app/src-tauri/src/lib.rs`, without a window, and only passes messages on. So a new command needs no change there. Setting up the commands moves into a function that the app and the bridge both call.
- **What only macOS can do** is recorded instead of done: opening a link, the clipboard, a notification, the folder picker (which returns a folder the test chose). A test can prove that cthux asks for a notification with a certain text, not that macOS shows it.
- **One service per test**, with a fresh state folder. Stub `claude` and `gh` play a scripted part: ask a question, finish, send a message, list issues. The stub `claude` reports through the real `cthux-hook`. The stubs and set-up in `crates/rlyehd/tests` are the ones to build on, but a `claude` that plays a part is mostly new work: today's stubs hardly call the hook.

### 2. Safety

- The bridge refuses to start without a `CTHUX_HOME`, or with one that isn't a new folder below `/tmp`. The test run starts the bridge with an empty environment plus a fixed list of variables, so that a run inside cthux can't reach the real service. This has to happen there: `RlyehClient` passes its own environment on to `rlyehd`. The bridge checks it again and refuses to start if it finds a `CTHUX_` variable it doesn't know.
- It listens on 127.0.0.1 only and demands a random token per run: whoever can talk to it can type into a shell.
- Every process it ends is one it started. Nothing is ended by name.

### 3. Chapters and claims

Chapters are English Markdown in `docs/handbook/NN-<topic>.md`, with images in `docs/handbook/images/` and an `index.md`. They read well on GitHub as they are.

```markdown
Click a session in the left menu. Its terminal opens and takes your
typing. <!-- claim: sessions.jump -->

macOS shows a notification. <!-- untested: only macOS can show it; checklist 3 -->
```

- Every paragraph, list item and table row carries one or more `claim` marks, an `untested` mark with a reason, or `<!-- no claim -->` for text that states nothing about cthux, such as a transition. Headings, image lines and code blocks need none.
- A block that states two things has two IDs. An ID is `<area>.<fact>`, is defined once, and doesn't change when the wording does.
- `untested` is only for what a test can't reach. "Not written yet" isn't a reason: then the sentence waits.
- UI texts are quoted exactly and in bold.

### 4. Tests

- Playwright specs are in `e2e/handbook/NN-<topic>.spec.ts`, one per chapter. A test names its claims in its title: `test("jump to a session [sessions.jump]", …)`.
- A Rust or UI test can prove a claim too, where it is the better place, such as for behaviour after a Mac restart. A UI test uses its title in the same way; a Rust test has `/// claim: <id>` directly above its `#[test]`.
- A test asserts the effect that the sentence promises, and the quoted UI text. If a claim is proven only by clicking without an assertion, the review sends it back.

### 5. The checker

A script without a browser, itself tested, that fails on:

- a block without a mark, an `untested` without a reason, an ID defined twice
- a claim that no test names, and a test that names an unknown claim
- a claim whose only tests are skipped or ignored
- a chapter without a spec or missing in `index.md`, and the reverse
- an image that is missing, unused, or not taken by the chapter's spec

It lists all `untested` claims with their reasons, which is the list to try by hand before a release. It can't judge whether a test really proves its sentence. That stays a question for the review of each pull request.

### 6. Screenshots

- `capture(page, "<slug>")` in a spec marks where a screenshot is taken. One command retakes all, or those of one chapter.
- An ordinary run takes them too, compares them with the saved ones, and fails if they clearly differ. Moving parts stand still and times are fixed, or they are masked.
- Fonts come from macOS, so saved images only match on a similar Mac. The macOS and WebKit versions they were taken with are saved next to them. On another version, the run only checks that every screenshot can be taken, and says that it compared nothing. After an update of macOS or Playwright, all are retaken in a pull request of their own. (my call)
- A Claude session's terminal shows short neutral text, such as "Claude is working on the footer" (user). It doesn't imitate Claude Code's screen, and the handbook says that it is an example.
- Example data is made up and neutral: no real names, projects or paths.

### 7. In the workflow

- `scripts/check.sh` runs the checker with the scripts and the handbook tests as a further part. They wait for this checkout's app build and Rust tests. Building the bridge takes the build lock; running the tests doesn't, so other sessions aren't held up. (my call)
- If Playwright's WebKit is missing, the check installs it, and fails if that doesn't work. It never skips the tests. (my call)
- The target is at most three minutes more for the full check with all chapters. If it takes longer, tests share a service where they don't affect each other, before anything is left out.
- `CLAUDE.md` gets the rule: a change to behaviour that a chapter describes changes the chapter, its test and its screenshots in the same pull request. The writing rules are in one place, `docs/handbook/README.md`.
- A bug found while writing a chapter becomes its own issue, as usual. The chapter doesn't describe the broken behaviour.

### 8. Order

**This issue:** the bridge, the stand-in, the stubs, the checker, screenshots, the workflow rules, and two chapters that prove it all:

1. **Your first session:** a workspace, a new session, its terminal.
2. **Finding your sessions:** the session list, states, "needs you", full-size.

They leave out the canvas animations, which belong to the canvas chapter.

**Then one issue per chapter:** the canvas and child sessions; issues and briefs; messages between sessions; orchestrators, questions and signoff; restarts and what survives; settings and keyboard shortcuts; the terminal. The checklists in `docs/spike` supply the first claims. A checklist goes once a chapter covers it, except for what only a person can try.

**Installing cthux** gets its chapter with the release project, as there is no download yet.

## Success

- Deleting a claim's test, or adding a sentence without a mark, fails `scripts/check.sh`.
- Breaking the behaviour behind a claim in either pilot chapter fails its test.
- Twenty runs of the handbook tests in a row are green, also while another session builds.
- Someone who has never seen cthux can start and find a session with the two chapters alone.

## Left to the builder

The bridge's message format and where its code lives; the names of files and scripts not given here; how the stubs are scripted; the number of parallel tests; how much a screenshot may differ; the language of the checker.

## Risks

- **Playwright's WebKit isn't exactly the Mac's web view.** Fonts and shortcuts can differ slightly. The signoff build stays the last word on look and feel.
- **WebKit gets no mouse while the screen is locked.** macOS does that. The tests then run in Chromium, compare no pictures, and say so. (found while building)
- **The stand-in relies on Tauri's internals,** which an update can change. The first test then fails at once, and only the stand-in has to follow.
- **Stub Claude isn't Claude.** A change in Claude's hooks isn't noticed here, as in today's tests.
