# Working on issues

In this chapter you give the issues of a project to your sessions, and follow what becomes of them. The issues come from GitHub, or from [a team in Linear](#use-linear-instead-of-github). <!-- no claim -->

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

## Use Linear instead of GitHub

If your team plans its work in Linear, a workspace can show the issues of a Linear team instead. You connect cthux to Linear once, and then choose a team for each workspace. <!-- no claim -->

### Connect Linear

1. In Linear, open **Settings**, then **Security & access** under your account, and create an API key. The permission **Read** is enough. If you can't create one, ask an admin of your organisation: they can turn this off for members. <!-- untested: only Linear has this page; try it before a release -->
2. In cthux, press ⌘, to open the settings, and paste the key into the field **API key** beside **Linear**. <!-- claim: linear.field -->
3. Click **Connect**. cthux asks Linear whether the key works, and then shows your name and your organisation. <!-- claim: linear.connect -->

![The part Linear of the settings: Connected as Robin Example, Example](images/linear-settings.png)

cthux keeps the key in your Mac's keychain and only reads with it. It never changes anything in Linear; your sessions do that, if you tell them to. <!-- untested: only the real Mac has the keychain, and only Linear sees what is sent; try it before a release -->

### Choose the team

1. Select the workspace. The button beside **Issues** says **GitHub**. Click it. <!-- claim: linear.choose --> If the folder has no GitHub repository, you can also click **Use Linear…** below. <!-- claim: linear.use -->
2. Choose **Linear**, and then the team. <!-- claim: linear.choose-team -->
3. Click **Save**. The list now shows the team's open issues, and the button says **Linear** and the short name of the team. <!-- claim: linear.list -->

![The dialog Issues of Website with Linear and the team WEB · Website chosen](images/linear-source.png)

cthux remembers the team of each workspace. To go back to GitHub, or to another team, click the button again. Sessions that have an issue then lose the link to it, but keep running. <!-- claim: linear.kept, linear.change -->

### What is different

![The section Issues with the issues of the Linear team WEB; each shows its status below its number, and the first one has a dot, as it is yours](images/linear-list.png)

- Issues that are assigned to you come first and have a dot. <!-- claim: linear.mine -->
- Below its number, each issue shows its status in Linear, such as **Todo**. If there is no room for all of it, point at it to read the rest. <!-- claim: linear.status -->
- When you drop an issue on a session, cthux types `work on linear issue WEB-12`. <!-- claim: linear.drop -->
- A session that you start by dropping an issue onto the canvas is named for the issue, such as `web-12`. <!-- claim: linear.drop-canvas -->
- The dialog for [several sub-issues](#start-several-sub-issues-at-once) shows the status of each, and leaves out those of other teams. <!-- claim: linear.subs -->
- cthux notices `work on WEB-12`, and a folder that is named for the issue, such as `web-12-footer`. <!-- claim: linear.phrase, linear.folder --> If you only mention an issue, write it in capitals: `web-12` could also be the session. <!-- claim: linear.mention, linear.small -->
- Pull requests are still followed on GitHub. cthux doesn't know merge requests on GitLab. <!-- claim: linear.pulls -->

Everything else in this chapter works the same. If Claude writes your [briefs](#who-writes-it), the texts of the issues go to Anthropic. <!-- no claim -->

### If the list stays empty

- **Connect Linear in Settings to see issues.** There is no key. Click **Open settings** below. <!-- claim: linear.no-key -->
- **Linear doesn't accept the key any more. Enter a new one in Settings.** The key was deleted in Linear, or has expired. <!-- claim: linear.refused -->
- **Linear doesn't show this team to you. Choose another one.** The key is from another organisation or only for other teams, or the team is gone. <!-- claim: linear.team-gone -->
- **macOS didn't give cthux the Linear key. Refresh to try again.** Your Mac asked whether cthux may use the key, and nobody allowed it. Click ⟳ and allow it. <!-- claim: linear.denied -->

## Start on an issue

Drag an issue from the list onto a Claude session that is idle. cthux types `work on gh issue #12`, with the number of your issue, and sends it. <!-- claim: issues.drop -->

![The issue #12 is dragged over the card of the session fix-footer, which lights up](images/issue-drop.png)

The card now shows the issue. In the list, the issue says **in** and the name of the session; click the name to read the session's [brief](#read-a-brief). <!-- claim: issues.card, issues.who -->

Drag an issue onto an empty spot of the canvas to start a new Claude session for it. The session gets the name of the workspace and the number of the issue, such as `website-12`. <!-- claim: issues.drop-canvas -->

If you drop an issue with open sub-issues on a session, Claude doesn't start working. It is asked to read them, to suggest how to split them across sessions, and to wait for you. <!-- claim: issues.drop-parent -->

Press Esc while you drag to change your mind. <!-- claim: issues.drop-esc -->

### Start several sub-issues at once

Drag an issue with open sub-issues onto an empty spot of the canvas, or onto an [orchestrator](07-orchestrators.md). A dialog lists its open sub-issues. <!-- claim: issues.subs-dialog -->

![The dialog Start sub-issues of #11, with three sub-issues and what each is about. The first one is ticked, and website-16 works on the second one](images/sub-issues.png)

1. Read what each one is about. It is written while you look, by the AI that [writes your briefs](#who-writes-it). If it can't be written, you see the first sentence of the issue. <!-- claim: issues.subs-about, issues.subs-first-sentence -->
2. Tick those that you want to start, or **Select all**. One that a session works on already can't be ticked. <!-- claim: issues.subs-choose, issues.subs-taken -->
3. Click **Start 2 sessions**, with the number of those you ticked. <!-- claim: issues.subs-start -->

cthux makes an orchestrator for the issue, such as `website-11`, and below it a session for each sub-issue that you ticked. <!-- claim: issues.subs-lead --> If you dropped the issue on an orchestrator, they go below that one. <!-- claim: issues.subs-onto -->

To start more of them later, drop the issue on the canvas again. The new sessions go below the same orchestrator. <!-- claim: issues.subs-again -->

- If one can't be started, the dialog stays open and says why. The others start all the same. <!-- claim: issues.subs-failed -->
- **One session for all** starts a single session instead, which suggests how to split the issue and waits for you. <!-- claim: issues.subs-one -->
- Sub-issues of another repository aren't listed. The dialog says how many there are. <!-- claim: issues.subs-elsewhere -->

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
