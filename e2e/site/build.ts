// Turns docs/handbook into web pages, and puts the start page before them.
import { Marked, Parser, TextRenderer, type Token, type Tokens } from "marked";
import { homePage, PICTURE as HOME_PICTURE } from "./home.ts";
import { tentacles } from "./tentacles.ts";

export interface Source {
  index: string;
  /** By file name, `01-a.md`. */
  chapters: Map<string, string>;
  /** By file name, `shot.png`. */
  images: Map<string, Uint8Array>;
  /** CSS: what both have in common, the handbook's own, the start page's own. */
  engraving: string;
  style: string;
  home: string;
  /** SVG. */
  icon: string;
  /** Markdown, with `{{button}}` and `{{contact}}`. */
  privacy: string;
  /** The script that counts. */
  count: string;
}

interface Page {
  file: string;
  /** Its folder below `handbook/`, `a/`. */
  dir: string;
  title: string;
  tokens: Token[];
  /** Of the headings, in order. */
  ids: string[];
}

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const withoutMarks = (html: string) => html.replace(/<!--[\s\S]*?-->/g, "");
class Plain extends TextRenderer<string> {
  override html() {
    return "";
  }
}
const plain = (tokens: Token[]) => new Parser<string, string>().parseInline(tokens, new Plain()).trim();

/** In points: pictures are taken with two pixels per point. */
const sizeOf = (png: Uint8Array) => {
  const at = (offset: number) => Math.round(Buffer.from(png).readUInt32BE(offset) / 2);
  return { width: at(16), height: at(20) };
};

/** The same anchors as on GitHub, so that a link works in both places. */
function anchors(headings: Tokens.Heading[]): string[] {
  const seen = new Map<string, number>();
  return headings.map((h) => {
    const id = plain(h.tokens).toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/\s/g, "-");
    const n = seen.get(id) ?? 0;
    seen.set(id, n + 1);
    return n === 0 ? id : `${id}-${n}`;
  });
}

function all<T extends Token>(tokens: Token[], type: T["type"]): T[] {
  const found: T[] = [];
  new Marked().walkTokens(tokens, (t) => {
    if (t.type === type) found.push(t as T);
  });
  return found;
}

/** The button is count.js's: without it, there is nothing to turn off. */
const BUTTON = '<p id="counting" hidden><button type="button"></button> <span role="status"></span></p>';

