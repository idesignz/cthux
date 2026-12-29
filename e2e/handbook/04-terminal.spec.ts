import { hideLegend } from "../support/canvas.ts";
import { capture } from "../support/capture.ts";
import { drag, ghosttyConfig, noteKeys, openShell, placeOf, screen, useEngine } from "../support/terminal.ts";
import { expect, test, type Cthux } from "../support/test.ts";

const ENGINES = ["xterm", "ghostty"] as const;

const settings = (cthux: Cthux) => cthux.page.getByRole("dialog", { name: "Settings" });
const engine = (cthux: Cthux, name: "ghostty" | "xterm.js") => settings(cthux).getByRole("radiogroup", { name: "Terminal engine" }).getByRole("radio", { name });

/** The middle of a cell of ghostty's screen, both counted from 0. */
async function cell(cthux: Cthux, col: number, row: number) {
  const box = (await cthux.page.locator(".term-host canvas").boundingBox())!;
  const [rows, cols] = (await cthux.read("size")).trim().split(" ").map(Number) as [number, number];
  return { x: box.x + ((col + 0.5) * box.width) / cols, y: box.y + ((row + 0.5) * box.height) / rows };
}

/** Prints `text` on the first row, and nothing else. */
async function printOnTop(cthux: Cthux, text: string) {
  await cthux.typeInTerminal(` stty size > ~/size; clear; printf '${text}\\n'; echo ok > ~/printed\n`);
  await expect.poll(() => cthux.read("printed")).toBe("ok\n");
}

test("select and copy [terminal.copy, terminal.copy-word]", async ({ cthux }) => {
  await openShell(cthux);
  await cthux.typeInTerminal("echo The build took 12 seconds\n");
  await expect(cthux.row("build", "idle")).toBeVisible();
  // The output, not only the command that was typed.
  await expect(screen(cthux)).toContainText(/seconds[^]*seconds/);
  await drag(cthux, await placeOf(cthux, "took 12 seconds"));
  await hideLegend(cthux);
  await capture(cthux.card("build"), "terminal-selection");
  expect(cthux.recorded().copied).toEqual([]);
  await cthux.page.keyboard.press("Meta+c");
  await expect.poll(() => cthux.recorded().copied).toEqual(["took 12 seconds"]);
  const { from } = await placeOf(cthux, "seconds");
  await cthux.page.mouse.dblclick(from.x, from.y);
  await cthux.page.keyboard.press("Meta+c");
  await expect.poll(() => cthux.recorded().copied.at(-1)).toBe("seconds");
});

test("select and copy in ghostty", async ({ cthux }) => {
  await useEngine(cthux, "ghostty");
  await openShell(cthux);
  await printOnTop(cthux, "The build took 12 seconds");
  await drag(cthux, { from: await cell(cthux, 10, 0), to: await cell(cthux, 24, 0) });
  await cthux.page.keyboard.press("Meta+c");
  await expect.poll(() => cthux.recorded().copied.at(-1)).toBe("took 12 seconds");
});

for (const name of ENGINES) {
  test(`paste in ${name} [terminal.paste, terminal.paste-lines]`, async ({ cthux }) => {
    await useEngine(cthux, name);
    await openShell(cthux);
    cthux.clipboard = { text: "echo one >> ~/pasted\necho two >> ~/pasted" };
    await cthux.page.keyboard.press("Meta+v");
    // A command of its own would have run by the time the next key is through.
    await cthux.typeInTerminal("; cat ~/pasted > ~/seen");
    await cthux.page.waitForTimeout(500);
    expect(await cthux.read("pasted")).toBe("");
    await cthux.page.keyboard.press("Enter");
    await expect.poll(() => cthux.read("seen")).toBe("one\ntwo\n");
  });
}

test("a picture goes to Claude [terminal.paste-image]", async ({ cthux, claude }) => {
  await cthux.invoke("create_session", { name: "fix-login", agent: "claude", cwd: "~" });
  await cthux.row("fix-login").click();
  await claude("fix-login").notesKeys();
  cthux.clipboard = { image: true };
  await cthux.page.keyboard.press("Meta+v");
  // ^V: Claude Code then takes the picture from the clipboard.
  await expect.poll(() => cthux.read("claude-keys")).toBe("\x16");
});

const LINK = "\\033]8;;https://example.com/docs\\033\\\\the docs\\033]8;;\\033\\\\";

test("click a link behind a name [terminal.link]", async ({ cthux }) => {
  await openShell(cthux);
  await printOnTop(cthux, LINK);
  const { from } = await placeOf(cthux, "the docs");
  await cthux.page.mouse.move(from.x, from.y);
  await cthux.page.mouse.click(from.x + 2, from.y);
  await expect.poll(() => cthux.recorded().links).toEqual(["https://example.com/docs"]);
});

test("click a plain address in ghostty [terminal.link-plain]", async ({ cthux }) => {
  await useEngine(cthux, "ghostty");
  await openShell(cthux);
  await printOnTop(cthux, "See https://example.com/docs.");
  const { x, y } = await cell(cthux, 8, 0);
  await cthux.page.mouse.click(x, y);
  await expect.poll(() => cthux.recorded().links).toEqual(["https://example.com/docs"]);
});

