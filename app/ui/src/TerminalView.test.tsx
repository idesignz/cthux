// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { KeyVerdict } from "./engine";
import type { DataSource } from "./stream";
import type { SessionInfo } from "./protocol";

const fake = vi.hoisted(() => ({
  onData: (_d: string, _s: DataSource) => {},
  key: (_e: unknown): string => "",
  paste: (_s: string) => {},
  /** What the current terminal shows. */
  shown: "",
  focused: 0,
  /** The program uses the alternate screen, as Claude does in fullscreen. */
  alternate: false,
}));
const calls = vi.hoisted(() => [] as string[]);

vi.mock("./bridge", () => ({
  attach: vi.fn(async () => 1),
  detach: vi.fn(),
  termInput: vi.fn((_h: number, data: string) => void calls.push(`input ${JSON.stringify(data)}`)),
  termResize: vi.fn(),
  termAck: vi.fn(),
  inputSeen: vi.fn(async (id: string) => void calls.push(`seen ${id}`)),
  clipboardWrite: vi.fn(),
  openLink: vi.fn(),
}));
vi.mock("./engine", () => ({
  createTerminal: () => (fake.shown = "", {
    engine: "xterm",
    cols: 80,
    rows: 24,
    get alternate() {
      return fake.alternate;
    },
    open() {},
    fit() {},
    write(d: Uint8Array, parsed?: () => void) {
      fake.shown += new TextDecoder().decode(d);
      parsed?.();
    },
    paste: (s: string) => fake.paste(s),
    focus: () => void fake.focused++,
    hasSelection: () => false,
    getSelection: () => "",
    onData: (cb: (d: string, s: DataSource) => void) => {
      fake.onData = cb;
      return { dispose() {} };
    },
    onResize: () => ({ dispose() {} }),
    setKeyHandler(fn: (e: unknown) => KeyVerdict) {
      fake.key = fn as never;
    },
    setLinkHandler() {},
    dispose() {},
  }),
}));

import { attach, termResize } from "./bridge";
import { REDRAW_MS, TerminalView } from "./TerminalView";
import { dropPending, forgetSession, hasUnsent } from "./unsent";

const session = (state: SessionInfo["state"]): SessionInfo => ({
  id: "s1", name: "s1", agent: "claude", cwd: "/w", state, socket: "/s", agent_session_id: null, workspace: null, parent: null,
  position: null, done: false, agent_cwd: null, activity: null, running: null, agent_session_cwd: null, created_at: null, question: null, orchestrator: false, answers: true, told: null, prompted: null, run: 0, instructions: null, instructions_hash: null, title: null, asked: [], waiting_since: null, dialog: 0, clashes: [], notice: false, dialogs: 0, dialogs_in_terminal: 0, dialogs_background: 0, pulls: [],
});
const options = { fontSize: 13, fontFamily: "m", theme: {}, scrollback: 1, cursorBlink: false } as never;
const mount = async (state: SessionInfo["state"] = "idle") => {
  const view = render(<TerminalView session={session(state)} engine="xterm" options={options} active={false} onAppAction={() => {}} />);
  await act(async () => {});
  return view;
};
const key = (k: string, extra: object = {}) => fake.key({ type: "keydown", key: k, code: k, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...extra });
/** The engine's key handler handles it, or the engine encodes it and reports the data. */
const typeKey = (k: string, data: string) => {
  if (key(k) === "terminal") fake.onData(data, "user");
};

beforeEach(() => {
  calls.length = 0;
  forgetSession("s1");
});
afterEach(() => {
  cleanup();
  forgetSession("s1");
});

