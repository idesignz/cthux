// @vitest-environment jsdom
import { beforeAll, describe, expect, it, vi } from "vitest";
import { createTerminal, prepareEngine, termOptions } from "./engine";

// A dead key or IME composition on ghostty-web never reaches its custom key
// handler, so the handler (which tells the app the user typed) has to be
// asked from engine.ts's own capture guard.
beforeAll(async () => {
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (o, k: string) => o[k] ?? (k === "measureText" ? () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 3 }) : () => {}),
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
  await prepareEngine("ghostty");
});

describe("ghostty-web composition keys", () => {
  it("the key handler is asked once per key, composing or not", () => {
    const host = document.createElement("div");
    document.body.append(host);
    const term = createTerminal("ghostty", termOptions(null));
    term.open(host);
    const seen: string[] = [];
    term.setKeyHandler((e) => (seen.push(`${e.key}${e.isComposing ? " composing" : ""}`), "terminal"));
    const key = (init: KeyboardEventInit) => host.querySelector("canvas")!.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
    key({ key: "Dead", isComposing: true });
    key({ key: "e", keyCode: 229 });
    key({ key: "a" });
    expect(seen).toEqual(["Dead composing", "e", "a"]);
    term.dispose();
    host.remove();
  });
});

describe("ghostty-web and the window's own shortcuts", () => {
  /** A terminal in the page, and what a key on it looks like behind the guard and at the window. */
  const mount = () => {
    const host = document.createElement("div");
    document.body.append(host);
    const term = createTerminal("ghostty", termOptions(null));
    term.open(host);
    const press = (init: KeyboardEventInit) => {
      const seen = { guard: false, window: null as boolean | null };
      // Added after the guard, so it runs right behind it.
      const behind = (e: Event) => void (seen.guard = e.defaultPrevented);
      const atWindow = (e: Event) => void (seen.window = e.defaultPrevented);
      host.addEventListener("keydown", behind, { capture: true });
      window.addEventListener("keydown", atWindow);
      host.querySelector("canvas")!.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
      host.removeEventListener("keydown", behind, { capture: true });
      window.removeEventListener("keydown", atWindow);
      return seen;
    };
    return { host, term, press };
  };
  const CMD_RETURN: KeyboardEventInit = { key: "Enter", code: "Enter", metaKey: true };

  it("a_handled_key_is_prevented_even_when_the_terminal_goes", () => {
    const { host, term, press } = mount();
    // What ⌘↩ does: the canvas, and the terminal in it, make way for full-size.
    term.setKeyHandler(() => {
      term.dispose();
      host.remove();
      return "handled";
    });
    expect(press(CMD_RETURN).window).toBe(true);
  });

  it("the_guard_leaves_every_other_key_alone", () => {
    const { host, term, press } = mount();
    term.setKeyHandler(() => "terminal");
    expect(press({ key: "a", code: "KeyA" }).guard).toBe(false);
    expect(press({ key: "Enter", code: "Enter" }).guard).toBe(false);
    // The app menu's: not even ghostty-web gets it.
    term.setKeyHandler(() => "native");
    expect(press({ key: "q", code: "KeyQ", metaKey: true })).toEqual({ guard: false, window: null });
    term.dispose();
    host.remove();
  });
});
