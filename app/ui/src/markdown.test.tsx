// @vitest-environment jsdom
import { cleanup, fireEvent, render, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { openLink } from "./bridge";
import { InlineMarkdown, Markdown, Repo } from "./Markdown";

vi.mock("./bridge", () => ({ openLink: vi.fn() }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const show = (text: string) => render(<Markdown text={text} />).container;
const showInline = (text: string) => render(<InlineMarkdown text={text} />).container;
const texts = (box: HTMLElement, selector: string) => [...box.querySelectorAll(selector)].map((el) => el.textContent);

it("formats a message", () => {
  const box = show("**A**\n- `x`\n- two\n\n```\nls\n```");
  expect(texts(box, "strong")).toEqual(["A"]);
  expect(texts(box, "li")).toEqual(["x", "two"]);
  expect(texts(box, "li code")).toEqual(["x"]);
  expect(box.querySelector("pre")!.textContent).toContain("ls");
});

it("shows a table", () => {
  const box = show("| a | b |\n|---|---|\n| 1 | 2 |");
  expect(texts(box, ".md-table table td")).toEqual(["1", "2"]);
});

it("keeps single line breaks", () => {
  expect(show("one\ntwo").querySelectorAll("br")).toHaveLength(1);
});

it("shows HTML as text", () => {
  const box = show("<img src=x onerror=y> <b>hi</b>");
  expect(box.querySelector("img, b")).toBeNull();
  expect(box.textContent).toContain("<b>hi</b>");
});

it("makes an image a link", () => {
  const box = show("![shot](https://x.test/i.png)");
  expect(box.querySelector("img")).toBeNull();
  fireEvent.click(within(box).getByRole("button", { name: "shot" }));
  expect(openLink).toHaveBeenCalledWith("https://x.test/i.png");
});

it("makes a badge one link", () => {
  const box = show("[![build](https://x.test/i.png)](https://x.test/b)");
  fireEvent.click(within(box).getByRole("button", { name: "build" }));
  expect(vi.mocked(openLink).mock.calls).toEqual([["https://x.test/b"]]);
});

it("says where a link goes", () => {
  const box = show("[docs](https://x.test/d) and https://x.test/1.");
  expect(within(box).getAllByRole("button").map((b) => b.title)).toEqual(["Open https://x.test/d", "Open https://x.test/1"]);
});

it("links to the web only", () => {
  const box = show("[a.ts](src/a.ts) [b](javascript:x)");
  expect(box.querySelector("button, a")).toBeNull();
  expect(box.textContent).toBe("a.ts b");
});

it("leaves single tildes alone", () => {
  const box = show("~/a and b~");
  expect(box.querySelector("del")).toBeNull();
  expect(box.textContent).toBe("~/a and b~");
});

it("formats inside a line", () => {
  const box = showInline("**A** or `B`?");
  expect(texts(box, "strong, code")).toEqual(["A", "B"]);
  expect(box.querySelector("p")).toBeNull();
});

it.each(["2. A?", "- A?", "# A?"])("keeps the start of the line %s", (text) => {
  const box = showInline(text);
  expect(box.querySelector("ol, ul, h1")).toBeNull();
  expect(box.textContent).toBe(text);
});

it.each([Markdown, InlineMarkdown])("links a web address in backticks", (Shown) => {
  const box = render(<Shown text="Open `http://localhost:1/x`, not `npm test`" />).container;
  fireEvent.click(within(box).getByRole("button"));
  expect(vi.mocked(openLink).mock.calls).toEqual([["http://localhost:1/x"]]);
  expect(texts(box, "code")).toEqual(["http://localhost:1/x", "npm test"]);
});

it("keeps the lines of a block of HTML", () => {
  const html = "<details>\n<summary>x</summary>\n    two\n</details>";
  const box = show(`Look:\n\n${html}`);
  expect(texts(box, ".md-html")).toEqual([html]);
});

it("keeps the numbers of a list", () => {
  const box = show("1. a\n3. c\n   - x\n5) e");
  expect([...box.querySelectorAll<HTMLLIElement>("ol > li")].map((li) => li.value)).toEqual([1, 3, 5]);
});

describe("numbers", () => {
  const linksIn = (text: string, repo: string | null, Shown = Markdown) => {
    const box = render(
      <Repo value={repo}>
        <Shown text={text} />
      </Repo>,
    ).container;
    expect(box.textContent).toBe(text.replace(/`/g, ""));
    return [...box.querySelectorAll("button")].map((b) => [b.textContent, b.title.replace("Open ", "")]);
  };
  const HUB = "https://github.com/o/r";
  const LAB = "https://git.example.com/g/s/r";

  it.each([Markdown, InlineMarkdown])("links those of GitHub", (Shown) => {
    expect(linksIn("PR #196 (#7), see a/b.c#12.", HUB, Shown)).toEqual([
      ["#196", `${HUB}/issues/196`],
      ["#7", `${HUB}/issues/7`],
      ["a/b.c#12", "https://github.com/a/b.c/issues/12"],
    ]);
  });

  it("links those of GitLab", () => {
    expect(linksIn("MR !12 for #7, and x/y/z!3", LAB)).toEqual([
      ["!12", `${LAB}/-/merge_requests/12`],
      ["#7", `${LAB}/-/issues/7`],
      ["x/y/z!3", "https://git.example.com/x/y/z/-/merge_requests/3"],
    ]);
  });

  it("links both of a pair", () => {
    expect(linksIn("#12/#13, #14-#15", HUB).map(([number]) => number)).toEqual(["#12", "#13", "#14", "#15"]);
    expect(linksIn("!12/!13", LAB).map(([number]) => number)).toEqual(["!12", "!13"]);
  });

  it("links nothing for an address that is none", () => {
    expect(linksIn("#196", "https://gitlab.2/g/r")).toEqual([]);
  });

  it("leaves other text alone", () => {
    expect(linksIn("`#196` a#1 #1a #0 ##2 C# 3 ../x#4 a/b/c#5 github.com/o/r#6 !12", HUB)).toEqual([]);
    expect(linksIn("#196 and !12", null)).toEqual([]);
  });

  it("keeps the target of a link", () => {
    const box = render(
      <Repo value={HUB}>
        <Markdown text="[PR #5](https://x.test/5)" />
      </Repo>,
    ).container;
    expect(within(box).getAllByRole("button").map((b) => b.title)).toEqual(["Open https://x.test/5"]);
  });
});

describe("a text that can't be formatted", () => {
  // The formatter runs out of stack.
  const deep = `${">".repeat(20_000)} still here`;

  it("is shown as it is", () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    expect(show(deep).textContent).toBe(deep);
    errors.mockRestore();
  });

  it("doesn't stay when another one comes", () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const { container, rerender } = render(<Markdown text={deep} />);
    rerender(<Markdown text="**fine**" />);
    expect(texts(container, "strong")).toEqual(["fine"]);
    errors.mockRestore();
  });
});
