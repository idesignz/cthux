import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { afterInput, clearUnsent, dropPending, forgetSession, hasUnsent, markInput, markRecalled, keepSessions, noteRun, onUnsent, rememberIn, tellUnsent } from "./unsent";

describe("afterInput", () => {
  it("after_input_table", () => {
    const rows: [string, boolean, boolean][] = [
      // data, before, after
      ["\r", true, false],
      ["\r", false, false],
      ["\x03", true, false],
      ["\x15", true, false],
      ["a", false, true],
      ["abc", false, true],
      ["ä", false, true],
      ["\x1b[A", true, true],
      ["\x1b[A", false, false],
      ["\x1b", false, false],
      ["\x1b\r", false, false],
      ["\x1bb", true, true],
      ["\x1b[200~pasted text\x1b[201~", false, true],
      ["\x1b[200~\x1b[201~", false, true],
      ["\x7f", true, true],
      ["\x7f", false, false],
      ["", true, true],
      ["", false, false],
      ["\t", false, true],
      [" ", false, true],
    ];
    for (const [data, before, after] of rows) {
      expect(afterInput(before, data), `${JSON.stringify(data)} from ${before}`).toBe(after);
    }
  });
});

describe("what was typed", () => {
  beforeEach(() => {
    forgetSession("a");
    forgetSession("b");
  });

  it("is kept per session until it is sent or cleared", () => {
    expect(hasUnsent("a")).toBe(false);
    markInput("a", "h");
    markInput("a", "i");
    markInput("b", "\x7f");
    expect(hasUnsent("a")).toBe(true);
    expect(hasUnsent("b")).toBe(false);
    markInput("a", "\x1b[D");
    expect(hasUnsent("a")).toBe(true);
    markInput("a", "\r");
    expect(hasUnsent("a")).toBe(false);
    markInput("a", "x");
    clearUnsent("a");
    expect(hasUnsent("a")).toBe(false);
  });

  /** Whether text is left after these keys and Return. */
  const left = (...keys: string[]) => {
    forgetSession("a");
    for (const k of [...keys, "\r"]) markInput("a", k);
    return hasUnsent("a");
  };
  const typed = (text: string) => [...text];

  it("stays when Return only picks a file or breaks the line", () => {
    expect(left(...typed("see @src/a"))).toBe(true);
    expect(left(...typed("@"))).toBe(true);
    expect(left(...typed("first line\\"))).toBe(true);
    // The next Return sends it, unless there is another one of these.
    expect(left(...typed("see @src/a"), "\r")).toBe(false);
    expect(left(...typed("one\\"), "\r", ...typed("two\\"))).toBe(true);
    expect(left(...typed("one\\"), "\r", ...typed("two"))).toBe(false);
    // Down and up go through the file menu.
    forgetSession("a");
    for (const k of typed("@sr")) markInput("a", k);
    markRecalled("a");
    markInput("a", "\x1b[B");
    markInput("a", "\r");
    expect(hasUnsent("a")).toBe(true);
    // Pasted.
    expect(left("\x1b[200~look at\n@src/a\x1b[201~")).toBe(true);
  });

  it("goes with every other Return", () => {
    for (const text of ["fix it", "/clear", "/model", "mail me@home.de", "@src/a now", "a \\ b", "\\@", ""]) {
      expect(left(...typed(text)), text).toBe(false);
    }
    // Picked with Tab, or the line was broken with Shift+Return after it.
    expect(left(...typed("@sr"), "\t")).toBe(false);
    expect(left(...typed("@sr"), "\x1b\r", ...typed("go"))).toBe(false);
    // Deleted again, or the whole line; and back into the word.
    expect(left(...typed("one\\"), "\x7f")).toBe(false);
    expect(left(...typed("@"), "\x7f", ...typed("x"))).toBe(false);
    expect(left(...typed("@src"), "\x15", ...typed("x"))).toBe(false);
    expect(left(...typed("@src"), "\x03", ...typed("x"))).toBe(false);
    expect(left(...typed("@src "), "\x7f")).toBe(true);
    // An issue was typed in by the app, or the session ended.
    for (const end of [clearUnsent, forgetSession]) {
      forgetSession("a");
      for (const k of typed("@src")) markInput("a", k);
      end("a");
      for (const k of typed("x\r")) markInput("a", k);
      expect(hasUnsent("a")).toBe(false);
    }
    // Only the end of a long text is kept, and it still tells.
    expect(left("x".repeat(500), ...typed("\\"))).toBe(true);
    expect(left("@" + "x".repeat(500), ...typed(" done"))).toBe(false);
  });

  it("is set by a recalled prompt or suggestion", () => {
    markRecalled("a");
    expect(hasUnsent("a")).toBe(true);
    markInput("a", "\r");
    expect(hasUnsent("a")).toBe(false);
  });

  it("ends with each restart of the session, not with other news of it", () => {
    noteRun("a", 1);
    markInput("a", "x");
    noteRun("a", 1);
    expect(hasUnsent("a")).toBe(true);
    noteRun("a", 2);
    expect(hasUnsent("a")).toBe(false);
  });

  it("is forgotten with the session", () => {
    markInput("a", "x");
    dropPending.begin("a");
    forgetSession("a");
    expect(hasUnsent("a")).toBe(false);
    expect(dropPending.has("a")).toBe(false);
  });
});

