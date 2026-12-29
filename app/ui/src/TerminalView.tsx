import { memo, useEffect, useRef } from "react";
import { attach, clipboardWrite, detach, inputSeen, openLink, termAck, termInput, termResize } from "./bridge";
import { createTerminal, type Engine, type KeyVerdict, type Term, type TermOptions } from "./engine";
import { classifyKey, isAnswerKey, isComposingKey, terminalText, type AppAction } from "./keymap";
import { runningAgent, type SessionInfo } from "./protocol";
import { terminalAsks } from "./sessions";
import { dropPending, markInput, markRecalled } from "./unsent";
import { AckBatcher, ReplayGate, TrailingDebounce, reattachDelay, writesFor } from "./stream";

/** How soon typing into a stale view re-attaches it. */
const KICK_MS = 250;
/** A window drag resizes the PTY once it has been still this long. */
const RESIZE_DEBOUNCE_MS = 75;
/** Between the two sizes that make a program redraw. Without a gap it sees only the second, which is the one it has. */
export const REDRAW_MS = 100;
const RECALL_KEYS = new Set(["ArrowUp", "ArrowDown", "ArrowRight"]);
/** ^V: Claude Code then reads the image from the macOS clipboard itself. */
const CTRL_V = "\x16";
const MODIFIER_KEYS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Fn"]);

interface Props {
  session: SessionInfo;
  engine: Engine;
  options: TermOptions;
  /** This pane has the focus: the terminal takes the keyboard. */
  active: boolean;
  /** Changes when the pane should take the keyboard again (while active). */
  focusRequest?: number;
  onAppAction: (a: AppAction) => void;
}

