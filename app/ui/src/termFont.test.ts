// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TermOptions } from "./engine";
import { withFont } from "./termFont";

const o = { fontSize: 13, fontFamily: '"JetBrains Mono", Menlo, monospace' } as TermOptions;
/** jsdom has no document.fonts. */
const stubFonts = (load: (font: string) => Promise<unknown>) =>
  Object.defineProperty(document, "fonts", { value: { load }, configurable: true });

afterEach(() => {
  vi.useRealTimers();
  Reflect.deleteProperty(document, "fonts");
});

describe("withFont", () => {
  it("loads_regular_and_bold", async () => {
    const asked: string[] = [];
    let arrive = () => {};
    stubFonts((font) => {
      asked.push(font);
      return new Promise<void>((r) => (arrive = r));
    });
    let got: TermOptions | null = null;
    const done = withFont(o).then((r) => (got = r));
    expect(asked).toEqual([`13px ${o.fontFamily}`, `bold 13px ${o.fontFamily}`]);
    arrive(); // only the bold one: the regular one is still on its way
    await new Promise((r) => setTimeout(r, 5));
    expect(got).toBeNull();
    stubFonts(async () => {});
    expect(await withFont(o)).toBe(o);
    void done;
  });

  it("opens_without_the_fonts_api", async () => {
    expect(await withFont(o)).toBe(o);
  });

  it("a_font_that_never_answers_waits_2_s", async () => {
    vi.useFakeTimers();
    stubFonts(() => new Promise(() => {}));
    let got: TermOptions | null = null;
    void withFont(o).then((r) => (got = r));
    await vi.advanceTimersByTimeAsync(1999);
    expect(got).toBeNull();
    await vi.advanceTimersByTimeAsync(1);
    expect(got).toBe(o);
  });

  it("a_font_that_fails_still_opens", async () => {
    stubFonts(() => Promise.reject(new Error("no font")));
    expect(await withFont(o)).toBe(o);
  });
});
