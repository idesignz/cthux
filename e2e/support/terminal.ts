// What only the terminal's chapter needs.
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { expect, type Cthux } from "./test.ts";

export interface Point {
  x: number;
  y: number;
}

/** A shell with an open terminal that has the keyboard and shows its prompt. */
export async function openShell(cthux: Cthux, name = "build"): Promise<void> {
  await cthux.folder("website");
  await cthux.invoke("create_session", { name, agent: "shell", cwd: "~/website" });
  await cthux.row(name).click();
  await ready(cthux, name);
}

/** The shell has run a command: what is typed from now on isn't shown twice. */
export async function ready(cthux: Cthux, name = "build"): Promise<void> {
  const file = `ready-${name}`;
  await cthux.typeInTerminal(` clear; echo ready >> ~/${file}\n`);
  await expect.poll(() => cthux.read(file)).toContain("ready");
  await expect(cthux.row(name, "idle")).toBeVisible();
}

/** With this engine from now on, as if it had been chosen before. */
export async function useEngine(cthux: Cthux, engine: "ghostty" | "xterm"): Promise<void> {
  await cthux.page.evaluate((e) => localStorage.setItem("cthux.engine", e), engine);
  await cthux.reload();
}

/** The user's Ghostty config, read when the window opens. */
export async function ghosttyConfig(cthux: Cthux, lines: string[]): Promise<void> {
  await writeFile(path.join(cthux.home, ".config/ghostty/config"), `cursor-style-blink = false\n${lines.join("\n")}\n`);
  await cthux.reload();
}

export const screen = (cthux: Cthux) => cthux.page.locator(".xterm-rows");

/** Where `text` stands on xterm.js's screen: the middle of its first and last character. */
export async function placeOf(cthux: Cthux, text: string): Promise<{ from: Point; to: Point }> {
  await expect(screen(cthux)).toContainText(text);
  return screen(cthux).evaluate((rows, text) => {
    // xterm.js shows some spaces as no-break ones.
    const says = (r: Element) => r.textContent!.replaceAll("\u00a0", " ");
    // The last one: the command that printed it is above.
    const row = [...rows.children].filter((r) => says(r).includes(text)).at(-1)!;
    const at = says(row).lastIndexOf(text);
    const middle = (index: number) => {
      const walk = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
      for (let node = walk.nextNode(), before = 0; node; before += node.textContent!.length, node = walk.nextNode()) {
        if (index >= before + node.textContent!.length) continue;
        const range = document.createRange();
        range.setStart(node, index - before);
        range.setEnd(node, index - before + 1);
        const box = range.getBoundingClientRect();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
      }
      throw new Error(`"${text}" isn't there`);
    };
    return { from: middle(at), to: middle(at + text.length - 1) };
  }, text);
}

/** Selects from the first character to the last with the mouse. */
export async function drag(cthux: Cthux, { from, to }: { from: Point; to: Point }): Promise<void> {
  const { mouse } = cthux.page;
  await mouse.move(from.x - 3, from.y);
  await mouse.down();
  await mouse.move((from.x + to.x) / 2, to.y);
  await mouse.move(to.x + 3, to.y);
  await mouse.up();
}

/** A program that notes each key it gets in `~/name`, as the bytes that arrive. */
export async function noteKeys(cthux: Cthux, name: string): Promise<void> {
  await cthux.typeInTerminal(` stty raw -echo; echo > ~/${name}.on; cat > ~/${name}\n`);
  await expect.poll(() => cthux.read(`${name}.on`)).toBe("\n");
}
