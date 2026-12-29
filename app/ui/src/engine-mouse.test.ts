// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { createTerminal, prepareEngine, termOptions, type Term } from "./engine";

// ghostty-web's real terminal: it tracks the mouse modes a program sets, but
// has no code that reports the mouse, so clicks on Claude's choices did
// nothing. engine.ts adds the reports.

/** What Claude Code sets at startup. */
const CLAUDE = "\x1b[?1049h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h";
const enc = new TextEncoder();

let term: Term;
let host: HTMLElement;
let canvas: HTMLCanvasElement;
let sent: string[];

beforeAll(async () => {
  // jsdom has no canvas: enough of a 2D context for the renderer.
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (o, k: string) => o[k] ?? (k === "measureText" ? () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 3 }) : () => {}),
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
  await prepareEngine("ghostty");
});

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  term = createTerminal("ghostty", termOptions(null));
  term.open(host);
  canvas = host.querySelector("canvas")!;
  // 80 × 24 cells of 10 × 20 px, at (100, 50) in the window.
  canvas.getBoundingClientRect = () => new DOMRect(100, 50, 800, 480);
  sent = [];
  term.onData((d, source) => sent.push(source === "user" ? d : `${source}: ${d}`));
});

afterEach(() => {
  term.dispose();
  host.remove();
});

const set = (modes: string) => term.write(enc.encode(modes));
/** The middle of cell (col, row), 1-based as in the reports. */
const at = (col: number, row: number) => ({ clientX: 100 + (col - 0.5) * 10, clientY: 50 + (row - 0.5) * 20 });
const fire = (type: string, init: MouseEventInit = {}, target: EventTarget = canvas) => {
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(e);
  return e;
};
const wheel = (init: WheelEventInit) => canvas.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, ...init }));

describe("ghostty-web mouse reports", () => {
  it("a click reaches a program that tracks the mouse", () => {
    set(CLAUDE);
    fire("mousedown", { ...at(9, 9), buttons: 1 });
    fire("mouseup", at(9, 9));
    expect(sent).toEqual(["\x1b[<0;9;9M", "\x1b[<0;9;9m"]);
  });

  it("nothing is reported to a program that doesn't track the mouse", () => {
    fire("mousemove", at(3, 3));
    fire("mousedown", { ...at(9, 9), buttons: 1 });
    fire("mousemove", { ...at(12, 9), buttons: 1 });
    fire("mouseup", at(12, 9));
    expect(sent).toEqual([]);
    set(CLAUDE);
    set("\x1b[?1003l\x1b[?1002l\x1b[?1000l");
    fire("mousedown", { ...at(9, 9), buttons: 1 });
    fire("mouseup", at(9, 9));
    expect(sent).toEqual([]);
  });

  it("a reported press takes the keyboard, and starts no selection", () => {
    set(`${CLAUDE}hello world`);
    fire("mousedown", { ...at(1, 1), buttons: 1 });
    expect(host.contains(document.activeElement)).toBe(true);
    fire("mousemove", { ...at(6, 1), buttons: 1 });
    fire("mouseup", at(6, 1));
    fire("dblclick", at(2, 1));
    expect(term.hasSelection()).toBe(false);
  });

  it("⇧ and ⌘ keep the press for the terminal itself", () => {
    set(CLAUDE);
    for (const key of [{ shiftKey: true }, { metaKey: true }]) {
      expect(fire("mousedown", { ...at(2, 2), ...key, buttons: 1 }).defaultPrevented).toBe(true); // ghostty-web's own
      fire("mouseup", { ...at(2, 2), ...key });
    }
    expect(sent).toEqual([]);
  });

  it("buttons and modifiers", () => {
    set(CLAUDE);
    fire("mousedown", { ...at(1, 2), button: 2, buttons: 2 });
    fire("mouseup", { ...at(1, 2), button: 2 });
    fire("mousedown", { ...at(1, 2), button: 1, buttons: 4, altKey: true, ctrlKey: true });
    fire("mouseup", { ...at(1, 2), button: 1 });
    fire("mousedown", { ...at(1, 2), button: 3, buttons: 8 }); // "back": no code for it
    fire("mouseup", { ...at(1, 2), button: 3 });
    expect(sent).toEqual(["\x1b[<2;1;2M", "\x1b[<2;1;2m", "\x1b[<25;1;2M", "\x1b[<1;1;2m"]);
    expect(fire("contextmenu", at(1, 2)).defaultPrevented).toBe(true); // the program has the right button
  });

  it("motion: as much as the program asked for, once per cell", () => {
    const path = () => {
      sent = [];
      fire("mousemove", at(1, 1));
      fire("mousemove", at(2, 1));
      fire("mousemove", { ...at(2, 1), movementX: 1 });
      fire("mousedown", { ...at(2, 1), buttons: 1 });
      fire("mousemove", { ...at(2, 1), buttons: 1 });
      fire("mousemove", { ...at(3, 1), buttons: 1 });
      fire("mouseup", at(3, 1));
      return sent.map((s) => s.slice(3));
    };
    set("\x1b[?1000h\x1b[?1006h");
    expect(path()).toEqual(["0;2;1M", "0;3;1m"]);
    set("\x1b[?1002h");
    expect(path()).toEqual(["0;2;1M", "32;3;1M", "0;3;1m"]);
    set("\x1b[?1003h");
    expect(path()).toEqual(["35;1;1M", "35;2;1M", "0;2;1M", "32;3;1M", "0;3;1m"]);
  });

  it("a drag that leaves the terminal is reported at its edge, up to its release", () => {
    set(CLAUDE);
    fire("mousedown", { ...at(5, 5), buttons: 1 });
    fire("mousemove", { clientX: 2000, clientY: 0, buttons: 1 }, document.body);
    fire("mouseup", { clientX: 2000, clientY: 0 }, document.body);
    fire("mousemove", { clientX: 2000, clientY: 300 }, document.body); // outside, nothing held
    expect(sent).toEqual(["\x1b[<0;5;5M", "\x1b[<32;80;1M", "\x1b[<0;80;1m"]);
  });

  it("a release nobody saw is made up for on the next move", () => {
    set(CLAUDE);
    fire("mousedown", { ...at(5, 5), buttons: 1 });
    fire("mousemove", { ...at(6, 5), buttons: 0 });
    fire("mousemove", { ...at(7, 5), buttons: 0 }); // no longer a drag
    expect(sent).toEqual(["\x1b[<0;5;5M", "\x1b[<0;6;5m", "\x1b[<35;7;5M"]);
  });

  it("a scaled canvas still gives the cell under the pointer", () => {
    set(CLAUDE);
    canvas.getBoundingClientRect = () => new DOMRect(0, 0, 400, 240);
    fire("mousedown", { clientX: 42, clientY: 85, buttons: 1 });
    expect(sent).toEqual(["\x1b[<0;9;9M"]);
  });

  it("the wheel: reports for a program that tracks the mouse, a line's worth each", () => {
    set(CLAUDE);
    wheel({ ...at(4, 4), deltaY: 12 });
    expect(sent).toEqual([]);
    wheel({ ...at(4, 4), deltaY: 30 }); // 42 px: two lines of 20
    expect(sent).toEqual(["\x1b[<65;4;4M", "\x1b[<65;4;4M"]);
    sent = [];
    wheel({ ...at(4, 4), deltaY: -1, deltaMode: WheelEvent.DOM_DELTA_LINE });
    expect(sent).toEqual(["\x1b[<64;4;4M"]);
    // Without tracking, ghostty-web's own: arrow keys on the alternate screen.
    set("\x1b[?1003l\x1b[?1002l\x1b[?1000l");
    sent = [];
    wheel({ ...at(4, 4), deltaY: 33 });
    expect(sent).toEqual(["\x1b[B"]);
  });

  it("without SGR (1006), the old encoding, as far as it reaches", () => {
    set("\x1b[?1000h");
    fire("mousedown", { ...at(9, 9), buttons: 1 });
    fire("mouseup", at(9, 9));
    expect(sent).toEqual(["\x1b[M ))", "\x1b[M#))"]);
  });

  it("a disposed terminal reports nothing", () => {
    set(CLAUDE);
    fire("mousedown", { ...at(5, 5), buttons: 1 });
    sent = [];
    const other = createTerminal("ghostty", termOptions(null));
    term.dispose();
    fire("mouseup", at(5, 5), document.body);
    expect(sent).toEqual([]);
    term = other; // for afterEach
  });
});

