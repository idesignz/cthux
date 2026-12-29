# The canvas and child sessions

The canvas shows the sessions of one workspace as cards. Put them where you like, or let cthux arrange them. A session can also have children: sessions that do a part of its work. <!-- no claim -->

## Move things around

Drag a card to move it. The others stay where they are. <!-- claim: canvas.move --> Drag an open terminal by its top bar. <!-- claim: canvas.move-terminal --> cthux remembers the places. <!-- claim: canvas.place-kept -->

To see another part of the canvas, scroll, or drag an empty spot. <!-- claim: canvas.pan --> Pinch with two fingers on the trackpad to zoom. <!-- claim: canvas.zoom -->

A click on a card selects it: its border turns green. <!-- claim: canvas.select -->

## See everything

Click **Fit to view** at the bottom left, or press ⌘0, to see all sessions of the workspace at once. <!-- claim: canvas.fit --> Cards get smaller for that if they have to, but never larger than normal. <!-- claim: canvas.fit-size -->

**Open all** opens the terminal of every session on the canvas. <!-- claim: canvas.open-all --> **Close all** turns them back into cards. <!-- claim: canvas.close-all -->

An open terminal takes up most of the canvas. It gets bigger or smaller with the window. <!-- claim: canvas.terminal-size -->

When you open a terminal, the cards next to it make room. They go back when you close it. <!-- claim: canvas.room -->

If the canvas is zoomed out, your first click into an open terminal brings it to its normal size. Then you can type. <!-- claim: canvas.zoom-terminal -->

## See all terminals side by side

Click **Grid**, next to **Fit to view**. Instead of the canvas, you see the terminals of all sessions of the workspace, in the order of the left menu. <!-- claim: grid.open --> Up to three stand side by side. Scroll down for the rest. <!-- claim: grid.scroll --> One or two share the whole width. <!-- claim: grid.few -->

![The grid with seven terminals, three in a row: lead and its two children have a blue edge, release and its child a pink one](images/grid.png)

An orchestrator and the sessions it leads have the same colour at their left edge. Sessions without one have a plain edge. <!-- claim: grid.color -->

Click a terminal and type. <!-- claim: grid.type --> Click a session in the left menu to go to its terminal. <!-- claim: grid.menu -->

**Full-size** shows one terminal alone, and so does ⌘↩ for the one you are in. Press ⌘↩ to go back to the grid. <!-- claim: grid.full-size -->

Click **Back to canvas** to leave. The canvas is as you left it. <!-- claim: grid.back --> ⌘T leaves the grid, too, and opens the dialog **New session** on the canvas. <!-- claim: grid.new-session -->

## Start a child session

1. Drag the small ring at the bottom of a card to an empty spot. The new session will be a child of that one, and its card goes where you let go. <!-- claim: child.drag -->
2. The dialog **New session from …** names the parent. <!-- claim: child.dialog --> Claude or Shell is chosen as in the parent. <!-- claim: child.agent -->
3. The folder is the one the parent is in now. <!-- claim: child.folder -->
4. Enter a name and click **Create**. A line connects the parent with its child. <!-- claim: child.line -->

For another folder, type the beginning of its name and press Tab: cthux completes it, or lists the folders that fit. <!-- claim: child.folder-complete --> **Choose…** lets you pick one instead. <!-- claim: child.folder-choose -->

## Connect sessions you already have

Drag the ring of one card onto another card. That session becomes a child of the first. <!-- claim: child.connect --> Before you let go, cthux says what will happen, such as **Child of lead**. <!-- claim: child.connect-label -->

![The ring of the card lead is dragged onto the card docs; next to the pointer it says Child of lead](images/connect-sessions.png)

A session has one parent at most. If it had another one, the new one takes its place. <!-- claim: child.change-parent --> A session can't become a child of one that is below it already. <!-- claim: child.no-loop -->

To take the two apart, click the line between them, then **Disconnect**. Both sessions stay. <!-- claim: child.disconnect -->

## Let cthux arrange the cards

Click **Arrange**. Every parent now stands above its children, in even rows. <!-- claim: canvas.arrange --> Children keep their order from left to right. <!-- claim: canvas.arrange-order -->

![An arranged workspace: lead at the top, its children write-docs, footer and fix-login in a row below, and test-login below fix-login](images/arranged.png)

The button now says **Arranged**, and the canvas stays tidy: a new child joins the row below its parent. <!-- claim: canvas.arrange-new --> It is still arranged when you open cthux again. <!-- claim: canvas.arrange-kept -->

As soon as you drag a card, you place the cards yourself again. The others stay where they are, and the button says **Arrange**. <!-- claim: canvas.arrange-drag -->

Three children stand next to each other, further ones in a new row below. <!-- claim: canvas.per-row --> To change that, press ⌘, and choose another number for **Children per row**, or **All**. cthux remembers it. <!-- claim: canvas.per-row-choice -->

If you open a terminal in one of several rows, the rows below move down. They come back when you close it. <!-- claim: canvas.row-terminal -->

The terminal you work in keeps its place on the screen, also when other sessions start or end. <!-- claim: canvas.arrange-still -->

No line runs across another card or terminal while the workspace is arranged. <!-- claim: canvas.lines -->

## See what is done

Click **✓** on a card when you are done with that session. The card fades. Click it again to take the mark away. <!-- claim: canvas.done --> If a session with the mark needs you, its card is bright until you have answered. <!-- claim: canvas.done-needs-you -->

The eye on each card shows what the session does: green and open while it works, amber with a slit when it needs you, and shut when it is idle. <!-- claim: canvas.eyes -->

The legend at the bottom left explains the lines. Click **hide** if you don't need it, and **legend** to get it back. <!-- claim: canvas.legend -->

## The small map in full-size

While a session is full-size, a small map in the corner shows the canvas. Click another session there to show that one full-size. <!-- claim: canvas.minimap --> Point at one to see its name. <!-- claim: canvas.minimap-name -->

When you go back with ⌘↩, the canvas is as you left it. <!-- claim: canvas.fullsize-back -->

![The small map with three sessions: one above, two below it](images/mini-map.png)

## Handy keys

| Key | What it does |
|---|---|
| ⌘-click a card | Opens its terminal. ⌘-click the terminal's top bar to close it. <!-- claim: canvas.meta-click --> |
| ⌘0 | Shows all sessions of the workspace. It works while you type in a terminal, too, as do ⌘T and ⌘1 to ⌘9. <!-- claim: canvas.keys-while-typing --> |
