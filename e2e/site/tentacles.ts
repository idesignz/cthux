// The engraving beside the text: tentacles like the app's tendrils
// (app/ui/src/tendril.ts), drawn with outline and hatching in one ink.

interface Tentacle {
  /** Where it comes out of the ground. */
  x: number;
  length: number;
  width: number;
  /** In degrees from straight up, to the right: at the root, what the body turns, and what the tip curls on top. */
  lean: number;
  bend: number;
  curl: number;
}

const WIDTH = 410;
const HEIGHT = 470;
const STEPS = 120;

// From the back to the front.
const TENTACLES: Tentacle[] = [
  { x: 344, length: 640, width: 40, lean: -4, bend: -14, curl: 330 },
  { x: 140, length: 400, width: 36, lean: -7, bend: 8, curl: -380 },
  { x: 262, length: 420, width: 42, lean: 10, bend: -16, curl: 400 },
  { x: 202, length: 700, width: 60, lean: -10, bend: 24, curl: -400 },
  { x: 316, length: 300, width: 40, lean: 6, bend: -10, curl: -380 },
];

const n = (v: number) => String(Math.round(v * 10) / 10);

function draw(t: Tentacle): string {
  const widthAt = (s: number) => 2 + (t.width - 2) * (1 - s) ** 0.9;
  const spine: { x: number; y: number; nx: number; ny: number; s: number }[] = [];
  let [x, y] = [0, 0];
  for (let i = 0; i <= STEPS; i++) {
    const s = i / STEPS;
    const turn = ((t.lean + t.bend * Math.sin(s * Math.PI) + t.curl * s ** 4) * Math.PI) / 180;
    spine.push({ x, y, nx: Math.cos(turn), ny: Math.sin(turn), s });
    x += (Math.sin(turn) * t.length) / STEPS;
    y -= (Math.cos(turn) * t.length) / STEPS;
  }
  /** The point at share `s`, `across` half widths beside the middle: 1 is the edge inside the curl. */
  const inside = Math.sign(t.curl);
  const at = (s: number, across: number) => {
    const i = Math.min(STEPS - 1, Math.floor(s * STEPS));
    const [a, b, f] = [spine[i]!, spine[i + 1]!, s * STEPS - i];
    const mix = (k: "x" | "y" | "nx" | "ny") => a[k] + (b[k] - a[k]) * f;
    const off = (inside * across * widthAt(s)) / 2;
    return `${n(mix("x") + mix("nx") * off)},${n(mix("y") + mix("ny") * off)}`;
  };
  const edge = (across: 1 | -1) => spine.map((p) => at(p.s, across));
  const outline = `M${edge(1).join("L")}L${edge(-1).reverse().join("L")}Z`;

  // Around the back, bent like the round body is; every third line reaches further.
  let hatching = "";
  let line = 0;
  for (let s = 0.004; s < 0.97; s += (2.2 + widthAt(s) * 0.035) / t.length) {
    const reach = [-0.42, -0.12, -0.5, 0.06][line++ % 4]!;
    const sag = (widthAt(s) * 0.16) / t.length;
    hatching += `M${at(s, -1)}Q${at(Math.min(0.999, s + sag), (reach - 1) / 2)} ${at(Math.min(0.999, s + sag * 0.7), reach)}`;
  }

  let suckers = "";
  for (let s = 0.03; s < 0.93; ) {
    const w = widthAt(s);
    const [cx, cy] = at(s, 0.66).split(",");
    suckers += `<circle cx="${cx}" cy="${cy}" r="${n(w * 0.17)}"/>`;
    if (w > 9) suckers += `<circle class="hole" cx="${cx}" cy="${cy}" r="${n(w * 0.065)}"/>`;
    s += (w * 0.4) / t.length;
  }
  return `<g transform="translate(${t.x} ${HEIGHT + 16})"><g class="sway"><path d="${outline}"/><path class="hatching" d="${hatching}"/>${suckers}</g></g>`;
}

export const tentacles = `<svg class="tentacles" aria-hidden="true" viewBox="0 0 ${WIDTH} ${HEIGHT}">${TENTACLES.map(draw).join("")}</svg>`;
