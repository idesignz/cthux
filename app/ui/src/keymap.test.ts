import { describe, expect, it } from "vitest";
import { classifyKey, isAnswerKey, isComposingKey, terminalText, type KeyLike } from "./keymap";

const k = (p: Partial<KeyLike>): KeyLike => ({
  key: "",
  code: "",
  metaKey: false,
  altKey: false,
  ctrlKey: false,
  shiftKey: false,
  ...p,
});

describe("classifyKey", () => {
  it("sends Escape to the terminal", () => {
    expect(classifyKey(k({ key: "Escape", code: "Escape" }))).toEqual({ kind: "terminal" });
  });

  it("sends German ⌥L (@) to the terminal", () => {
    expect(classifyKey(k({ key: "@", code: "KeyL", altKey: true }))).toEqual({ kind: "terminal" });
  });

  it("⌘T is new-session", () => {
    expect(classifyKey(k({ key: "t", code: "KeyT", metaKey: true }))).toEqual({ kind: "app", action: "new-session" });
  });

  it("⌘↩ toggles full size, ⌘0 fits the view, ⌘1…⌘9 pick a workspace", () => {
    expect(classifyKey(k({ key: "Enter", code: "Enter", metaKey: true }))).toEqual({ kind: "app", action: "toggle-fullsize" });
    expect(classifyKey(k({ key: "0", code: "Digit0", metaKey: true }))).toEqual({ kind: "app", action: "fit-view" });
    expect(classifyKey(k({ key: "3", code: "Digit3", metaKey: true }))).toEqual({ kind: "app", action: "workspace-3" });
    expect(classifyKey(k({ key: "1", code: "Digit1", metaKey: true }))).toEqual({ kind: "app", action: "workspace-1" });
  });

  it("⌘B toggles the sidebar, Ctrl-B goes to the terminal", () => {
    expect(classifyKey(k({ key: "b", code: "KeyB", metaKey: true }))).toEqual({ kind: "app", action: "toggle-sidebar" });
    expect(classifyKey(k({ key: "b", code: "KeyB", ctrlKey: true }))).toEqual({ kind: "terminal" });
  });

  it("⌘J goes to the next one that waits, Ctrl-J to the terminal", () => {
    expect(classifyKey(k({ key: "j", code: "KeyJ", metaKey: true }))).toEqual({ kind: "app", action: "next-waiting" });
    expect(classifyKey(k({ key: "j", code: "KeyJ", ctrlKey: true }))).toEqual({ kind: "terminal" });
  });

  it("⌘, opens the settings, a comma goes to the terminal", () => {
    expect(classifyKey(k({ key: ",", code: "Comma", metaKey: true }))).toEqual({ kind: "app", action: "settings" });
    expect(classifyKey(k({ key: ",", code: "Comma" }))).toEqual({ kind: "terminal" });
  });

  it("⌘1 is no longer focus-pane, and ⌘\\ no longer toggles a split", () => {
    expect(classifyKey(k({ key: "1", code: "Digit1", metaKey: true }))).not.toEqual({ kind: "app", action: "focus-pane-1" });
    expect(classifyKey(k({ key: "\\", code: "Backslash", metaKey: true }))).toEqual({ kind: "native" });
  });

  it("sends Ctrl-C to the terminal", () => {
    expect(classifyKey(k({ key: "c", code: "KeyC", ctrlKey: true }))).toEqual({ kind: "terminal" });
  });

  it("sends a plain t to the terminal", () => {
    expect(classifyKey(k({ key: "t", code: "KeyT" }))).toEqual({ kind: "terminal" });
  });

  it("⌘C / ⌘V are copy / paste", () => {
    expect(classifyKey(k({ key: "c", code: "KeyC", metaKey: true }))).toEqual({ kind: "app", action: "copy" });
    expect(classifyKey(k({ key: "v", code: "KeyV", metaKey: true }))).toEqual({ kind: "app", action: "paste" });
  });

  it("leaves other ⌘ keys to the app menu, so ⌘Q quits", () => {
    expect(classifyKey(k({ key: "q", code: "KeyQ", metaKey: true }))).toEqual({ kind: "native" });
    expect(classifyKey(k({ key: "w", code: "KeyW", metaKey: true }))).toEqual({ kind: "native" });
    expect(classifyKey(k({ key: "T", code: "KeyT", metaKey: true, shiftKey: true }))).toEqual({ kind: "native" });
  });

  it("sends ⌘← and ⌘⌫ to the terminal (as Ghostty does on macOS)", () => {
    expect(classifyKey(k({ key: "ArrowLeft", code: "ArrowLeft", metaKey: true }))).toEqual({ kind: "terminal" });
    expect(classifyKey(k({ key: "Backspace", code: "Backspace", metaKey: true }))).toEqual({ kind: "terminal" });
  });
});