/** The numbers that `seq` left on xterm.js's screen, without the command itself. */
const numbers = async (cthux: Cthux) => (await screen(cthux).locator("> div").allTextContents()).map((t) => t.trim()).filter((t) => /^\d+$/.test(t)).map(Number);

async function pointAtTerminal(cthux: Cthux) {
  const box = (await cthux.page.locator(".term-host").boundingBox())!;
  await cthux.page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
}

test("scroll back [terminal.scroll, terminal.scrollback]", async ({ cthux }) => {
  await openShell(cthux);
  await cthux.typeInTerminal("seq 1 12000\n");
  await expect.poll(async () => (await numbers(cthux)).at(-1)).toBe(12000);
  await expect(cthux.row("build", "idle")).toBeVisible();
  await pointAtTerminal(cthux);
  const last = (await numbers(cthux))[0]!;
  await cthux.page.mouse.wheel(0, -200);
  await expect.poll(async () => (await numbers(cthux))[0]).toBeLessThan(last);
  await cthux.page.mouse.wheel(0, -10_000_000);
  // 10,000 lines above the ones on screen.
  await expect.poll(async () => (await numbers(cthux))[0]).toBeLessThan(2000);
  const top = (await numbers(cthux))[0]!;
  const rows = await screen(cthux).locator("> div").count();
  expect(top).toBeGreaterThan(2000 - rows);
  expect(top).toBe(last - 10_000);
});

/** Prints a line each time the test makes the next file. */
const PRINTS = " n=1; while :; do [ -e ~/go-$n ] && { echo more $n; echo $n > ~/went; n=$((n+1)); }; sleep 0.05; done\n";

test("new output while you read further up [terminal.scroll-stays]", async ({ cthux }) => {
  await openShell(cthux);
  await cthux.typeInTerminal("seq 1 200\n");
  await expect.poll(async () => (await numbers(cthux)).at(-1)).toBe(200);
  await cthux.typeInTerminal(PRINTS);
  await pointAtTerminal(cthux);
  await cthux.page.mouse.wheel(0, -10_000);
  await expect.poll(async () => (await numbers(cthux))[0]).toBe(1);
  await cthux.folder("go-1");
  await expect.poll(() => cthux.read("went")).toBe("1\n");
  await cthux.page.waitForTimeout(300);
  expect((await numbers(cthux))[0]).toBe(1);
  await cthux.page.mouse.wheel(0, 10_000);
  await expect(screen(cthux)).toContainText("more 1");
});

test("new output in ghostty [terminal.scroll-jumps]", async ({ cthux }) => {
  await useEngine(cthux, "ghostty");
  await openShell(cthux);
  await printOnTop(cthux, "first");
  await cthux.typeInTerminal("seq 1 200\n");
  await expect(cthux.row("build", "idle")).toBeVisible();
  await cthux.typeInTerminal(PRINTS);
  await pointAtTerminal(cthux);
  /** The start of the top row, copied: ghostty's screen is a picture. */
  const top = async () => {
    await drag(cthux, { from: await cell(cthux, 0, 0), to: await cell(cthux, 4, 0) });
    await cthux.page.keyboard.press("Meta+c");
    return cthux.recorded().copied.at(-1)?.trim();
  };
  await cthux.page.mouse.wheel(0, -100_000);
  await expect.poll(top).toBe("first");
  await cthux.folder("go-1");
  await expect.poll(() => cthux.read("went")).toBe("1\n");
  await expect.poll(async () => Number(await top())).toBeGreaterThan(100);
});

test("keys for the line you type [terminal.line-keys, terminal.word-keys, terminal.delete-line]", async ({ cthux }) => {
  for (const name of ENGINES) {
    await useEngine(cthux, name);
    await openShell(cthux, name);
    const { keyboard } = cthux.page;
    await cthux.typeInTerminal("three four");
    await keyboard.press("Meta+ArrowLeft");
    await keyboard.type("echo one two ");
    await keyboard.press("Meta+ArrowRight");
    await keyboard.type(` five > ~/line-${name}`);
    await keyboard.press("Enter");
    await expect.poll(() => cthux.read(`line-${name}`)).toBe("one two three four five\n");

    await keyboard.type(`echo a d > ~/words-${name}`);
    // Over the file's name, which is more than one word, to the d.
    await keyboard.press("Meta+ArrowLeft");
    await keyboard.press("Alt+ArrowRight");
    await keyboard.press("Alt+ArrowRight");
    await keyboard.press("Alt+ArrowRight");
    await keyboard.press("Alt+ArrowLeft");
    await keyboard.type("b c ");
    await keyboard.press("Enter");
    await expect.poll(() => cthux.read(`words-${name}`)).toBe("a b c d\n");

    await keyboard.type("echo wrong > ~/wrong");
    await keyboard.press("Meta+Backspace");
    await keyboard.type(`echo right > ~/right-${name}`);
    await keyboard.press("Enter");
    await expect.poll(() => cthux.read(`right-${name}`)).toBe("right\n");
    expect(await cthux.read("wrong")).toBe("");
  }
});

