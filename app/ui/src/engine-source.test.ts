import { describe, expect, it } from "vitest";
import { Terminal } from "@xterm/xterm";
import { createTerminal, termOptions } from "./engine";

// TerminalView drops the engine's answers to queries in a replay
// (ReplayGate); that needs each engine to say where its data comes from.
// ghostty-web answers inside write() (needs a DOM to open; see engine.ts).
describe("xterm.js data sources", () => {
  const enc = new TextEncoder();

  it("its answers to queries are the terminal's", async () => {
    const t = createTerminal("xterm", termOptions(null));
    const got: string[] = [];
    t.onData((d, source) => got.push(`${source} ${JSON.stringify(d)}`));
    await new Promise<void>((done) => t.write(enc.encode("\x1b[6n\x1b[c"), done));
    expect(got).toEqual(['terminal "\\u001b[1;1R"', 'terminal "\\u001b[?1;2c"']);
    t.dispose();
  });

  it("still reports user input right before onData (the internal hook engine.ts uses)", async () => {
    const t = new Terminal();
    const core = (t as unknown as { _core: { coreService: { onUserInput: (cb: () => void) => unknown } } })._core;
    let user = false;
    core.coreService.onUserInput(() => (user = true));
    const got: [string, boolean][] = [];
    t.onData((d) => {
      got.push([d, user]);
      user = false;
    });
    await new Promise<void>((done) => t.write("\x1b[6n", done));
    t.input("typed", true);
    expect(got).toEqual([
      ["\x1b[1;1R", false],
      ["typed", true],
    ]);
    t.dispose();
  });
});
