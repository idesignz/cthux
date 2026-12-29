# cthux: Claude's messages in the panel as Markdown — Design

**Date:** 2026-12-28 · **Issue:** #192 · **Status:** approved by the user in the chat ("fits")
**Builds on:** `2026-12-26-child-panel-design.md`

**Why:** the panel shows raw `**`, backticks and list dashes, which makes Claude's messages hard to read. (The user asked for Markdown; the reason is Claude's reading of it.)

**What**
- **The message box** renders bold, italics, lists, headings, inline code, code blocks, quotes, tables and links, wherever it is shown: questions, finished work, dialogs, the last message. Headings stay close to text size. Wide code and tables scroll sideways. Single line breaks stay.
- **A question below the box, and a step to try,** render inline formatting only: bold, italics, code, links. A leading `2.` or `-` stays as it is written.
- **Safety:** HTML shows as text. An image becomes a link, so nothing loads from the web. Web links open in the browser; other targets are no links. A link's tooltip shows its real address.

**Not part of it:** the answer sent to Claude, short lines on cards and in lists, the title after "Ready to try:", what a dialog itself asks, commands and file changes in dialogs, the ✉ message list.

**Approaches**
- `react-markdown` with `remark-gfm` (picked): builds React elements, no HTML string. Adds packages.
- `marked`: smaller, but gives an HTML string that has to be sanitized.
- A parser of our own: no dependency, but nested lists and tables would be a steady source of bugs.

**Claude's calls:** `remark-breaks` keeps single line breaks. One tilde is no strikethrough, as in `~/a and b~`. The box is parsed again only when its text changes, not with each key typed into an answer.