test("⇧↩ starts a new line in Claude's prompt [terminal.new-line]", async ({ cthux, claude }) => {
  await cthux.invoke("create_session", { name: "fix-login", agent: "claude", cwd: "~" });
  await cthux.row("fix-login").click();
  await claude("fix-login").notesKeys();
  await cthux.typeInTerminal("a");
  await cthux.page.keyboard.press("Shift+Enter");
  await cthux.page.keyboard.type("b");
  await cthux.page.keyboard.press("Enter");
  // ESC and Return: what Claude Code takes as a new line. A Return alone sends.
  await expect.poll(() => cthux.read("claude-keys")).toBe("a\x1b\rb\r");
});

test("⌥ types the characters of your keyboard [terminal.option-characters]", async ({ cthux }) => {
  for (const name of ENGINES) {
    await useEngine(cthux, name);
    await openShell(cthux, name);
    await noteKeys(cthux, `typed-${name}`);
    // The character is what macOS makes of the key, as of ⌥L on a German keyboard.
    for (const c of "@[]{}|~\\") await cthux.page.keyboard.press(`Alt+${c}`);
    await expect.poll(() => cthux.read(`typed-${name}`)).toBe("@[]{}|~\\");
  }
});

test("Esc and ⌃C reach the program [terminal.interrupt]", async ({ cthux }) => {
  for (const name of ENGINES) {
    await useEngine(cthux, name);
    await openShell(cthux, name);
    await cthux.typeInTerminal(`sleep 1000; echo stopped > ~/stopped-${name}\n`);
    await expect(cthux.row(name, "working")).toBeVisible();
    await cthux.page.keyboard.press("Control+c");
    await expect(cthux.row(name, "idle")).toBeVisible();
    await noteKeys(cthux, `esc-${name}`);
    await cthux.page.keyboard.press("Escape");
    await expect.poll(() => cthux.read(`esc-${name}`)).toBe("\x1b");
  }
});

const styleOf = (cthux: Cthux) =>
  cthux.page.locator(".term-host").evaluate((host) => {
    const { fontFamily, fontSize, color } = getComputedStyle(host.querySelector(".xterm-rows")!);
    return { font: fontFamily.split(",")[0]!.replaceAll('"', ""), size: fontSize, color, background: getComputedStyle(host).backgroundColor };
  });

test("the look without a Ghostty config [terminal.look]", async ({ cthux }) => {
  await openShell(cthux);
  expect(await styleOf(cthux)).toEqual({ font: "JetBrains Mono", size: "13px", color: "rgb(255, 255, 255)", background: "rgb(30, 30, 30)" });
  // It comes with cthux: this Mac needn't have it.
  expect(await cthux.page.evaluate(() => [...document.fonts].filter((f) => f.family.includes("JetBrains Mono")).some((f) => f.status === "loaded"))).toBe(true);
});

test("font and colours from Ghostty [terminal.ghostty-config]", async ({ cthux }) => {
  await ghosttyConfig(cthux, ["font-family = Courier New", "font-size = 18", "background = 10243a", "foreground = f4e3b2"]);
  await openShell(cthux);
  await cthux.typeInTerminal("echo Hello from cthux\n");
  await expect(cthux.row("build", "idle")).toBeVisible();
  expect(await styleOf(cthux)).toEqual({ font: "Courier New", size: "18px", color: "rgb(244, 227, 178)", background: "rgb(16, 36, 58)" });
  await hideLegend(cthux);
  await capture(cthux.card("build"), "terminal-ghostty-look");
});

test("choose the engine [terminal.engine, terminal.engine-default, terminal.engine-settings, terminal.engine-kept, terminal.engine-sessions]", async ({ cthux }) => {
  await openShell(cthux);
  await cthux.typeInTerminal("while :; do echo beat >> ~/beat; sleep 0.1; done\n");
  await expect.poll(() => cthux.read("beat")).not.toBe("");
  await expect(cthux.page.locator(".term-host canvas")).toHaveCount(0);
  await cthux.page.keyboard.press("Meta+,");
  await expect(settings(cthux).getByRole("heading")).toHaveText("Settings");
  await expect(settings(cthux).getByText("Terminal", { exact: true })).toBeVisible();
  await expect(engine(cthux, "xterm.js")).toHaveAttribute("aria-checked", "true");
  await engine(cthux, "ghostty").click();
  // ghostty draws on a canvas.
  await expect(settings(cthux)).toBeHidden();
  await expect(cthux.page.locator(".term-host canvas")).toBeVisible();
  const before = (await cthux.read("beat")).length;
  await expect.poll(async () => (await cthux.read("beat")).length).toBeGreaterThan(before + 10);
  await cthux.reload();
  await expect(cthux.page.locator(".term-host canvas")).toBeVisible();
  await cthux.page.keyboard.press("Meta+,");
  await expect(engine(cthux, "ghostty")).toHaveAttribute("aria-checked", "true");
});
