import { describe, expect, it } from "vitest";
import { urlAt, type Row } from "./links";

/** Rows of `cols` cells; `~` under a cell in `marks` means the program marked it as a link. */
function screen(cols: number, ...lines: { text: string; marks?: string; wrapped?: boolean }[]) {
  const rows: Row[] = lines.map((l) => ({
    text: l.text.padEnd(cols),
    linked: (x) => l.marks?.[x] === "~",
    wrapped: l.wrapped ?? false,
  }));
  return (x: number, y: number) => urlAt((i) => rows[i] ?? null, x, y);
}

describe("urlAt", () => {
  it("the address under the pointer, and nothing beside it", () => {
    const at = screen(60, { text: "See https://a.com/x and http://b.org/y?q=1#z now" });
    expect(at(3, 0)).toBeNull();
    expect(at(4, 0)).toBe("https://a.com/x");
    expect(at(18, 0)).toBe("https://a.com/x");
    expect(at(19, 0)).toBeNull();
    expect(at(30, 0)).toBe("http://b.org/y?q=1#z");
    expect(at(5, 7)).toBeNull();
  });

  it("without the punctuation around it", () => {
    const one = (text: string) => screen(60, { text })(text.indexOf("http") + 2, 0);
    expect(one("Docs (https://a.com/x).")).toBe("https://a.com/x");
    expect(one("Foo (https://a.com/Foo_(bar))")).toBe("https://a.com/Foo_(bar)");
    expect(one("[https://a.com/x], then")).toBe("https://a.com/x");
    expect(one('"https://a.com/x"')).toBe("https://a.com/x");
    expect(one("│https://a.com/x│")).toBe("https://a.com/x");
    expect(screen(60, { text: "(https://a.com/x)." })(16, 0)).toBeNull(); // the bracket
  });

  it("only web addresses", () => {
    for (const text of ["file:///etc/passwd", "javascript:alert(1)", "ssh://host", "https://", "a.com/x"]) expect(screen(40, { text })(2, 0)).toBeNull();
  });

  it("one that a program cut short is no address", () => {
    expect(screen(20, { text: "x │ https://exampl…", marks: "    ~~~~~~~~~~~~~~~" })(8, 0)).toBeNull();
  });

  it("across the terminal's own line wrap", () => {
    const at = screen(10, { text: "a https://" }, { text: "example.co", wrapped: true }, { text: "m/x b", wrapped: true }, { text: "c" });
    for (const [x, y] of [[5, 0], [5, 1], [2, 2]]) expect(at(x, y)).toBe("https://example.com/x");
    expect(at(4, 2)).toBeNull();
    expect(at(0, 3)).toBeNull();
  });

  it("across rows without marks that run into the right edge (Claude's echo of a prompt)", () => {
    const at = screen(20, { text: "  - [Docs](https://a" }, { text: "  .com/one/two/three" }, { text: "  /four) now" });
    for (const [x, y] of [[13, 0], [6, 1], [3, 2]]) expect(at(x, y)).toBe("https://a.com/one/two/three/four");
    // It keeps the last column free.
    expect(screen(21, { text: "  - [Docs](https://a" }, { text: "  .com/x" })(3, 1)).toBe("https://a.com/x");
    // Any further from the edge, the address is over.
    expect(screen(25, { text: "  - [Docs](https://a.co" }, { text: "  now" })(13, 0)).toBe("https://a.co");
    // Marks on one side only: the program says it ends there.
    expect(screen(15, { text: "https://a.com/x", marks: "~~~~~~~~~~~~~~~" }, { text: "now" })(3, 0)).toBe("https://a.com/x");
  });

  it("across scrolled-back rows, whose wrap ghostty-web forgets", () => {
    const at = screen(10, { text: "a https://" }, { text: "a.com/x/y/" }, { text: "https://b." }, { text: "org" }, { text: " c" });
    expect(at(4, 0)).toBe("https://a.com/x/y/");
    expect(at(4, 1)).toBe("https://a.com/x/y/");
    expect(at(1, 3)).toBe("https://b.org");
  });

  it("across rows a program wrapped itself, by the marks (as Claude does)", () => {
    const at = screen(
      20,
      { text: "- Docs (https://a.co", marks: "        ~~~~~~~~~~~~" },
      { text: "  m/one/two/three/fo", marks: "  ~~~~~~~~~~~~~~~~~~" },
      { text: "  ur) now", marks: "  ~~" },
    );
    for (const [x, y] of [[9, 0], [6, 1], [3, 2]]) expect(at(x, y)).toBe("https://a.com/one/two/three/four");
    expect(at(0, 1)).toBeNull(); // the indent
    expect(at(6, 2)).toBeNull();
  });

  it("links under each other stay apart", () => {
    const at = screen(
      15,
      { text: "https://a.com/x", marks: "~~~~~~~~~~~~~~~" },
      { text: "https://a.com/y", marks: "~~~~~~~~~~~~~~~" },
      { text: "plain" },
      { text: "https://a.com/z", marks: "~~~~~~~~~~~~~~~" },
      { text: "plain" },
    );
    expect([at(3, 0), at(3, 1), at(3, 3)]).toEqual(["https://a.com/x", "https://a.com/y", "https://a.com/z"]);
    // Short of the edge, the row below is no continuation.
    expect(screen(20, { text: "https://a.com/x", marks: "~~~~~~~~~~~~~~~" }, { text: "more", marks: "~~~~" })(3, 0)).toBe("https://a.com/x");
  });
});
