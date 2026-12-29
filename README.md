# cthux

A Mac app that puts your terminals and Claude Code sessions on one canvas. Each says whether it is working, idle or waiting for you.

![cthux with five sessions on its canvas. One of them needs an answer.](docs/handbook/images/arranged.png)

- **See which session needs you,** and answer it in a panel, without looking for its terminal.
- **Sessions keep running** when you quit cthux. Open it again, and they are where you left them.
- **Give GitHub issues to your sessions,** and follow them to the pull request.
- **Let one session lead others:** it hands out the work and answers their questions.

## Get it

**[Download cthux](https://github.com/idesignz/cthux/releases/latest/download/cthux.dmg)**, open the file and drag cthux to Applications.

You need a Mac with Apple silicon and macOS 26 or later. Claude sessions need [Claude Code](https://claude.com/claude-code), and issues need the [GitHub CLI](https://cli.github.com/).

The [handbook](https://cthux.app/handbook/) shows how everything works. Bugs and ideas go into the [issues](https://github.com/idesignz/cthux/issues).

## Build it yourself

You need Rust, Node.js and Xcode 26.

    npm --prefix app ci
    npm --prefix app run bundle

The app is then in `target/release/bundle/macos`. Move it to Applications before you open it.

`scripts/check.sh` runs all tests. `CLAUDE.md` says how the code is laid out and how changes are made; it is written for Claude, but true for people, too. `docs/superpowers` has the designs and plans behind the features.

## Licence

[MIT](LICENSE). What cthux contains from others, and under which licences, is in the app: `cthux.app/Contents/Resources/licenses.txt`.

cthux is an independent project. It isn't made or endorsed by Anthropic.
