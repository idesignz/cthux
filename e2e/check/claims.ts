// Matches the claims in docs/handbook with the tests that prove them. The
// rules are in docs/handbook/README.md.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";

export interface Tree {
  /** By file name, `01-a.md`. */
  chapters: Map<string, string>;
  index: string;
  /** File names. */
  images: string[];
  /** By file name, `01-a.spec.ts`. */
  specs: Map<string, string>;
  /** By path in the repository. */
  uiTests: Map<string, string>;
  rustTests: Map<string, string>;
}

export interface Report {
  errors: string[];
  untested: { at: string; text: string; reason: string }[];
  noClaim: { at: string; text: string }[];
}

const CHAPTERS = "docs/handbook/";
const SPECS = "e2e/handbook/";
const ID = /^[a-z][a-z0-9-]*\.[a-z][a-z0-9-]*$/;
const MARK = /<!--([\s\S]*?)-->/g;
const lineAt = (text: string, index: number) => text.slice(0, index).split("\n").length;

interface Block {
  line: number;
  text: string;
}

/** The paragraphs, list items and table rows, and the lines outside code blocks. */
function parse(chapter: string): { blocks: Block[]; lines: Block[] } {
  const blocks: Block[] = [];
  const lines: Block[] = [];
  let open: Block | null = null;
  let fence: string | null = null;
  let table = false;
  const all = chapter.split(/\r?\n/);
  all.forEach((text, i) => {
    const line = i + 1;
    const mark = /^\s*(?:>\s*)*(`{3,}|~{3,})\s*(\S*)/.exec(text);
    if (fence !== null) {
      // Only its own kind, at least as long, ends a code block.
      if (mark && mark[2] === "" && mark[1]!.startsWith(fence)) fence = null;
      return;
    }
    if (mark) {
      fence = mark[1]!;
      open = null;
      return;
    }
    lines.push({ line, text });
    const rule = (l = "") => l.includes("|") && /^[\s|:]*-[\s|:-]*$/.test(l);
    if (text.includes("|") && (table || /^\s*\|/.test(text) || rule(all[i + 1]))) {
      open = null;
      const heads = rule(text) || (!table && rule(all[i + 1]));
      table = true;
      if (!heads) blocks.push({ line, text });
      return;
    }
    table = false;
    if (/^[\s>]*$/.test(text) || /^#{1,6}\s/.test(text) || /^\s*!\[[^\]]*\]\([^)]*\)\s*$/.test(text)) {
      open = null;
    } else if (open && !/^\s*([-*+]|\d+[.)])\s/.test(text)) {
      open.text += `\n${text}`;
    } else {
      open = { line, text };
      blocks.push(open);
    }
  });
  return { blocks, lines };
}

/** `source` with its comments blank, and every line where it was. */
function withoutComments(source: string): string {
  const token = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\[\s\S]|[^`\\])*`|(?<=(?:^|[(,=:[!&|?{};\n]|return)\s*)\/(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\n[])+\//g;
  return source.replace(token, (t) => (/^\/[/*]/.test(t) ? t.replace(/[^\n]/g, " ") : t));
}

const closing = (source: string, open: number) => {
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    if (source[i] === "(") depth++;
    if (source[i] === ")" && --depth === 0) return i + 1;
  }
  return source.length;
};

interface Named {
  id: string;
  line: number;
}

/** The claims that the titles of the tests in `source` name, without those of skipped tests. */
function jsClaims(source: string): Named[] {
  const found: Named[] = [];
  for (const m of source.matchAll(/\b(?:test|it)((?:\.\w+)*)\s*\(/g)) {
    // What isn't one of these may be skipped, or expected to fail.
    if (m[1] !== "" && m[1] !== ".each") continue;
    let from = m.index + m[0].length;
    if (m[1]!.endsWith(".each")) from = source.indexOf("(", closing(source, from - 1)) + 1;
    const call = /^\s*(["'`])((?:\\[\s\S]|(?!\1)[^\\])*)\1(?:\s*,\s*\{([^}]*)\})?/.exec(source.slice(from));
    if (/\b(skip|todo|fixme|fails?)\b/.test(call?.[3] ?? "")) continue;
    const title = call?.[2];
    const ids = /\[([^\]]+)\]\s*$/.exec(title ?? "")?.[1]!.split(",").map((id) => id.trim());
    if (ids?.every((id) => ID.test(id))) found.push(...ids.map((id) => ({ id, line: lineAt(source, m.index) })));
  }
  return found;
}