describe("ghostty-web links", () => {
  let opened: string[];
  beforeEach(() => {
    opened = [];
    term.setLinkHandler((url) => opened.push(url));
  });
  const click = (cell: MouseEventInit, init: MouseEventInit = {}) => {
    fire("mousedown", { ...cell, ...init, buttons: 1 });
    fire("mouseup", { ...cell, ...init });
    fire("click", { ...cell, detail: 1, ...init });
  };

  it("a click on an address opens it, with or without ⌘", () => {
    set("See https://a.com/x now");
    click(at(8, 1));
    click(at(8, 1), { metaKey: true });
    click(at(2, 1));
    expect(opened).toEqual(["https://a.com/x", "https://a.com/x"]);
  });

  it("also in a program that tracks the mouse, which still gets the click", () => {
    set(`${CLAUDE}\x1b[HSee \x1b]8;id=1;https://a.com/x\x07https://a.com/x\x1b]8;;\x07 now`);
    click(at(8, 1));
    expect(opened).toEqual(["https://a.com/x"]);
    expect(sent).toEqual(["\x1b[<0;8;1M", "\x1b[<0;8;1m"]);
  });

  it("a wrapped address opens whole, from any of its rows", () => {
    const url = `https://a.com/${"segment/".repeat(12)}end`;
    set(`${CLAUDE}\x1b[H\x1b]8;id=1;${url}\x07${url.slice(0, 80)}\x1b]8;;\x07\r\n  \x1b]8;id=1;${url}\x07${url.slice(80)}\x1b]8;;\x07 now`);
    click(at(5, 1));
    click(at(5, 2));
    expect(opened).toEqual([url, url]);
  });

  it("a drag, a second click, ⌥, ⌃, ⇧ or another button opens nothing", () => {
    set("https://a.com/x");
    fire("mousedown", { ...at(3, 1), buttons: 1 });
    fire("mouseup", at(9, 1));
    fire("click", { ...at(9, 1), detail: 1 });
    click(at(3, 1), { detail: 2 });
    for (const init of [{ altKey: true }, { ctrlKey: true }, { shiftKey: true }, { button: 1 }]) click(at(3, 1), init);
    expect(opened).toEqual([]);
  });

  it("the row under the pointer after scrolling back", () => {
    for (let i = 0; i < 100; i++) set(`https://a.com/${i}\r\n`);
    // 101 rows with the cursor's; 24 fit, so the top one shows 77.
    click(at(3, 1));
    canvas.dispatchEvent(new WheelEvent("wheel", { bubbles: true, cancelable: true, deltaY: -10, deltaMode: WheelEvent.DOM_DELTA_LINE }));
    return vi.waitFor(() => {
      opened.splice(1);
      click(at(3, 1));
      expect(opened).toEqual(["https://a.com/77", "https://a.com/67"]);
    });
  });
});