describe("dropPending", () => {
  beforeEach(() => forgetSession("a"));

  it("needs an end for every begin", () => {
    expect(dropPending.has("a")).toBe(false);
    dropPending.begin("a");
    dropPending.begin("a");
    dropPending.end("a");
    expect(dropPending.has("a")).toBe(true);
    dropPending.end("a");
    expect(dropPending.has("a")).toBe(false);
    dropPending.end("a");
    dropPending.begin("a");
    expect(dropPending.has("a")).toBe(true);
  });
});

describe("telling rlyehd", () => {
  let told: [string, boolean][] = [];
  const settled = () => new Promise((done) => setTimeout(done));
  beforeEach(() => {
    forgetSession("a");
    told = [];
    onUnsent(async (id, unsent) => void told.push([id, unsent]));
  });
  afterEach(() => onUnsent(null));

  it("tells each change once", async () => {
    markInput("a", "h");
    markInput("a", "i");
    await settled();
    expect(told).toEqual([["a", true]]);
    markInput("a", "\r");
    markInput("a", "\r");
    await settled();
    expect(told).toEqual([["a", true], ["a", false]]);
    markRecalled("a");
    await settled();
    clearUnsent("a");
    await settled();
    expect(told.slice(2)).toEqual([["a", true], ["a", false]]);
  });

  it("tells the latest value, one call at a time", async () => {
    let release = () => {};
    onUnsent((id, unsent) => {
      told.push([id, unsent]);
      return new Promise((done) => (release = done));
    });
    markInput("a", "x");
    await settled();
    markInput("a", "\r");
    await settled();
    expect(told).toEqual([["a", true]]);
    release();
    await settled();
    expect(told).toEqual([["a", true], ["a", false]]);
    release();
  });

  it("goes on after a failed call", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    onUnsent(() => Promise.reject(new Error("gone")));
    markInput("a", "x");
    await settled();
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
    onUnsent(async (id, unsent) => void told.push([id, unsent]));
    markInput("a", "\r");
    await settled();
    expect(told).toEqual([["a", false]]);
  });

  it("tells what it has when asked", async () => {
    tellUnsent("a");
    await settled();
    markInput("a", "x");
    await settled();
    tellUnsent("a");
    await settled();
    expect(told).toEqual([["a", false], ["a", true], ["a", true]]);
  });

  it("tells nothing for an ended session", async () => {
    markInput("a", "x");
    await settled();
    forgetSession("a");
    await settled();
    expect(told).toEqual([["a", true]]);
  });
});

describe("across a restart of the app", () => {
  const saved = new Map<string, string>();
  const storage = {
    getItem: (k: string) => saved.get(k) ?? null,
    setItem: (k: string, v: string) => void saved.set(k, v),
  };
  /** The app starts: only what is saved is left. */
  const reopened = () => {
    rememberIn(null);
    for (const id of ["a", "b"]) forgetSession(id);
    rememberIn(storage);
  };
  beforeEach(() => {
    saved.clear();
    reopened();
  });
  afterEach(() => {
    rememberIn(null);
    for (const id of ["a", "b"]) forgetSession(id);
  });

  it("unsent text is still known", () => {
    noteRun("a", 2);
    markInput("a", "x");
    markInput("b", "x");
    markInput("b", "\r");
    reopened();
    expect([hasUnsent("a"), hasUnsent("b")]).toEqual([true, false]);
    noteRun("a", 2);
    expect(hasUnsent("a")).toBe(true);
    markInput("a", "\r");
    reopened();
    expect(hasUnsent("a")).toBe(false);
  });

  it("a session restarted meanwhile has an empty prompt", () => {
    noteRun("a", 2);
    markInput("a", "x");
    reopened();
    noteRun("a", 3);
    expect(hasUnsent("a")).toBe(false);
  });

  it("sessions that are gone are forgotten", () => {
    markInput("a", "x");
    markInput("b", "x");
    reopened();
    keepSessions(["b"]);
    reopened();
    expect([hasUnsent("a"), hasUnsent("b")]).toEqual([false, true]);
  });

  it("a damaged entry is no unsent text", () => {
    for (const bad of ["{", "[1]", "null", '{"a":"x"}']) {
      for (const k of [...saved.keys(), "cthux.unsent"]) saved.set(k, bad);
      reopened();
      expect(hasUnsent("a")).toBe(false);
    }
  });
});
