import type { Locator } from "@playwright/test";
import { expect, type ClaudePlayer, type Cthux } from "./test.ts";

export type Claudes = (name: string) => ClaudePlayer;

/** One session writes to another, which takes the message. */
export async function writes(claude: Claudes, from: string, to: string, text: string, summary?: string) {
  await claude(from).sends(to, text, summary);
  await claude(to).receives(from, text);
}

/** The ✉ on the line between two sessions. */
export const lineCount = (cthux: Cthux, a: string, b: string): Locator => cthux.page.getByRole("button", { name: `Messages between ${a} and ${b}`, exact: true });

/** The ✉ on a session's card. */
export const cardCount = (cthux: Cthux, name: string): Locator => cthux.card(name).getByTitle("Show messages");

export const history = (cthux: Cthux): Locator => cthux.page.getByRole("complementary", { name: "Messages" });

/** The line from a session to the one it was started from. */
export const lineTo = (cthux: Cthux, child: string): Promise<Locator> =>
  cthux.card(child).getAttribute("data-id").then((id) => cthux.page.locator(`.react-flow__edge[data-id$="${id}"]:not([data-id^="ghost:"])`));

/** Clicks a line away from its middle, where the ✉ is. */
export async function clickLine(cthux: Cthux, line: Locator) {
  const at = await line.locator(".react-flow__edge-interaction").evaluate((el) => {
    const path = el as SVGPathElement;
    const p = path.getPointAtLength(path.getTotalLength() * 0.15).matrixTransform(path.getScreenCTM()!);
    return { x: p.x, y: p.y };
  });
  await cthux.page.mouse.click(at.x, at.y);
}

/** Every time of day reads 14:03 in a picture: the service has the real clock. */
export async function sameTimes(cthux: Cthux) {
  await expect(cthux.page.locator(".msg-pulse")).toHaveCount(0);
  await cthux.page.evaluate(() => {
    const all = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (all.nextNode()) {
      const text = all.currentNode as Text;
      if (text.parentElement?.closest(".edge-count, .msg-meta") && /\b\d\d:\d\d\b/.test(text.data)) text.data = text.data.replace(/\b\d\d:\d\d\b/, "14:03");
    }
  });
}
