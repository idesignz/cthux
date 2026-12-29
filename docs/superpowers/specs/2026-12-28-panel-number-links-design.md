# cthux: numbers of pull requests and issues are links in the panel — Design

**Date:** 2026-12-28 · **Issue:** #197 · **Status:** approach approved by the user in the chat ("A")
**Builds on:** `2026-12-28-panel-markdown-design.md`

**Why:** Claude mostly writes `#196` or `!12`, not the full address, and the user wants to open it from the panel.

**What**
- In the message box, the questions and the steps, `#196` and `owner/repo#196` open the issue or pull request (GitHub sends `/issues/196` on to a pull request), and `!12` and `group/repo!12` the GitLab merge request, also on a GitLab server of one's own. In code and inside links, numbers stay text. The tooltip shows the address.
- The repository is that of the folder the asking session works in: its git remote `origin`. No such remote, or an SSH alias whose server isn't known: no links.
- A host with `github` in its name is GitHub, any other GitLab.
- A user name or token in the remote's address never leaves the service.

**How:** a request `RepoAddress { id }` answers with `https://host/owner/repo` or nothing. The panel asks when it opens, and again when the session's folder changes. The numbers become links in the parsed Markdown, not in its text.

**Approaches**
- The session's git remote (picked): all numbers, also GitLab. A bare number that means another repository leads to the wrong one.
- Only pull requests cthux knows (`SessionInfo::pulls`): no wrong links, but misses most, and GitLab.
- For the address, a field on `SessionInfo` instead of a request: has to be saved and kept up to date for sessions nobody looks at.

**Known limits:** "option #2" and a colour like `#333` outside code become links, too, and so does `docs/a.md#12`, as if `docs/a.md` was a repository. Forges other than GitHub and GitLab get wrong addresses.
