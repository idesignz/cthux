import assert from "node:assert/strict";
import { test } from "node:test";
import { check, type Tree } from "./claims.ts";

const PNG = "![A picture](images/shot.png)";

/** A tree of one chapter, `01-a`, whose test proves a.b; `change` makes it unsound. */
function tree(text: string, change: Partial<Tree> = {}): Tree {
  return {
    chapters: new Map([["01-a.md", text]]),
    index: "# Handbook\n\n1. [A](01-a.md) <!-- no claim -->\n\nHow it is made: [README](README.md). <!-- no claim -->\n",
    images: [],
    specs: new Map([["01-a.spec.ts", 'test("it works [a.b]", async () => {});\n']]),
    uiTests: new Map(),
    rustTests: new Map(),
    ...change,
  };
}
const spec = (source: string) => ({ specs: new Map([["01-a.spec.ts", source]]) });
const errors = (t: Tree) => check(t).errors;
const D = "docs/handbook/";
const S = "e2e/handbook/";

test("a sound tree", () => {
  assert.deepEqual(errors(tree("# A\n\nIt works. <!-- claim: a.b -->\n")), []);
});

test("a block without a mark", () => {
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n\nSo does this.\n")), [`${D}01-a.md:3: no claim, "untested" or "no claim" mark`]);
});

test("untested needs a reason", () => {
  for (const mark of ["<!-- untested -->", "<!-- untested: -->", "<!-- untested:   -->"]) {
    assert.deepEqual(errors(tree(`It works. <!-- claim: a.b -->\n\nBeep. ${mark}\n`)), [`${D}01-a.md:3: "untested" needs a reason`]);
  }
});

test("untested and no claim are listed", () => {
  const r = check(tree("It works. <!-- claim: a.b -->\n\nBeep\nbeep. <!-- untested: only macOS can -->\n\n- Now on. <!-- no claim -->\n"));
  assert.deepEqual(r, {
    errors: [],
    untested: [{ at: `${D}01-a.md:3`, text: "Beep beep.", reason: "only macOS can" }],
    noClaim: [
      { at: `${D}01-a.md:6`, text: "Now on." },
      { at: `${D}index.md:3`, text: "[A](01-a.md)" },
      { at: `${D}index.md:5`, text: "How it is made: [README](README.md)." },
    ],
  });
});

test("an ID is defined once", () => {
  assert.deepEqual(errors(tree("One. <!-- claim: a.b -->\n\nTwo. <!-- claim: a.b -->\n")), [`${D}01-a.md:3: a.b is already defined in ${D}01-a.md:1`]);
});

test("an ID has two parts", () => {
  for (const id of ["ab", "A.b", "a.b.c", "a b.c", ""]) {
    assert.deepEqual(errors(tree(`It works. <!-- claim: a.b -->\n\nMore. <!-- claim: ${id} -->\n`)), [`${D}01-a.md:3: "${id}" is no claim ID (area.fact)`]);
  }
});

test("a claim that no test names", () => {
  const missing = [`${D}01-a.md:1: no test names a.b`];
  const text = "It works. <!-- claim: a.b -->\n";
  assert.deepEqual(errors(tree(text, spec('test("it works", () => {});'))), missing);
  assert.deepEqual(errors(tree(text, spec('// test("it works [a.b]", () => {});\n/*\ntest("it works [a.b]", () => {});\n*/'))), missing);
  const rust = (source: string) => ({ ...spec(""), rustTests: new Map([["crates/x/tests/x.rs", source]]) });
  assert.deepEqual(errors(tree(text, rust("/// claim: a.b\n#[test]\n#[ignore]\nfn it() {}\n"))), missing);
  assert.deepEqual(errors(tree(text, rust('/// claim: a.b\n#[ignore = "slow"]\n#[test]\nfn it() {}\n'))), missing);
  assert.deepEqual(errors(tree(text, rust("/// claim: a.b\nfn helper() {}\n\n#[test]\nfn it() {}\n"))), missing);
  const ui = (source: string) => ({ ...spec(""), uiTests: new Map([["app/ui/src/x.test.ts", source]]) });
  for (const how of ["skip", "todo"]) assert.deepEqual(errors(tree(text, ui(`it.${how}("works [a.b]", () => {});`))), missing);
  assert.deepEqual(errors(tree(text, ui('describe.skip("x", () => {\n  it("works [a.b]", () => {});\n});'))), missing);
});