/** One session's terminal: attached to its holder while mounted. News its props don't carry (a brief, a message) renders nothing here. */
export const TerminalView = memo(function TerminalView({ session, engine, options, active, focusRequest, onAppAction }: Props) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Term | null>(null);
  const asks = terminalAsks(session);
  const asksRef = useRef(asks);
  asksRef.current = asks;
  const agentRef = useRef(runningAgent(session));
  agentRef.current = runningAgent(session);
  /** input_seen already sent for the dialog that is open. */
  const seenRef = useRef(false);
  const actionRef = useRef(onAppAction);
  actionRef.current = onAppAction;

  useEffect(() => {
    seenRef.current = false;
  }, [asks, session.dialogs_in_terminal]);

  useEffect(() => {
    const host = hostRef.current!;
    const id = session.id;
    const term = createTerminal(engine, options);
    termRef.current = term;
    term.open(host);
    term.fit();

    let handle: number | null = null;
    let disposed = false;
    const queued: string[] = [];
    const send = (data: string) => (handle === null ? queued.push(data) : termInput(handle, data));

    // The first answer key (Enter, Esc, a digit) into a session that needs
    // you tells rlyehd you saw it; other typing and scrolling do not. While
    // a dropped issue is being answered, every key and paste does (and
    // stops the drop), before its data goes to the holder.
    const userInput = (answer = false) => {
      kick();
      if (!asksRef.current) {
        if (dropPending.has(id)) inputSeen(id).catch((e) => console.warn("cthux: input_seen:", e));
      } else if (answer && !seenRef.current) {
        seenRef.current = true;
        inputSeen(id).catch((e) => console.warn("cthux: input_seen:", e));
      }
    };

    term.setKeyHandler((e): KeyVerdict => {
      const down = e.type === "keydown";
      // IME / dead-key composition: the engine's composition handling owns it.
      if (isComposingKey(e)) {
        if (down) userInput();
        return "terminal";
      }
      const c = classifyKey(e);
      if (c.kind === "native") return "native";
      if (c.kind === "app") {
        // The menu's Paste fires a DOM paste event; onPaste below takes it.
        if (c.action === "paste") return "native";
        if (c.action === "copy") {
          if (!term.hasSelection()) return "terminal";
          if (down) clipboardWrite(term.getSelection());
          return "handled";
        }
        if (down) actionRef.current(c.action);
        return "handled";
      }
      if (down && !MODIFIER_KEYS.has(e.key)) userInput(isAnswerKey(e));
      // What goes into a dialog is not prompt text, and answering it leaves the prompt as it was.
      const prompt = !asksRef.current;
      // ↑ ↓ → bring text into an empty prompt (history, a suggestion).
      if (down && prompt && RECALL_KEYS.has(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) markRecalled(id);
      const text = terminalText(e);
      if (text !== null) {
        if (down) {
          if (prompt) markInput(id, text);
          send(text);
        }
        return "handled";
      }
      return "terminal";
    });

    term.setLinkHandler(openLink);

    // The current attachment's gate: answers to queries in its replay
    // never reach the session (see ReplayGate).
    let gate = new ReplayGate();
    const dataSub = term.onData((data, source) => {
      if (!gate.pass(source)) return;
      // Typed, pasted or a mouse report; not the terminal's own answers.
      if (source === "user" && !asksRef.current) markInput(id, data);
      send(data);
    });

    // Paste always goes through term.paste (bracketed paste when the app
    // asked for it), whichever element inside the engine has the focus.
    // An image without text goes to Claude as ^V; a shell would take the
    // next key literally, so there it does nothing.
    const onPaste = (e: ClipboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const text = e.clipboardData?.getData("text/plain");
      if (text) {
        userInput();
        term.paste(text);
      } else if (agentRef.current === "claude" && [...(e.clipboardData?.files ?? [])].some((f) => f.type.startsWith("image/"))) {
        userInput();
        if (!asksRef.current) markInput(id, CTRL_V);
        send(CTRL_V);
      }
    };
    // Edit > Copy from the menu: the terminal's selection.
    const onCopy = (e: ClipboardEvent) => {
      if (!term.hasSelection()) return;
      e.preventDefault();
      e.stopPropagation();
      e.clipboardData?.setData("text/plain", term.getSelection());
    };
    host.addEventListener("paste", onPaste, { capture: true });
    host.addEventListener("copy", onCopy, { capture: true });

    // The engine fits at once; the PTY gets the size after a short quiet
    // spell, so a window drag makes the program redraw once, not per frame.
    let sent = { cols: term.cols, rows: term.rows };
    const sendSize = (h: number) => {
      sent = { cols: term.cols, rows: term.rows };
      termResize(h, sent.cols, sent.rows);
    };
    const resizeLater = new TrailingDebounce(RESIZE_DEBOUNCE_MS);
    const resizeSub = term.onResize(() =>
      resizeLater.call(() => {
        if (handle !== null && (term.cols !== sent.cols || term.rows !== sent.rows)) sendSize(handle);
      }),
    );
    // ResizeObserver already batches per frame.
    const ro = new ResizeObserver(() => {
      if (host.clientWidth > 0 && host.clientHeight > 0) term.fit();
    });
    ro.observe(host);

    // One attachment at a time. A stream that ends while the session still
    // exists (e.g. the holder dropped a client that fell too far behind) is
    // attached again after a back-off; its replay replaces the screen.
    let gen = 0;
    let attempt = 0;
    let retryTimer = 0;
    let retryDue = 0;
    let redrawTimer = 0;
    let acks: AckBatcher | null = null;
    const note = (msg: string) => term.write(new TextEncoder().encode(`\r\n[cthux: ${msg}]\r\n`));
    const retry = () => {
      const delay = reattachDelay(attempt++);
      retryDue = Date.now() + delay;
      retryTimer = window.setTimeout(() => connect(false), delay);
    };
    // Typing while the view is stale (its stream was dropped) brings the
    // re-attach forward; the keys themselves already went through.
    const kick = () => {
      if (retryTimer !== 0 && retryDue - Date.now() > KICK_MS) {
        window.clearTimeout(retryTimer);
        retryDue = Date.now() + KICK_MS;
        retryTimer = window.setTimeout(() => connect(false), KICK_MS);
      }
    };
    const connect = (fresh: boolean) => {
      retryTimer = 0;
      const my = ++gen;
      const live = () => !disposed && my === gen;
      const batch = new AckBatcher();
      acks = batch;
      // A long-running fullscreen program's replay needn't hold a whole
      // screen (the holder cuts it at a line break, and Claude sends none),
      // and Claude redraws only when the size really changes, not at every
      // SIGWINCH. So it gets another size for a moment. The main screen is
      // left alone: its replay is the text itself.
      let replayed = false;
      let attached = false;
      const redraw = () => {
        if (!live() || !replayed || !attached || handle === null || !term.alternate) return;
        const h = handle;
        termResize(h, term.cols, term.rows > 1 ? term.rows - 1 : 2);
        redrawTimer = window.setTimeout(() => {
          if (live() && handle === h) sendSize(h);
        }, REDRAW_MS);
      };
      const g = new ReplayGate(() => {
        replayed = true;
        redraw();
      });
      gate = g;
      let ended = false;
      let first = true;
      const started = Date.now();
      sent = { cols: term.cols, rows: term.rows };
      attach(
        id,
        sent.cols,
        sent.rows,
        (bytes) => {
          if (!live()) return;
          // A re-attach's replay starts with an in-band reset, so the screen isn't doubled.
          for (const w of writesFor(bytes, { reattach: !fresh, first })) {
            const parsed = g.write();
            term.write(w.data, () => {
              parsed();
              if (w.ack > 0) batch.add(w.ack);
            });
          }
          first = false;
        },
        (end) => {
          if (!live()) return;
          console.warn(`cthux: session ${id}: terminal stream ended:`, end);
          ended = true;
          batch.dispose();
          if (end.end === "exited") {
            if (handle !== null) detach(handle);
            handle = null;
            return note(`the session ended (exit code ${end.code})`);
          }
          // Keep `handle` until the new attachment is up: its control
          // connection still carries input, so typing and Ctrl-C never wait.
          if (Date.now() - started > 10_000) attempt = 0;
          retry();
        },
        () => {
          if (live()) g.replayEnd();
        },
      )
        .then((h) => {
          if (!live() || ended) return detach(h);
          const old = handle;
          handle = h;
          if (old !== null && old !== h) detach(old);
          batch.setSink((n) => termAck(h, n));
          for (const d of queued.splice(0)) termInput(h, d);
          // Always: the PTY may have another size by now (another client,
          // or a resize while this was attaching). Same size: no SIGWINCH.
          sendSize(h);
          attached = true;
          redraw();
        })
        .catch((e) => {
          if (!live()) return;
          batch.dispose();
          if (attempt === 0) note(`could not attach to this session: ${e}`);
          retry();
        });
    };
    connect(true);

    return () => {
      disposed = true;
      window.clearTimeout(retryTimer);
      window.clearTimeout(redrawTimer);
      resizeLater.cancel();
      acks?.dispose();
      ro.disconnect();
      host.removeEventListener("paste", onPaste, { capture: true });
      host.removeEventListener("copy", onCopy, { capture: true });
      dataSub.dispose();
      resizeSub.dispose();
      if (handle !== null) detach(handle);
      term.dispose();
      host.replaceChildren();
      termRef.current = null;
    };
    // A restarted session (`run`) has a new holder: a new terminal shows its output.
  }, [session.id, session.run, engine, options]);

  useEffect(() => {
    if (active) termRef.current?.focus();
  }, [active, session.id, session.run, focusRequest]);

  return <div className="term-host" ref={hostRef} style={{ backgroundColor: options.theme.background }} />;
});
