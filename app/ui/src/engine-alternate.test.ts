// @vitest-environment jsdom
import { beforeAll, describe, expect, it, vi } from "vitest";
import { createTerminal, prepareEngine, termOptions } from "./engine";

beforeAll(async () => {
  const ctx = new Proxy({} as Record<string, unknown>, {
    get: (o, k: string) => o[k] ?? (k === "measureText" ? () => ({ width: 8, actualBoundingBoxAscent: 10, actualBoundingBoxDescent: 3 }) : () => {}),
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(ctx as never);
  window.matchMedia ??= (() => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} })) as never;
  await prepareEngine("ghostty");
});

describe.each(["ghostty", "xterm"] as const)("%s", (engine) => {
  it("tells whether the program uses the alternate screen", async () => {
    const host = document.createElement("div");
    document.body.append(host);
    const term = createTerminal(engine, termOptions(null));
    term.open(host);
    const write = (s: string) => new Promise<void>((r) => term.write(new TextEncoder().encode(s), r));
    await write("hello");
    expect(term.alternate).toBe(false);
    await write("\x1b[?1049h");
    expect(term.alternate).toBe(true);
    await write("\x1b[?1049l");
    expect(term.alternate).toBe(false);
    term.dispose();
    host.remove();
  });
});