test("a UI test or a Rust test proves a claim", () => {
  const text = "It works. <!-- claim: a.b -->\n";
  for (const source of ['it("works [a.b]", () => {});', "test(\n  'works [a.x, a.b]',\n  () => {});", "it.each([1])(`works [a.b]`, () => {});"]) {
    const t = tree(source.includes("a.x") ? `${text}\nMore. <!-- claim: a.x -->\n` : text, { ...spec(""), uiTests: new Map([["app/ui/src/x.test.ts", source]]) });
    assert.deepEqual(errors(t), [], source);
  }
  for (const source of ["/// claim: a.b\n#[test]\nfn it() {}\n", "/// It does.\n/// claim: a.b\n#[tokio::test]\nasync fn it() {}\n", '    /// claim: a.b\n    #[tokio::test(flavor = "multi_thread")]\n    async fn it() {}\n']) {
    assert.deepEqual(errors(tree(text, { ...spec(""), rustTests: new Map([["crates/x/tests/x.rs", source]]) })), [], source);
  }
});

test("a test that names an unknown claim", () => {
  const t = tree("It works. <!-- claim: a.b -->\n", spec('test("it works [a.b]", () => {});\n\n\ntest("more [a.x]", () => {});\n'));
  assert.deepEqual(errors(t), [`${S}01-a.spec.ts:4: no chapter defines a.x`]);
  // Other brackets in the title of a UI test are its own affair.
  const ui = new Map([["app/ui/src/x.test.ts", 'it("reads [1, 2] and [x]", () => {});\nit("a list [x]", () => {});\n']]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n", { uiTests: ui })), []);
});

test("skipped tests in the handbook", () => {
  for (const how of ["test.skip", "test.fixme", "test.only", "test.fail", "test.describe.skip", "test.describe.only", "test.info().skip", "info.fixme"]) {
    const t = tree("It works. <!-- claim: a.b -->\n", spec(`test("it works [a.b]", () => {});\n${how}("x", () => {});\n`));
    assert.deepEqual(errors(t), [`${S}01-a.spec.ts:2: ${how}: every test in the handbook runs`]);
  }
});

test("a chapter, its spec and the index belong together", () => {
  const text = "It works. <!-- no claim -->\n";
  assert.deepEqual(errors(tree(text, { specs: new Map() })), [`${D}01-a.md: no spec ${S}01-a.spec.ts`]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n", { specs: new Map([...tree("").specs, ["02-b.spec.ts", ""]]) })), [`${S}02-b.spec.ts: no chapter ${D}02-b.md`]);
  assert.deepEqual(errors(tree(text, { ...spec(""), index: "# Handbook\n" })), [`${D}01-a.md: not linked in index.md`]);
  assert.deepEqual(errors(tree(text, { ...spec(""), index: "[A](01-a.md) [B](02-b.md) <!-- no claim -->\n" })), [`${D}index.md: links 02-b.md, which doesn't exist`]);
});

test("images", () => {
  const text = `It works. <!-- claim: a.b -->\n\n${PNG}\n`;
  const taken = 'test("it works [a.b]", async () => { await capture(page, "shot"); });\n';
  const images = ["shot.png"];
  assert.deepEqual(errors(tree(text, { ...spec(taken), images })), []);
  assert.deepEqual(errors(tree(text, { ...spec(taken.replace("page,", "page.getByRole('x', { name: \"y\" }),\n ")), images })), []);
  assert.deepEqual(errors(tree(text, spec(taken))), [`${D}01-a.md:3: images/shot.png doesn't exist`]);
  assert.deepEqual(errors(tree(text, { images })), [`${D}01-a.md:3: ${S}01-a.spec.ts doesn't take images/shot.png`]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n", { ...spec(taken), images })), [`${D}images/shot.png: 01-a.md doesn't show it`]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n", { images })), [`${D}images/shot.png: no chapter shows it`]);
  assert.deepEqual(errors(tree(text.replace("A picture", ""), { ...spec(taken), images })), [`${D}01-a.md:3: an image needs a text that describes it`]);
  assert.deepEqual(errors(tree(text.replace("images/shot.png", "../x.png"), { ...spec(taken), images: [] })), [
    `${D}01-a.md:3: an image must be images/<name>.png, not ../x.png`,
    `${D}images/shot.png: 01-a.md doesn't show it`,
  ]);
});

