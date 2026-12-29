// @vitest-environment jsdom
import { beforeAll, describe, expect, it, vi } from "vitest";
import { createTerminal, prepareEngine, termOptions } from "./engine";

// ghostty-web 0.4.0 gives a new terminal the memory of a closed one without
// clearing it. After emoji or combined characters, which Claude prints all
// the time, that terminal then fails with "memory access out of bounds" or
// never returns, and the whole window hangs. So each gets a memory of its own.
beforeAll(async () => {
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (o, k: string) => o[k] ?? (k === "measureText" ? () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 3 }) : () => {}),
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
  await prepareEngine("ghostty");
});

describe("ghostty-web terminals", () => {
  const emoji = new TextEncoder().encode("👨‍👩‍👧‍👦 é ❤️ ".repeat(80));
  const open = () => {
    const host = document.createElement("div");
    document.body.append(host);
    const term = createTerminal("ghostty", termOptions(null));
    term.open(host);
    return { term, host };
  };

  it("one opened after another was closed starts clean", () => {
    for (let i = 0; i < 6; i++) {
      const { term, host } = open();
      expect(() => term.write(emoji)).not.toThrow();
      term.dispose();
      host.remove();
    }
  });

  it("closing one leaves the others alone", () => {
    const kept = open();
    kept.term.write(emoji);
    for (let i = 0; i < 4; i++) {
      const { term, host } = open();
      term.write(emoji);
      term.dispose();
      host.remove();
      expect(() => kept.term.write(emoji)).not.toThrow();
    }
    kept.term.dispose();
    kept.host.remove();
  });
});