describe("what the user typed", () => {
  it("is marked for typing, paste and Return, never for the terminal's answers", async () => {
    await mount();
    expect(hasUnsent("s1")).toBe(false);
    // The terminal answers a query, and a mouse report arrives.
    fake.onData("\x1b[?1;2c", "terminal");
    fake.onData("\x1b[<0;5;5M", "user");
    // (Plain text from the terminal is not typing either.)
    fake.onData("x", "terminal");
    expect(hasUnsent("s1")).toBe(false);
    typeKey("a", "a");
    expect(hasUnsent("s1")).toBe(true);
    // Another answer or report doesn't change it, nor does a key to the app.
    fake.onData("\x1b[0n", "terminal");
    expect(hasUnsent("s1")).toBe(true);
    typeKey("Enter", "\r");
    expect(hasUnsent("s1")).toBe(false);
    fake.onData("\x1b[200~hello\x1b[201~", "user");
    expect(hasUnsent("s1")).toBe(true);
    fake.onData("\x03", "user");
    expect(hasUnsent("s1")).toBe(false);
  });

  it("counts the text keys the app encodes itself", async () => {
    await mount();
    // Option+L on a German keyboard types an @; Cmd+Backspace clears the line.
    expect(key("@", { altKey: true })).toBe("handled");
    expect(hasUnsent("s1")).toBe(true);
    expect(key("Backspace", { metaKey: true })).toBe("handled");
    expect(hasUnsent("s1")).toBe(false);
  });

  it("outlives the terminal, and is not cleared when the session goes to working", async () => {
    const view = await mount();
    typeKey("a", "a");
    view.rerender(<TerminalView session={session("working")} engine="xterm" options={options} active={false} onAppAction={() => {}} />);
    expect(hasUnsent("s1")).toBe(true);
    view.unmount();
    expect(hasUnsent("s1")).toBe(true);
    await mount();
    expect(hasUnsent("s1")).toBe(true);
  });
});

describe("a Return in Claude's file menu", () => {
  it("only picks the file; the next one sends", async () => {
    await mount();
    // Option+L on a German keyboard, which the app encodes itself.
    key("@", { altKey: true });
    typeKey("s", "s");
    key("ArrowDown");
    fake.onData("\x1b[B", "user");
    typeKey("Enter", "\r");
    expect(hasUnsent("s1")).toBe(true);
    typeKey("Enter", "\r");
    expect(hasUnsent("s1")).toBe(false);
  });
});

describe("a dialog's answers", () => {
  it("are not prompt text while the session needs you", async () => {
    const view = await mount("working");
    typeKey("x", "x");
    expect(hasUnsent("s1")).toBe(true);
    view.rerender(<TerminalView session={session("needs_you")} engine="xterm" options={options} active={false} onAppAction={() => {}} />);
    // Return answers the dialog: the half-typed prompt is still there.
    typeKey("Enter", "\r");
    expect(hasUnsent("s1")).toBe(true);
    // Neither does typing into the dialog set it.
    forgetSession("s1");
    typeKey("1", "1");
    expect(hasUnsent("s1")).toBe(false);
    key("@", { altKey: true });
    expect(hasUnsent("s1")).toBe(false);
  });
});

describe("a dialog that waits in the panel only", () => {
  it("leaves the prompt in use: typing there is unsent text, and answers nothing", async () => {
    const view = await mount();
    const show = (over: Partial<SessionInfo>) =>
      view.rerender(<TerminalView session={{ ...session("needs_you"), ...over }} engine="xterm" options={options} active={false} onAppAction={() => {}} />);
    show({ dialogs: 1, dialogs_background: 1 });
    typeKey("x", "x");
    typeKey("1", "1");
    expect(hasUnsent("s1")).toBe(true);
    expect(calls).not.toContain("seen s1");
    // One that moved to the terminal is answered there, whatever the state says.
    show({ state: "idle", dialogs: 0, dialogs_background: 0, dialogs_in_terminal: 2 });
    typeKey("1", "1");
    expect(calls.filter((c) => c === "seen s1")).toHaveLength(1);
    // So is the next one.
    show({ state: "idle", dialogs: 0, dialogs_background: 0, dialogs_in_terminal: 1 });
    typeKey("1", "1");
    expect(calls.filter((c) => c === "seen s1")).toHaveLength(2);
  });
});

describe("a recalled prompt", () => {
  it("is unsent after a plain Up, Down or Right, but not after other keys", async () => {
    await mount("idle");
    for (const k of ["ArrowLeft", "Home", "Escape"]) {
      key(k);
      expect(hasUnsent("s1"), k).toBe(false);
    }
    for (const mod of [{ shiftKey: true }, { altKey: true }, { metaKey: true }, { ctrlKey: true }]) {
      key("ArrowUp", mod);
      expect(hasUnsent("s1"), JSON.stringify(mod)).toBe(false);
    }
    for (const k of ["ArrowUp", "ArrowDown", "ArrowRight"]) {
      forgetSession("s1");
      key(k);
      expect(hasUnsent("s1"), k).toBe(true);
    }
    // The wheel sends the same bytes as arrows but isn't a key.
    forgetSession("s1");
    fake.onData("\x1b[A", "user");
    expect(hasUnsent("s1")).toBe(false);
  });

  it("is not set in a dialog", async () => {
    await mount("needs_you");
    key("ArrowDown");
    expect(hasUnsent("s1")).toBe(false);
  });
});