/** With a `contact`, "Name <address>", the pages count their visits, and a privacy page names it. */
export function buildSite(source: Source, version: string, contact?: string): Map<string, string | Uint8Array> {
  const problems: string[] = [];

  const read = (file: string, text: string, dir: string): Page => {
    const tokens = new Marked().lexer(text);
    const headings = all<Tokens.Heading>(tokens, "heading");
    const first = headings.find((h) => h.depth === 1);
    if (!first) problems.push(`${file}: no heading`);
    return { file, dir, tokens, ids: anchors(headings), title: first ? plain(first.tokens) : "" };
  };
  const index = read("index.md", source.index, "");
  const pages = new Map([["index.md", index]]);
  for (const [file, text] of source.chapters) {
    pages.set(file, read(file, text, `${file.replace(/^\d+-/, "").replace(/\.md$/, "")}/`));
  }

  const menu: { page: Page; name: string }[] = [{ page: index, name: "Overview" }];
  for (const link of all<Tokens.Link>(index.tokens, "link")) {
    const page = pages.get(link.href);
    if (page && !menu.some((m) => m.page === page)) menu.push({ page, name: plain(link.tokens) });
  }
  for (const [file, page] of pages) if (!menu.some((m) => m.page === page)) problems.push(`${file}: not linked in index.md`);
  const privacy = contact === undefined ? undefined : read("privacy.md", source.privacy, "privacy/");
  const shown = [...menu.map((m) => m.page), ...(privacy ? [privacy] : [])];
  if (new Set([...pages.values(), ...(privacy ? [privacy] : [])].map((p) => p.dir)).size < pages.size + (privacy ? 1 : 0)) {
    problems.push("index.md: two pages have the same name");
  }
  const [, name, address] = /^(.*\S)\s*<([^\s<>@]+@[^\s<>@]+)>$/.exec(contact ?? "") ?? [];
  if (privacy && !address) problems.push(`the contact isn't "Name <address>": '${contact}'`);

  const files = new Map<string, string | Uint8Array>();
  shown.forEach((page, i) => {
    const wrong = (what: string) => problems.push(`${page.file}: ${what}`);
    const up = page.dir === "" ? "" : "../";
    const to = (target: Page) => up + target.dir || "./";

    new Marked().walkTokens(page.tokens, (t) => {
      if (t.type === "html") {
        const rest = withoutMarks(t.raw).trim();
        if (rest.startsWith("<!--")) wrong("a mark that doesn't end");
        else if (rest !== "") wrong(`HTML isn't shown: ${rest}`);
      } else if (t.type === "text" && t.raw.includes("<!--") && !("tokens" in t && t.tokens)) {
        wrong("a mark that doesn't end");
      }
    });

    const href = (link: string): string => {
      if (link.startsWith("https://")) return link;
      const [, file, anchor] = /^([^#]*)(?:#(.*))?$/.exec(link)!;
      const target = file === "" ? page : pages.get(file!);
      if (!target || (anchor !== undefined && !target.ids.includes(decodeURIComponent(anchor)))) {
        wrong(`a link that leads nowhere: ${link}`);
        return "";
      }
      return (file === "" ? "" : to(target)) + (anchor === undefined ? "" : `#${anchor}`);
    };

    let heading = 0;
    const md = new Marked({
      renderer: {
        html: ({ raw }) => withoutMarks(raw),
        heading({ tokens, depth }) {
          return `<h${depth} id="${escape(page.ids[heading++]!)}">${this.parser.parseInline(tokens)}</h${depth}>\n`;
        },
        link({ href: link, tokens }) {
          return `<a href="${escape(href(link))}">${this.parser.parseInline(tokens)}</a>`;
        },
        image({ href: link, text }) {
          const image = source.images.get(link.replace(/^images\//, ""));
          if (!link.startsWith("images/") || !image) {
            wrong(`a picture that doesn't exist: ${link}`);
            return "";
          }
          const { width, height } = sizeOf(image);
          return `<img src="${up}${escape(link)}" alt="${escape(withoutMarks(text).trim())}" width="${width}" height="${height}">`;
        },
      },
    });
    let text = md.parser(page.tokens).replace(/<table>[\s\S]*?<\/table>/g, (t) => `<div class="wide">${t}</div>`);
    if (page === privacy) {
      const put = (place: string, html: string) => {
        if (!text.includes(place)) wrong(`no ${place}`);
        text = text.replace(place, () => html);
      };
      put("<p>{{button}}</p>", BUTTON);
      if (address) put("{{contact}}", `${escape(name!)}, <a href="mailto:${escape(address)}">${escape(address)}</a>`);
    }

    const beside = (rel: string, label: string, at?: { page: Page; name: string }) =>
      at ? `<a rel="${rel}" href="${to(at.page)}"><span>${label}</span> ${escape(at.name)}</a>` : "";
    files.set(
      `handbook/${page.dir}index.html`,
      `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${page === index ? "" : `${escape(page.title)} · `}cthux handbook</title>
<meta name="color-scheme" content="light">
<link rel="icon" href="${up}icon.svg" type="image/svg+xml">
<link rel="stylesheet" href="${up}style.css">
${privacy ? `<script src="${up}count.js" defer></script>\n` : ""}</head>
<body>
<a class="skip" href="#text">Skip to the text</a>
<header><a href="${to(index)}"><img src="${up}icon.svg" alt="" width="28" height="28">cthux handbook</a></header>
<nav class="menu" aria-label="Chapters">
${menu.map((m) => `<a href="${to(m.page)}"${m.page === page ? ' aria-current="page"' : ""}>${escape(m.name)}</a>`).join("\n")}
</nav>
<main id="text">
${text}</main>
<nav class="beside" aria-label="Previous and next">
${beside("prev", "Previous", i > 1 && page !== privacy ? menu[i - 1] : undefined)}
${beside("next", "Next", menu[i + 1])}
</nav>
${privacy ? `<footer><a href="${to(privacy)}"${page === privacy ? ' aria-current="page"' : ""}>Privacy</a></footer>\n` : ""}${tentacles}
</body>
</html>
`,
    );
  });
  for (const [name, image] of source.images) {
    try {
      files.set(`handbook/images/${name}`, cleanPng(image));
    } catch (e) {
      problems.push(`images/${name}: ${(e as Error).message}`);
    }
  }
  const picture = source.images.get(HOME_PICTURE);
  if (picture) files.set("index.html", homePage(sizeOf(picture), privacy !== undefined));
  else problems.push(`the start page: no images/${HOME_PICTURE}`);
  if (problems.length > 0) throw new Error(problems.join("\n"));
  files.set("home.css", `${source.engraving}\n${source.home}`);
  files.set("handbook/style.css", `${source.engraving}\n${source.style}`);
  files.set("handbook/icon.svg", source.icon);
  if (privacy) files.set("handbook/count.js", source.count);
  files.set("handbook/version.txt", `${version}\n`);
  return files;
}

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PICTURE = new Set(["IHDR", "PLTE", "tRNS", "IDAT", "IEND", "gAMA", "cHRM", "sRGB", "iCCP", "pHYs"]);

/** Without the chunks that say something besides the picture, like where or by whom it was taken. */
export function cleanPng(png: Uint8Array): Uint8Array {
  const from = Buffer.from(png);
  if (!from.subarray(0, 8).equals(SIGNATURE)) throw new Error("no PNG");
  const kept: Buffer[] = [SIGNATURE];
  for (let at = 8; at + 12 <= from.length; ) {
    const end = at + 12 + from.readUInt32BE(at);
    if (end > from.length) break;
    const type = from.toString("latin1", at + 4, at + 8);
    if (PICTURE.has(type)) kept.push(from.subarray(at, end));
    if (type === "IEND") return Buffer.concat(kept);
    at = end;
  }
  throw new Error("the PNG is cut off");
}
