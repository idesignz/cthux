// What the tests of the canvas (handbook/03-canvas.spec.ts) do with its cards and lines.
import type { Locator } from "@playwright/test";
import { expect, type Cthux } from "./test.ts";

export interface Pt {
  x: number;
  y: number;
}
export interface Box extends Pt {
  width: number;
  height: number;
}

export const create = async (cthux: Cthux, name: string, more: object = {}) =>
  (await cthux.invoke<{ id: string }>("create_session", { name, agent: "shell", cwd: "~", ...more })).id;

/** The canvas opens again with all of its cards in view. */
export async function inView(cthux: Cthux, ...names: string[]) {
  await cthux.reload();
  for (const name of names) await expect(cthux.card(name)).toBeInViewport({ ratio: 1 });
}

/** For a picture of an open terminal: the legend would lie over its corner. */
export async function hideLegend(cthux: Cthux): Promise<void> {
  await cthux.page.locator(".legend").getByRole("button", { name: "hide" }).click();
}

export async function box(of: Locator): Promise<Box> {
  const b = await of.boundingBox();
  if (!b) throw new Error(`${of} isn't shown`);
  return b;
}

/** Where card `name` is, seen from card `from`: the view, also its zoom, changes nothing. */
export async function offset(cthux: Cthux, name: string, from: string): Promise<Pt> {
  const zoom = await cthux.page.locator(".react-flow__viewport").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);
  const [a, b] = [await box(cthux.card(name)), await box(cthux.card(from))];
  return { x: Math.round((a.x - b.x) / zoom), y: Math.round((a.y - b.y) / zoom) };
}

export const middle = (b: Box): Pt => ({ x: b.x + b.width / 2, y: b.y + b.height / 2 });
export const overlap = (a: Box, b: Box) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

/** A drag begins once the mouse has gone some pixels: so far a card stays behind it. */
const BEHIND = 6;
export const moved = (from: Pt, to: Pt, by: Pt) => Math.abs(to.x - from.x - by.x) <= BEHIND && Math.abs(to.y - from.y - by.y) <= BEHIND;

/** Presses the mouse at `from` and takes it to `to`, without letting go. */
export async function pull(cthux: Cthux, from: Pt, to: Pt) {
  const { mouse } = cthux.page;
  await mouse.move(from.x, from.y);
  await mouse.down();
  await mouse.move(to.x, to.y, { steps: 40 });
}

export async function drag(cthux: Cthux, from: Pt, to: Pt) {
  await pull(cthux, from, to);
  await cthux.page.mouse.up();
}

export const dragBy = (cthux: Cthux, from: Pt, by: Pt) => drag(cthux, from, { x: from.x + by.x, y: from.y + by.y });

/** The middle of the ring under a card. */
export const ring = async (cthux: Cthux, name: string) => middle(await box(cthux.card(name).locator(".handle-out")));

/** The line from a parent to its child. */
export const line = (cthux: Cthux, parent: string, child: string) => cthux.page.locator(`.react-flow__edge[data-id="${parent}->${child}"]`);

/** Points along the middle of a line, as places of the window. */
export const along = (of: Locator): Promise<Pt[]> =>
  of.locator("path.react-flow__edge-path").evaluate((el) => {
    const path = el as unknown as SVGPathElement;
    const [length, to] = [path.getTotalLength(), path.getScreenCTM()!];
    return Array.from({ length: 101 }, (_, i) => {
      const { x, y } = path.getPointAtLength((length * i) / 100).matrixTransform(to);
      return { x, y };
    });
  });

export const terminals = (cthux: Cthux) => cthux.page.locator(".term-host");

let typed = 0;

/** What is typed now ends up in this session: its shell says its own name. */
export async function typesInto(cthux: Cthux, name: string) {
  // A file of its own each time, or an earlier one could answer.
  const file = `typed-${++typed}`;
  await cthux.typeInTerminal(`echo $CTHUX_NAME > ~/${file}\n`);
  await expect.poll(() => cthux.read(file)).toBe(`${name}\n`);
}