describe("rendering", () => {
  it("news_that_is_not_the_terminals_renders_nothing", async () => {
    let reads = 0;
    const s = session("idle");
    Object.defineProperty(s, "state", { get: () => (reads++, "idle") });
    const onAppAction = () => {};
    const el = () => <TerminalView session={s} engine="xterm" options={options} active={false} onAppAction={onAppAction} />;
    const view = render(el());
    await act(async () => {});
    const before = reads;
    view.rerender(el());
    expect(reads).toBe(before);
  });
});

describe("a session that is restarted", () => {
  it("attaches again after a restart", async () => {
    const attached = vi.mocked(attach);
    attached.mockClear();
    const props = { engine: "xterm", options, active: true, onAppAction: () => {} } as const;
    const view = render(<TerminalView {...props} session={session("idle")} />);
    await act(async () => {});
    const [, , , bytes, ended] = attached.mock.calls[0];
    bytes(new TextEncoder().encode("before"));
    ended({ end: "exited", code: 129 });
    expect(fake.shown).toContain("the session ended (exit code 129)");
    // Not by itself: a session that ended for good stays so.
    view.rerender(<TerminalView {...props} session={session("unknown")} />);
    await act(async () => {});
    expect(attached).toHaveBeenCalledTimes(1);

    const focused = fake.focused;
    view.rerender(<TerminalView {...props} session={{ ...session("unknown"), run: 1 }} />);
    await act(async () => {});
    expect(attached).toHaveBeenCalledTimes(2);
    attached.mock.calls[1][3](new TextEncoder().encode("after"));
    expect(fake.shown).toBe("after");
    expect(fake.focused).toBeGreaterThan(focused);
  });
});

describe("a fullscreen program's screen after an attach", () => {
  const resized = vi.mocked(termResize);
  const sizes = () => resized.mock.calls.map(([, cols, rows]) => [cols, rows]);
  const replayEnd = () => vi.mocked(attach).mock.lastCall![5]!();
  beforeEach(() => {
    vi.useFakeTimers();
    resized.mockClear();
  });
  afterEach(() => {
    fake.alternate = false;
    vi.useRealTimers();
  });

  // Long-running, its replay holds no whole screen, and Claude redraws only
  // when the size really changes (#110).
  it("is redrawn: the size changes, and changes back later", async () => {
    fake.alternate = true;
    await mount();
    replayEnd();
    expect(sizes()).toEqual([[80, 24], [80, 23]]);
    vi.advanceTimersByTime(REDRAW_MS - 1);
    expect(sizes()).toHaveLength(2);
    vi.advanceTimersByTime(1);
    expect(sizes()).toEqual([[80, 24], [80, 23], [80, 24]]);
  });

  it("is redrawn also when the replay is there before the attach has resolved", async () => {
    fake.alternate = true;
    let resolve = (_h: number) => {};
    vi.mocked(attach).mockImplementationOnce(() => new Promise((r) => (resolve = r)));
    await mount();
    replayEnd();
    expect(sizes()).toEqual([]);
    resolve(1);
    await act(async () => {});
    vi.advanceTimersByTime(REDRAW_MS);
    expect(sizes()).toEqual([[80, 24], [80, 23], [80, 24]]);
  });

  it("is left alone for a program on the normal screen, like a shell", async () => {
    await mount();
    replayEnd();
    vi.advanceTimersByTime(REDRAW_MS);
    expect(sizes()).toEqual([[80, 24]]);
  });

  it("sends nothing more once the terminal is gone", async () => {
    fake.alternate = true;
    const view = await mount();
    replayEnd();
    view.unmount();
    resized.mockClear();
    vi.advanceTimersByTime(REDRAW_MS);
    expect(sizes()).toEqual([]);
  });
});

