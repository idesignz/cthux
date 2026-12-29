# Messages between sessions

Claude sessions can write to each other: one hands out work, another says that it is done. cthux shows you who writes to whom, and what. <!-- no claim -->

## Let one session write to another

Ask Claude in one session to send a message to another one, by the name on its card. <!-- untested: only the real Claude writes a message by itself; try it before a release -->

Both cards then say so, for example **message to fix-login** on one and **message from lead** on the other. <!-- claim: messages.activity -->

## See who writes to whom

A dot runs along the line between the two sessions, from the one that writes to the one that gets the message. <!-- claim: messages.dot -->

While they work, their eyes turn to each other for a moment. <!-- claim: messages.glance -->

The **✉** on the line, just above the lower session, says how many messages the two have exchanged, and when the last one was sent. <!-- claim: messages.count --> If that was on another day, it shows the date. <!-- claim: messages.date -->

![The session lead with fix-login and write-docs below it. Both lines have a ✉ with a number and a time, and a faint dashed line connects fix-login and write-docs](images/messages-canvas.png)

Two sessions without a line get a faint dashed one when they write to each other. It goes away a minute after their last message. <!-- claim: messages.faint -->

If the other session is in another workspace, there is no line. The **✉** on the card counts the message all the same. <!-- claim: messages.other-workspace -->

Claude also writes to helpers that it starts inside its own session. cthux doesn't count those messages. <!-- claim: messages.helpers -->

## Read the messages

- Click the **✉** on a line to read what the two sessions wrote, the oldest message first. <!-- claim: messages.pair -->
- Click the line itself for the same. If there is nothing to read, it says **No messages yet.** <!-- claim: messages.line -->
- Click the **✉** on a card to read everything that this session sent or got. <!-- claim: messages.session -->

![The messages between lead and fix-login: a task from lead, and the answer from fix-login](images/messages-history.png)

Above each message you see who wrote it to whom, and at what time. **read** means that it has reached the other Claude. <!-- claim: messages.read -->

Click **close** to close the list. <!-- claim: messages.close -->

The messages are still there after a restart of cthux. <!-- claim: messages.kept --> It keeps the newest 500. <!-- claim: messages.limit -->

## See the last report

The last line of a card is the newest message that the session sent, such as **→ lead: The login works again**. So you see what each session last reported without opening anything. <!-- claim: messages.report -->

It is the short summary that Claude gives its message. Without one, it is the first line of the message. <!-- claim: messages.report-line -->
