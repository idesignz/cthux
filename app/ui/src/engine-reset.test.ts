import { describe, expect, it } from "vitest";
import { Ghostty } from "ghostty-web";
// @ts-expect-error no @types/node in this browser project; vitest runs in node
import { readFileSync } from "node:fs";
import { RESET_SEQ } from "./stream";

// ghostty-web's VT, headless: the in-band reset a re-attach writes must
// really clear the old screen and scrollback.
describe("RESET_SEQ on ghostty-web's terminal", () => {
  it("clears screen and scrollback before the replay", async () => {
    const wasm = readFileSync(new URL("../../node_modules/ghostty-web/ghostty-vt.wasm", import.meta.url));
    const { instance } = await WebAssembly.instantiate(wasm, { env: { log: () => {} } });
    const t = new Ghostty(instance).createTerminal(40, 5);
    const line = (y: number) =>
      (t.getLine(y) ?? [])
        .map((c) => (c.codepoint ? String.fromCodePoint(c.codepoint) : " "))
        .join("")
        .trimEnd();
    const enc = new TextEncoder();
    for (let i = 0; i < 30; i++) t.write(enc.encode(`old ${i}\r\n`));
    t.update();
    expect(t.getScrollbackLength()).toBeGreaterThan(0);

    t.write(RESET_SEQ);
    t.write(enc.encode("replay"));
    t.update();
    expect(t.getScrollbackLength()).toBe(0);
    expect([line(0), line(1), line(4)]).toEqual(["replay", "", ""]);
    t.free();
  });
});