describe("keys while a drop is being answered", () => {
  it("each tells rlyehd, before the data goes on", async () => {
    await mount("idle");
    dropPending.begin("s1");
    typeKey("a", "a");
    typeKey("Shift", "");
    typeKey("b", "b");
    expect(calls.filter((c) => c.startsWith("seen"))).toEqual(["seen s1", "seen s1"]);
    // Before the key itself (the terminal's data goes through term_input).
    const seen = calls.indexOf("seen s1");
    expect(calls.indexOf('input "a"')).toBeGreaterThan(seen);
    calls.length = 0;
    // A paste.
    fake.paste = (text) => fake.onData(text, "user");
    const host = document.querySelector(".term-host")!;
    const ev = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(ev, "clipboardData", { value: { getData: () => "text" } });
    host.dispatchEvent(ev);
    // The paste tells rlyehd first, then its data goes on.
    expect(calls).toEqual(["seen s1", 'input "text"']);
    dropPending.end("s1");
    calls.length = 0;
    typeKey("c", "c");
    expect(calls.filter((c) => c.startsWith("seen"))).toEqual([]);
  });

  it("leaves the answer to a question as it was", async () => {
    await mount("needs_you");
    dropPending.begin("s1");
    typeKey("x", "x");
    expect(calls.filter((c) => c.startsWith("seen"))).toEqual([]);
    typeKey("1", "1");
    typeKey("2", "2");
    expect(calls.filter((c) => c.startsWith("seen"))).toEqual(["seen s1"]);
    dropPending.end("s1");
  });
});

describe("the padding around the terminal", () => {
  it("the_padding_has_the_terminals_background", () => {
    const themed = { ...(options as object), theme: { background: "#102030" } } as never;
    const { container } = render(<TerminalView session={session("idle")} engine="xterm" options={themed} active={false} onAppAction={() => {}} />);
    expect(container.querySelector<HTMLElement>(".term-host")!.style.backgroundColor).toBe("rgb(16, 32, 48)");
  });
});

describe("pasting an image", () => {
  const png = new File(["x"], "image.png", { type: "image/png" });
  /** ⌘V, or Edit > Paste: the DOM's paste event with this on the clipboard. */
  const paste = (files: File[], text = "") => {
    const ev = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(ev, "clipboardData", { value: { files, getData: (t: string) => (t === "text/plain" ? text : "") } });
    document.querySelector(".term-host")!.dispatchEvent(ev);
    return ev;
  };
  const show = async (s: Partial<SessionInfo>) => {
    const props = { engine: "xterm", options, active: false, onAppAction: () => {} } as const;
    const view = render(<TerminalView {...props} session={{ ...session("idle"), ...s }} />);
    await act(async () => {});
    return (next: Partial<SessionInfo>) => view.rerender(<TerminalView {...props} session={{ ...session("idle"), ...next }} />);
  };
  beforeEach(() => {
    fake.paste = (text) => fake.onData(text, "user");
  });

  it("sends Claude a Ctrl-V, and the prompt then holds something unsent", async () => {
    await show({});
    expect(paste([png]).defaultPrevented).toBe(true);
    expect(calls).toEqual(['input "\\u0016"']);
    expect(hasUnsent("s1")).toBe(true);
  });

  it("stops a drop that is under way, before the Ctrl-V goes on", async () => {
    await show({});
    dropPending.begin("s1");
    paste([png]);
    expect(calls).toEqual(["seen s1", 'input "\\u0016"']);
  });

  it("pastes the text when the clipboard holds both", async () => {
    await show({});
    paste([png], "text");
    expect(calls).toEqual(['input "text"']);
  });

  it("sends nothing for a file that is no image", async () => {
    await show({});
    paste([new File(["x"], "a.pdf", { type: "application/pdf" })]);
    expect(calls).toEqual([]);
    expect(hasUnsent("s1")).toBe(false);
  });

  it("sends nothing to a shell", async () => {
    await show({ agent: "shell" });
    paste([png]);
    expect(calls).toEqual([]);
    expect(hasUnsent("s1")).toBe(false);
  });

  it("goes by what runs in the session now", async () => {
    const update = await show({ agent: "shell" });
    update({ agent: "shell", running: "claude" });
    paste([png]);
    expect(calls).toEqual(['input "\\u0016"']);
    calls.length = 0;
    update({ agent: "claude", running: "shell" });
    paste([png]);
    expect(calls).toEqual([]);
  });

  it("leaves the prompt as it was while Claude asks something", async () => {
    await show({ state: "needs_you" });
    paste([png]);
    expect(hasUnsent("s1")).toBe(false);
  });
});
