// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { saveEngine, savedEngine, termOptions } from "./engine";

beforeEach(() => localStorage.clear());

describe("the engine", () => {
  it("xterm_is_the_default", () => {
    expect(savedEngine()).toBe("xterm");
  });

  it("a_saved_choice_is_kept", () => {
    saveEngine("ghostty");
    expect(savedEngine()).toBe("ghostty");
    saveEngine("xterm");
    expect(savedEngine()).toBe("xterm");
  });
});

describe("termOptions", () => {
  it("defaults_look_like_cmux", () => {
    const o = termOptions(null);
    expect(o.theme).toEqual({
      background: "#1e1e1e", foreground: "#ffffff", cursor: "#39ff9f", selectionBackground: "rgba(57, 255, 159, 0.3)",
      black: "#1d1f21", red: "#cc6666", green: "#b5bd68", yellow: "#f0c674",
      blue: "#81a2be", magenta: "#b294bb", cyan: "#8abeb7", white: "#c5c8c6",
      brightBlack: "#666666", brightRed: "#d54e53", brightGreen: "#b9ca4a", brightYellow: "#e7c547",
      brightBlue: "#7aa6da", brightMagenta: "#c397d8", brightCyan: "#70c0b1", brightWhite: "#eaeaea",
    });
    expect(o.fontFamily).toBe('"JetBrains Mono", Menlo, monospace');
    expect(o.fontSize).toBe(13);
  });

  it("the_ghostty_config_wins", () => {
    const o = termOptions({ font_family: "Iosevka", font_size: 15, background: "#101010", foreground: "#dddddd" });
    expect(o.theme.background).toBe("#101010");
    expect(o.theme.foreground).toBe("#dddddd");
    expect(o.fontFamily).toBe('"Iosevka", "JetBrains Mono", Menlo, monospace');
    expect(o.fontSize).toBe(15);
  });
});
