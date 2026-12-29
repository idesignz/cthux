# Working on issues

In this chapter you give the GitHub issues of a project to your sessions, and follow what becomes of them. <!-- no claim -->

## See the project's issues

**Issues**, in the left menu, lists the open issues of the project that you work on. It is the GitHub repository in the workspace's folder. <!-- claim: issues.list -->

![The section Issues in the left menu, with five open issues. New website is unfolded and shows its two sub-issues; the session website-15 works on one of them](images/issue-list.png)

- An arrow in front of an issue says that it has sub-issues. Click it to show them, or to hide them again. <!-- claim: issues.subs -->
- **1/3** at the end of the line means that one of its three sub-issues is closed. <!-- claim: issues.progress -->
- Type a number or a word from the title into **Search number or title** to find an issue. <!-- claim: issues.search -->
- Click ⟳ to load the list again. <!-- claim: issues.refresh -->

cthux reads the issues with `gh`, GitHub's own program for the terminal. If it can't, the list says why: <!-- no claim -->

- **Install the GitHub CLI (gh) to see issues and pull requests.** `gh` is missing on your Mac. Once it is installed, click ⟳: cthux then reads both. <!-- claim: issues.no-gh -->
- **Run gh auth login in a terminal, then refresh.** `gh` doesn't know your GitHub account yet. <!-- claim: issues.signed-out -->
- **No GitHub repository in this folder.** The workspace's folder doesn't belong to a project on GitHub. <!-- claim: issues.no-repository -->

## Start on an issue

Drag an issue from the list onto a Claude session that is idle. cthux types `work on gh issue #12`, with the number of your issue, and sends it. <!-- claim: issues.drop -->

![The issue #12 is dragged over the card of the session fix-footer, which lights up](images/issue-drop.png)

The card now shows the issue. In the list, the issue says **in** and the name of the session; click the name to read the session's [brief](#read-a-brief). <!-- claim: issues.card, issues.who -->

Drag an issue onto an empty spot of the canvas to start a new Claude session for it. The session gets the name of the workspace and the number of the issue, such as `website-12`. <!-- claim: issues.drop-canvas -->

If the issue has open sub-issues, Claude doesn't start working. It is asked to read them, to suggest how to split them across sessions, and to wait for you. <!-- claim: issues.drop-parent -->

Press Esc while you drag to change your mind. <!-- claim: issues.drop-esc -->

### When a session can't take it

Then cthux types nothing, and a dialog says why: <!-- no claim -->

- The session works on another issue already. Choose **New child session** to start a session below it, or **Switch to #12** to let it change to the new issue. <!-- claim: issues.has-issue, issues.has-issue-switch -->
- The session is working. Drop the issue again when it's done. <!-- claim: issues.busy -->
- The session waits for your answer. Click **Answer** to give it. <!-- claim: issues.asks -->
- You typed something there and didn't send it. **Send anyway** sends it together with the issue. <!-- claim: issues.unsent -->
- No Claude runs in the session. <!-- claim: issues.no-ai -->

## Without dragging

cthux also notices by itself what a session works on: <!-- no claim -->

- You tell Claude to `work on #12`. <!-- claim: issues.phrase -->
- Claude works in a folder inside the workspace's folder that is named for the issue, such as `gh-12-footer`. <!-- claim: issues.folder -->

If you only mention an issue, cthux isn't sure. The brief then asks, for example, **Mentions #12. Link it?** Click **link** if the session works on it, or **dismiss** if it doesn't. <!-- claim: issues.suggest, issues.dismiss -->

If the session has an open issue and you tell it to work on another one, the card shows `→ #12?`, and the brief asks **Now on #12?** Click **switch** to change to it. <!-- claim: issues.suggest-switch -->

Click **unlink** in the brief if the session has nothing to do with its issue any more. The session keeps running. <!-- claim: issues.unlink -->

## Read a brief

The brief tells you where a session stands, without reading through its terminal. Click ⓘ on the session's card to open it, and **close** to put it away. <!-- claim: briefs.open --> In the grid, ⓘ is above each terminal. <!-- claim: briefs.grid -->

![The brief of fix-footer: what it needs from you, what the issue is about, its last report and what it said so far](images/brief.png)

| Part | What it says |
|---|---|
| **Needs you** | What the session asks, word for word, with the choices. Click **Answer** to open its panel. <!-- claim: briefs.needs-you --> |
| **What it's about** | The issue in one or two sentences. <!-- claim: briefs.about --> |
| **Sessions** | The sessions below this one. Click one to read its brief. <!-- claim: briefs.sessions --> |
| **Now** | The end of the last report. **show all** shows the whole report. <!-- claim: briefs.now, briefs.show-all --> |
| **So far** | The first sentence of each report, the newest first. <!-- claim: briefs.so-far --> |

The number at the top opens the issue in your browser. <!-- claim: briefs.link -->

You can read a brief while you type in the terminal of another session: the keyboard stays there. <!-- claim: briefs.keyboard -->

### Who writes it

**What it's about** is written by an AI. Press ⌘, to open the settings, and choose one under **Briefs**: <!-- claim: briefs.writer -->

- **Apple** writes on your Mac, for free. <!-- untested: Apple's model only runs on a Mac with Apple Intelligence turned on; try it before a release -->
- **Claude** also sums up the reports: **Done** and **Next** then take the place of **So far**. <!-- claim: briefs.done --> The texts go to Anthropic, and each brief costs a little. <!-- untested: only the real Claude sends and costs something -->

If Apple Intelligence is off, the brief says so in this place. Click **open System Settings** there, or **choose Claude instead**. Once it is on, cthux writes what is missing. <!-- claim: briefs.apple-off -->

To turn it on: <!-- no claim -->

1. In System Settings, open **Apple Intelligence & Siri** and turn on Apple Intelligence. <!-- untested: only macOS has this switch; try it before a release -->
2. Wait until macOS has loaded the model. This can take a while. <!-- untested: only macOS loads it; try it before a release -->

## Follow the pull request

When Claude creates a pull request, its number appears on the session's card, such as **PR #21**. Click it to open the pull request in your browser. The number is also in the header of the open terminal, and full-size. <!-- claim: pr.card, pr.open, pr.header -->

![The card of fix-footer with its issue and, at the right, PR #21](images/pull-request.png)

If you create it yourself, cthux finds it by the branch that the session's folder is on. <!-- claim: pr.branch -->

The button also says when a pull request is a **draft**, **merged** or **closed**. <!-- claim: pr.states --> cthux asks GitHub again and again, also while the session does nothing. <!-- claim: pr.looks -->

While you work in another app, cthux sends you a notification when a pull request is merged. <!-- claim: pr.merged-notice -->
