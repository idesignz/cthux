# The terminal

This chapter is about working in a session's terminal: copying, links, scrolling, keys, and how it looks. <!-- no claim -->

## Copy and paste

- **Copy:** select text with the mouse and press ⌘C. A double-click selects a word. <!-- claim: terminal.copy, terminal.copy-word -->
- **Paste:** press ⌘V. Several lines arrive as one piece, so your shell doesn't run them one by one: you can look at them first and then press Return. <!-- claim: terminal.paste, terminal.paste-lines -->
- **Paste a picture:** in a Claude session, ⌘V tells Claude to take the picture from the clipboard, such as a screenshot. <!-- claim: terminal.paste-image -->

![The terminal of the session build, with a part of its output selected](images/terminal-selection.png)

## Open links

Click a link that a program shows behind a name, and it opens in your browser. <!-- claim: terminal.link -->

With the engine **ghostty**, a click on a plain web address opens it, too. How to choose the engine is [below](#choose-the-engine). <!-- claim: terminal.link-plain -->

## Scroll back

Click into the terminal and scroll. It keeps the last 10,000 lines above the ones on screen. <!-- claim: terminal.scroll, terminal.scrollback -->

New output doesn't take you away from what you read further up. With the engine **ghostty** it does: the terminal jumps to the end. <!-- claim: terminal.scroll-stays, terminal.scroll-jumps -->

## Keys

In a terminal, these keys work as they do in Ghostty: <!-- no claim -->

| Key | What it does |
|---|---|
| ⇧↩ | Starts a new line in Claude's prompt, without sending it <!-- claim: terminal.new-line --> |
| ⌘← and ⌘→ | Go to the start or the end of the line <!-- claim: terminal.line-keys --> |
| ⌥← and ⌥→ | Go one word to the left or to the right <!-- claim: terminal.word-keys --> |
| ⌘⌫ | Deletes the line you have typed <!-- claim: terminal.delete-line --> |

Esc and ⌃C go to the program in the terminal, so ⌃C stops a command as usual. <!-- claim: terminal.interrupt -->

With ⌥ you type the characters that your keyboard has there, such as @ with ⌥L on a German one. <!-- claim: terminal.option-characters -->

Accents that take two keys work as well, such as ^ and then a for â. <!-- untested: only macOS puts the two keys together; try it before a release -->

## Font and colours

Text is white on dark grey, in the font JetBrains Mono, which comes with cthux. <!-- claim: terminal.look -->

If you use Ghostty, cthux takes the font, its size, the background and the text colour from `~/.config/ghostty/config`. It reads the file when it starts. <!-- claim: terminal.ghostty-config -->

```
font-family = Courier New
font-size = 18
background = 10243a
foreground = f4e3b2
```

![A terminal with these settings: larger, in Courier New, light yellow on dark blue](images/terminal-ghostty-look.png)

## Choose the engine

An engine is the part of cthux that draws the terminals. There are two, **xterm.js** and **ghostty**. cthux starts with xterm.js. <!-- claim: terminal.engine-default -->

1. Press ⌘, to open the **Settings**. <!-- claim: terminal.engine-settings -->
2. Under **Terminal**, click the other engine. The window loads again, and your terminals use it. <!-- claim: terminal.engine -->

Your sessions keep running meanwhile, and cthux remembers your choice. <!-- claim: terminal.engine-sessions, terminal.engine-kept -->