test("marks anywhere in a block, and blocks of every kind", () => {
  const text = [
    "# A", "", "It works, <!-- claim: a.b --> and it", "goes on. <!-- claim: a.c, a.d -->", "",
    "- One <!-- claim: a.e -->", "  - Nested, on", "    two lines <!-- claim: a.f -->", "- Two <!-- claim: a.g -->", "",
    "1. First <!-- claim: a.h -->", "2. Second", "   line two <!-- claim: a.i -->", "",
    "| Key | What |", "|---|:--|", "| ⌘T | New <!-- claim: a.j --> |", "| ⌘B | Hide <!-- claim: a.k --> |", "",
    "```sh", "echo <!-- cliam: x -->", "", "- no list", "```", "",
    "> Mind this. <!-- no claim -->", "",
  ].join("\n");
  const ids = [..."bcdefghijk"].map((c) => `a.${c}`).join(", ");
  const source = spec(`test("all [${ids}]", () => {});`);
  assert.deepEqual(errors(tree(text, source)), []);
  assert.deepEqual(errors(tree(text.replaceAll("\n", "\r\n"), source)), []);
  // Each kind is a block of its own: without its mark, it is missed.
  for (const [id, line] of [["a.e", 6], ["a.f", 7], ["a.g", 9], ["a.i", 12], ["a.k", 18]] as const) {
    const t = tree(text.replace(` <!-- claim: ${id} -->`, ""), spec(source.specs.get("01-a.spec.ts")!.replace(new RegExp(`, ${id}`), "")));
    assert.deepEqual(errors(t), [`${D}01-a.md:${line}: no claim, "untested" or "no claim" mark`], id);
  }
});

test("unknown and stray marks", () => {
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n\nMore. <!-- cliam: a.c -->\n")), [
    `${D}01-a.md:3: unknown mark "cliam: a.c"`,
    `${D}01-a.md:3: no claim, "untested" or "no claim" mark`,
  ]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n\n<!-- no claim -->\n")), [`${D}01-a.md:3: a mark without a text`]);
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n\nMore. <!-- no claim\n")), [`${D}01-a.md:3: a mark that doesn't end`]);
});

test("strings and regular expressions that look like comments", () => {
  const source = 'const url = "http://x"; const re = /["\\/*]/; const t = `// ${1}`;\ntest("it works [a.b]", () => {});\n';
  assert.deepEqual(errors(tree("It works. <!-- claim: a.b -->\n", spec(source))), []);
});

test("a test that doesn't have to pass proves nothing", () => {
  const text = "It works. <!-- claim: a.b -->\n";
  const missing = [`${D}01-a.md:1: no test names a.b`];
  for (const source of [
    'it.fails("works [a.b]", () => {});',
    'it("works [a.b]", { skip: true }, () => {});',
    'it("works [a.b]", { retry: 1, fails: true }, () => {});',
    'it.skipIf(true)("works [a.b]", () => {});',
    'describe.skipIf(true)("x", () => { it("works [a.b]", () => {}); });',
    'describe.concurrent.skip("x", () => { it("works [a.b]", () => {}); });',
  ]) {
    assert.deepEqual(errors(tree(text, { ...spec(""), uiTests: new Map([["app/ui/src/x.test.ts", source]]) })), missing, source);
  }
  for (const source of [
    '/// claim: a.b\n#[cfg_attr(target_os = "macos", ignore)]\n#[test]\nfn it() {}\n',
    "/*\n/// claim: a.b\n#[test]\nfn it() {}\n*/\n",
  ]) {
    assert.deepEqual(errors(tree(text, { ...spec(""), rustTests: new Map([["crates/x/tests/x.rs", source]]) })), missing, source);
  }
  // Options that change nothing about that are fine.
  assert.deepEqual(errors(tree(text, { ...spec(""), uiTests: new Map([["app/ui/src/x.test.ts", 'it("works [a.b]", { timeout: 5 }, () => {});']]) })), []);
});

test("the index is checked like a chapter", () => {
  const index = "It works. <!-- claim: a.b -->\n\nIt sings.\n\n1. [A](01-a.md) <!-- no claim -->\n";
  assert.deepEqual(errors(tree("On. <!-- no claim -->\n", { index })), [`${D}index.md:3: no claim, "untested" or "no claim" mark`]);
});

test("Markdown that hides blocks", () => {
  const no = (line: number) => `${D}01-a.md:${line}: no claim, "untested" or "no claim" mark`;
  const ok = "It works. <!-- claim: a.b -->\n\n";
  assert.deepEqual(errors(tree(`${ok}Key | What\n--- | ---\n⌘T | New\n⌘B | Hide <!-- no claim -->\n`)), [no(5)]);
  assert.deepEqual(errors(tree(`${ok}\`\`\`sh\n~~~\n\`\`\`\n\nHidden.\n`)), [no(7)]);
  assert.deepEqual(errors(tree(`${ok}\`\`\`\`md\n\`\`\`\n\`\`\`\`\n\nHidden.\n`)), [no(7)]);
  assert.deepEqual(errors(tree(`${ok}> One.\n>\n> Two. <!-- no claim -->\n`)), [no(3)]);
});