describe("terminalText", () => {
  it("sends the character an ⌥ combination types on the German layout", () => {
    expect(terminalText(k({ key: "@", code: "KeyL", altKey: true }))).toBe("@");
    expect(terminalText(k({ key: "[", code: "Digit5", altKey: true }))).toBe("[");
    expect(terminalText(k({ key: "|", code: "Digit7", altKey: true }))).toBe("|");
    expect(terminalText(k({ key: "\\", code: "Digit7", altKey: true, shiftKey: true }))).toBe("\\");
    expect(terminalText(k({ key: "~", code: "KeyN", altKey: true }))).toBe("~");
  });

  it("leaves dead keys to the engine's composition handling", () => {
    expect(terminalText(k({ key: "Dead", code: "KeyN", altKey: true }))).toBeNull();
  });

  it("sends Ctrl-V as ^V", () => {
    expect(terminalText(k({ key: "v", code: "KeyV", ctrlKey: true }))).toBe("\x16");
  });

  it("maps Ghostty's macOS line and word keys", () => {
    expect(terminalText(k({ key: "ArrowLeft", code: "ArrowLeft", metaKey: true }))).toBe("\x01");
    expect(terminalText(k({ key: "ArrowRight", code: "ArrowRight", metaKey: true }))).toBe("\x05");
    expect(terminalText(k({ key: "Backspace", code: "Backspace", metaKey: true }))).toBe("\x15");
    expect(terminalText(k({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }))).toBe("\x1bb");
    expect(terminalText(k({ key: "ArrowRight", code: "ArrowRight", altKey: true }))).toBe("\x1bf");
  });

  it("sends Shift-Tab as CSI Z (ghostty-web sends a plain tab)", () => {
    expect(terminalText(k({ key: "Tab", code: "Tab", shiftKey: true }))).toBe("\x1b[Z");
    expect(terminalText(k({ key: "Tab", code: "Tab" }))).toBeNull();
  });

  it("sends Shift+Enter as ESC CR, the newline Claude Code takes (both engines send a plain CR)", () => {
    expect(terminalText(k({ key: "Enter", code: "Enter", shiftKey: true }))).toBe("\x1b\r");
    expect(terminalText(k({ key: "Enter", code: "NumpadEnter", shiftKey: true }))).toBe("\x1b\r");
    expect(classifyKey(k({ key: "Enter", code: "Enter", shiftKey: true }))).toEqual({ kind: "terminal" });
    // Plain Enter, and Shift+Enter with ⌘, ⌃ or ⌥, stay with the engine.
    expect(terminalText(k({ key: "Enter", code: "Enter" }))).toBeNull();
    expect(terminalText(k({ key: "Enter", code: "Enter", shiftKey: true, metaKey: true }))).toBeNull();
    expect(terminalText(k({ key: "Enter", code: "Enter", shiftKey: true, ctrlKey: true }))).toBeNull();
    expect(terminalText(k({ key: "Enter", code: "Enter", shiftKey: true, altKey: true }))).toBeNull();
  });

  it("leaves everything else to the engine", () => {
    expect(terminalText(k({ key: "Escape", code: "Escape" }))).toBeNull();
    expect(terminalText(k({ key: "t", code: "KeyT" }))).toBeNull();
    expect(terminalText(k({ key: "c", code: "KeyC", ctrlKey: true }))).toBeNull();
    expect(terminalText(k({ key: "ArrowLeft", code: "ArrowLeft" }))).toBeNull();
    expect(terminalText(k({ key: "l", code: "KeyL", ctrlKey: true, altKey: true }))).toBeNull();
  });
});

describe("isComposingKey", () => {
  it("marks IME and dead-key composition events (isComposing or keyCode 229)", () => {
    expect(isComposingKey({ isComposing: true, keyCode: 69 })).toBe(true);
    expect(isComposingKey({ isComposing: false, keyCode: 229 })).toBe(true);
  });

  it("leaves ordinary keys alone", () => {
    expect(isComposingKey({ isComposing: false, keyCode: 81 })).toBe(false);
    expect(isComposingKey({})).toBe(false);
  });
});

describe("isAnswerKey", () => {
  const ev = (key: string, p: Partial<KeyboardEvent> = {}) => ({ key, metaKey: false, ctrlKey: false, altKey: false, ...p }) as KeyboardEvent;
  it("answer_keys", () => {
    expect(isAnswerKey(ev("Enter"))).toBe(true);
    expect(isAnswerKey(ev("Escape"))).toBe(true);
    expect(isAnswerKey(ev("1"))).toBe(true);
    expect(isAnswerKey(ev("ArrowDown"))).toBe(false);
    expect(isAnswerKey(ev("a"))).toBe(false);
    expect(isAnswerKey(ev("1", { metaKey: true }))).toBe(false);
    expect(isAnswerKey(ev("1", { ctrlKey: true }))).toBe(false);
    expect(isAnswerKey(ev("1", { altKey: true }))).toBe(false);
  });
});
