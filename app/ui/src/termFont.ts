// The terminals' font. A terminal measures its font once, when it opens, so
// the font must be there by then.

import "./fonts/jetbrains-mono.css";
import type { TermOptions } from "./engine";

/** A terminal in the fallback font is better than none. */
export const FONT_WAIT_MS = 2000;

/** Resolves with `o` once its font is loaded in regular and bold, after FONT_WAIT_MS at the latest. Never rejects. */
export async function withFont(o: TermOptions): Promise<TermOptions> {
  const fonts = (document as { fonts?: FontFaceSet }).fonts;
  if (!fonts) return o;
  const font = `${o.fontSize}px ${o.fontFamily}`;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      Promise.all([fonts.load(font), fonts.load(`bold ${font}`)]),
      new Promise((r) => (timer = setTimeout(r, FONT_WAIT_MS))),
    ]);
  } catch (e) {
    console.warn("cthux: the terminal font didn't load:", e);
  } finally {
    clearTimeout(timer);
  }
  return o;
}
