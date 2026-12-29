// What the settings need, and what they change.
import path from "node:path";
import { expect, type Cthux } from "./test.ts";

/** A Mac that can use Apple's model. */
export const APPLE = { CTHUX_BRIEF_BIN: path.join(import.meta.dirname, "stubs/cthux-brief") };

/** A Mac where Apple Intelligence is off, until `~/apple-on` exists. */
export const APPLE_OFF = { CTHUX_BRIEF_BIN: path.join(import.meta.dirname, "stubs/cthux-brief-off") };

/** A shell in the terminal in use, ready for a command. */
export async function shell(cthux: Cthux, name = "build") {
  await cthux.invoke("create_session", { name, agent: "shell", cwd: "~" });
  await cthux.row(name).click();
  await expect(cthux.card(name).locator(".xterm-rows")).toContainText("~ %");
}

/** The file that the command being typed writes. */
export const result = (cthux: Cthux, file = "result") => expect.poll(() => cthux.read(file));

let round = 0;

/** What a program in the terminal in use reads when `key` is pressed. */
export async function programGets(cthux: Cthux, key: string, bytes: string) {
  const n = ++round;
  await cthux.typeInTerminal(`stty raw -echo; echo > ~/ready-${n}; head -c ${bytes.length} > ~/got-${n}; stty sane\n`);
  await expect.poll(() => cthux.read(`ready-${n}`)).toBe("\n");
  await cthux.page.keyboard.press(key);
  await expect.poll(() => cthux.read(`got-${n}`), { message: key }).toBe(bytes);
}
