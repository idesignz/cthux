import { describe, expect, it } from "vitest";
// @ts-expect-error: no @types/node in the app (as in vite.config.ts).
import { readFileSync } from "node:fs";
// @ts-expect-error: as above.
import { brotliDecompressSync } from "node:zlib";

const DIR = "ui/src/fonts/";

/** The characters a .woff2 file has glyphs for: its `cmap` table, formats 4 and 12. */
function charsOf(file: string): Set<number> {
  const bytes: Uint8Array = readFileSync(file);
  const head = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let p = 48; // the table directory
  const base128 = () => {
    let v = 0;
    let b: number;
    do {
      b = bytes[p++];
      v = v * 128 + (b & 127);
    } while (b & 128);
    return v;
  };
  let offset = 0;
  let cmap = -1;
  for (let i = 0; i < head.getUint16(12); i++) {
    const flags = bytes[p++];
    const tag = flags & 63; // 0 is cmap, 10 glyf, 11 loca, 63 a tag spelled out
    const version = flags >> 6;
    if (tag === 63) p += 4;
    let length = base128();
    if (tag === 10 || tag === 11 ? version !== 3 : version !== 0) length = base128();
    if (tag === 0) cmap = offset;
    offset += length;
  }
  const data: Uint8Array = brotliDecompressSync(bytes.subarray(p, p + head.getUint32(20)));
  const d = new DataView(data.buffer, data.byteOffset + cmap);
  const out = new Set<number>();
  const add = (from: number, to: number) => {
    for (let c = from; c <= to && c !== 0xffff; c++) out.add(c);
  };
  for (let i = 0; i < d.getUint16(2); i++) {
    const o = d.getUint32(8 + i * 8);
    if (d.getUint16(o) === 12) {
      for (let g = 0; g < d.getUint32(o + 12); g++) add(d.getUint32(o + 16 + g * 12), d.getUint32(o + 20 + g * 12));
    } else if (d.getUint16(o) === 4) {
      const segments = d.getUint16(o + 6) / 2;
      for (let g = 0; g < segments; g++) add(d.getUint16(o + 16 + segments * 2 + g * 2), d.getUint16(o + 14 + g * 2));
    }
  }
  return out;
}

describe("the bundled font", () => {
  // From another font these don't fill a row: boxes and tables get gaps.
  it.each(["JetBrainsMono-Regular.woff2", "JetBrainsMono-Bold.woff2"])("%s_draws_lines_and_blocks_itself", (file) => {
    const has = charsOf(DIR + file);
    const missing = [..."Aß─│╭╮╰╯├┤┬┴┼━═║█▌▐▀▄░▒▓❯●→✓"].filter((c) => !has.has(c.codePointAt(0)!));
    expect(missing).toEqual([]);
  });
});