/** The claims in `/// claim: …` right above a test that runs. */
function rustClaims(source: string): Named[] {
  const found: Named[] = [];
  const lines = source.replace(/\/\*[\s\S]*?\*\//g, (t) => t.replace(/[^\n]/g, " ")).split("\n");
  lines.forEach((text, i) => {
    const ids = /^\s*\/\/\/ claim:(.*)$/.exec(text)?.[1];
    if (ids === undefined) return;
    const above: string[] = [];
    for (let j = i + 1; /^\s*(\/\/\/|#\[)/.test(lines[j] ?? ""); j++) above.push(lines[j]!.trim());
    const runs = above.some((a) => /^#\[(\w+::)?test\b/.test(a)) && !above.some((a) => /^#\[.*\bignore\b/.test(a));
    if (runs) found.push(...ids.split(",").map((id) => ({ id: id.trim(), line: i + 1 })));
  });
  return found;
}

const taken = (source: string) => {
  const slugs = new Set<string>();
  for (const m of source.matchAll(/\bcapture\(/g)) {
    // The first string after a comma at the call's own level.
    const call = source.slice(m.index, closing(source, m.index + m[0].length - 1));
    let depth = 0;
    for (let i = 0; i < call.length; i++) {
      if (/[([{]/.test(call[i]!)) depth++;
      else if (/[)\]}]/.test(call[i]!)) depth--;
      else if (call[i] === "," && depth === 1) {
        const slug = /^,\s*["'`]([^"'`]*)["'`]/.exec(call.slice(i))?.[1];
        if (slug !== undefined) slugs.add(slug);
        break;
      }
    }
  }
  return slugs;
};

export function check(tree: Tree): Report {
  const report: Report = { errors: [], untested: [], noClaim: [] };
  const err = (at: string, what: string) => report.errors.push(`${at}: ${what}`);
  const specs = new Map([...tree.specs].map(([name, source]) => [name, withoutComments(source)]));
  const uiTests = new Map([...tree.uiTests].map(([name, source]) => [name, withoutComments(source)]));

  const named: (Named & { file: string })[] = [];
  for (const [name, source] of specs) named.push(...jsClaims(source).map((n) => ({ ...n, file: SPECS + name })));
  // In the handbook that is an error of its own.
  const skips = (source: string) => /\bdescribe(\.\w+)*\.(skip|todo|skipIf|runIf)\b/.test(source);
  for (const [file, source] of uiTests) if (!skips(source)) named.push(...jsClaims(source).map((n) => ({ ...n, file })));
  for (const [file, source] of tree.rustTests) named.push(...rustClaims(source).map((n) => ({ ...n, file })));
  const proven = new Set(named.map((n) => n.id));

  const linked = [...tree.index.matchAll(/\]\(([^)\s]+\.md)\)/g)].map((m) => m[1]!).filter((name) => name !== "README.md");
  const defined = new Map<string, string>();
  const shown = new Set<string>();

  const readMarks = (name: string, blocks: Block[]) => {
    for (const b of blocks) {
      const at = `${CHAPTERS}${name}:${b.line}`;
      const text = b.text.replace(MARK, " ").replace(/^\s*([-*+>]|\d+[.)])\s/, "").replace(/\s+/g, " ").trim();
      if (text.includes("<!--")) {
        err(at, "a mark that doesn't end");
        continue;
      }
      const marks = [...b.text.matchAll(MARK)].map((m) => m[1]!.trim());
      if (text === "") {
        err(at, "a mark without a text");
        continue;
      }
      let marked = false;
      for (const mark of marks) {
        const claim = /^claim:([\s\S]*)$/.exec(mark)?.[1];
        const reason = /^untested(?::([\s\S]*))?$/.exec(mark);
        if (claim !== undefined) {
          for (const id of claim.split(",").map((id) => id.trim())) {
            if (!ID.test(id)) err(at, `"${id}" is no claim ID (area.fact)`);
            else if (defined.has(id)) err(at, `${id} is already defined in ${defined.get(id)}`);
            else {
              defined.set(id, at);
              if (!proven.has(id)) err(at, `no test names ${id}`);
            }
          }
        } else if (reason) {
          const why = (reason[1] ?? "").replace(/\s+/g, " ").trim();
          if (why === "") err(at, '"untested" needs a reason');
          else report.untested.push({ at, text, reason: why });
        } else if (mark === "no claim") {
          report.noClaim.push({ at, text });
        } else {
          err(at, `unknown mark "${mark}"`);
          continue;
        }
        marked = true;
      }
      if (!marked) err(at, 'no claim, "untested" or "no claim" mark');
    }
  };

  for (const [name, chapter] of tree.chapters) {
    const spec = specs.get(name.replace(/\.md$/, ".spec.ts"));
    if (spec === undefined) err(CHAPTERS + name, `no spec ${SPECS}${name.replace(/\.md$/, ".spec.ts")}`);
    if (!linked.includes(name)) err(CHAPTERS + name, "not linked in index.md");
    const slugs = taken(spec ?? "");
    const here = new Set<string>();
    const { blocks, lines } = parse(chapter);

    readMarks(name, blocks);

    for (const { line, text } of lines) {
      for (const [, alt, target] of text.matchAll(/!\[([^\]]*)\]\(([^)]*)\)/g)) {
        const at = `${CHAPTERS}${name}:${line}`;
        if (alt!.trim() === "") err(at, "an image needs a text that describes it");
        const slug = /^images\/([a-z0-9-]+)\.png$/.exec(target!)?.[1];
        if (slug === undefined) {
          err(at, `an image must be images/<name>.png, not ${target}`);
          continue;
        }
        here.add(slug);
        shown.add(slug);
        if (!tree.images.includes(`${slug}.png`)) err(at, `images/${slug}.png doesn't exist`);
        if (spec !== undefined && !slugs.has(slug)) err(at, `${SPECS}${name.replace(/\.md$/, ".spec.ts")} doesn't take images/${slug}.png`);
      }
    }
    for (const slug of slugs) {
      if (here.has(slug)) continue;
      shown.add(slug);
      err(`${CHAPTERS}images/${slug}.png`, `${name} doesn't show it`);
    }
  }

  readMarks("index.md", parse(tree.index).blocks);

  for (const [name, source] of specs) {
    const chapter = name.replace(/\.spec\.ts$/, ".md");
    if (!tree.chapters.has(chapter)) err(SPECS + name, `no chapter ${CHAPTERS}${chapter}`);
    for (const m of source.matchAll(/\b\w+(?:\(\))?(?:\.\w+(?:\(\))?)*?\.(?:skip|fixme|only|todo|fails?)(?=\s*\()/g)) {
      err(`${SPECS}${name}:${lineAt(source, m.index)}`, `${m[0]}: every test in the handbook runs`);
    }
  }
  for (const name of linked) if (!tree.chapters.has(name)) err(`${CHAPTERS}index.md`, `links ${name}, which doesn't exist`);
  for (const n of named) if (!defined.has(n.id)) err(`${n.file}:${n.line}`, `no chapter defines ${n.id}`);
  for (const image of tree.images) if (!shown.has(image.replace(/\.png$/, ""))) err(`${CHAPTERS}images/${image}`, "no chapter shows it");
  return report;
}

export function readTree(repo: string): Tree {
  const names = (dir: string, recursive = false) =>
    existsSync(path.join(repo, dir)) ? readdirSync(path.join(repo, dir), { recursive, encoding: "utf8" }).sort() : [];
  const read = (dir: string, files: string[], key = (f: string) => f) =>
    new Map(files.map((f) => [key(f), readFileSync(path.join(repo, dir, f), "utf8")]));
  const tests = (dir: string, wanted: RegExp) =>
    read(dir, names(dir, true).filter((f) => wanted.test(f) && !/(^|\/)(node_modules|target)\//.test(f)), (f) => `${dir}/${f}`);
  return {
    chapters: read(CHAPTERS, names(CHAPTERS).filter((f) => f.endsWith(".md") && f !== "README.md" && f !== "index.md")),
    index: existsSync(path.join(repo, CHAPTERS, "index.md")) ? readFileSync(path.join(repo, CHAPTERS, "index.md"), "utf8") : "",
    images: names(`${CHAPTERS}images`).filter((f) => f.endsWith(".png")),
    specs: read(SPECS, names(SPECS).filter((f) => f.endsWith(".spec.ts"))),
    uiTests: tests("app/ui/src", /\.test\.tsx?$/),
    rustTests: new Map([...tests("crates", /\.rs$/), ...tests("app/src-tauri", /\.rs$/)]),
  };
}
