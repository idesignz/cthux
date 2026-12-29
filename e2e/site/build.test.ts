import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { crc32 } from "node:zlib";
import { buildSite, cleanPng, type Source } from "./build.ts";

function chunk(type: string, data = ""): Buffer {
  const body = Buffer.from(type + data, "latin1");
  const size = Buffer.alloc(4);
  size.writeUInt32BE(data.length);
  const sum = Buffer.alloc(4);
  sum.writeUInt32BE(crc32(body));
  return Buffer.concat([size, body, sum]);
}
const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const png = (...chunks: Buffer[]) => Buffer.concat([SIGNATURE, ...chunks]);
const PICTURE = png(chunk("IHDR", "0123456789abc"), chunk("IDAT", "x"), chunk("IEND"));

const INDEX = "# cthux handbook\n\n1. [First](01-a.md): start. <!-- no claim -->\n2. [Second](02-b.md): go on. <!-- no claim -->\n";

/** Two chapters; `a` is the text of the first. */
function source(a = "Text. <!-- claim: a.b -->", change: Partial<Source> = {}): Source {
  return {
    index: INDEX,
    chapters: new Map([
      ["01-a.md", `# The start\n\n${a}\n`],
      ["02-b.md", "# The rest\n\n## Go on\n\nMore. <!-- claim: a.c -->\n\n![A shot](images/shot.png)\n"],
    ]),
    images: new Map([["shot.png", PICTURE], ["arranged.png", PICTURE]]),
    engraving: "svg {}",
    style: "body {}",
    home: "h1 {}",
    icon: "<svg/>",
    privacy: "# Privacy\n\n{{button}}\n\n{{contact}}\n",
    count: "// counts",
    ...change,
  };
}
const page = (s: Source, file: string) => {
  const html = buildSite(s, "v1").get(`handbook/${file}`);
  assert.equal(typeof html, "string");
  return html as string;
};
const a = (text: string) => page(source(text), "a/index.html");

test("the files, without the chapters' numbers", () => {
  const files = buildSite(source(), "v1");
  assert.deepEqual([...files.keys()].sort(), [
    "handbook/a/index.html",
    "handbook/b/index.html",
    "handbook/icon.svg",
    "handbook/images/arranged.png",
    "handbook/images/shot.png",
    "handbook/index.html",
    "handbook/style.css",
    "handbook/version.txt",
    "home.css",
    "index.html",
  ]);
  assert.equal(files.get("handbook/version.txt"), "v1\n");
  assert.equal(files.get("handbook/style.css"), "svg {}\nbody {}");
  assert.equal(files.get("home.css"), "svg {}\nh1 {}");
});

test("the menu follows index.md and shows where you are", () => {
  const nav = /<nav class="menu"[\s\S]*?<\/nav>/.exec(page(source(), "b/index.html"))![0];
  assert.deepEqual([...nav.matchAll(/<a href="([^"]*)"( aria-current="page")?>([^<]*)<\/a>/g)].map((m) => [m[1], m[3], m[2] !== undefined]), [
    ["../", "Overview", false],
    ["../a/", "First", false],
    ["../b/", "Second", true],
  ]);
});

test("previous and next", () => {
  assert.match(a("Text."), /<a rel="next" href="\.\.\/b\/">/);
  assert.doesNotMatch(a("Text."), /rel="prev"/);
  assert.match(page(source(), "b/index.html"), /<a rel="prev" href="\.\.\/a\/">/);
  assert.doesNotMatch(page(source(), "b/index.html"), /rel="next"/);
});

test("marks are gone wherever they stand", () => {
  const html = a("One. <!-- claim: a.b --> Two. <!-- untested: only\nmacOS can -->\n\n| Key | What |\n|---|---|\n| ⌘1 | Go there <!-- claim: a.d --> |\n\n<!-- no claim -->\n\nEnd.");
  assert.doesNotMatch(html, /<!--|--&gt;|claim|untested/);
  assert.match(html, /One\.\s+Two\./);
  assert.match(html, /<td>Go there\s*<\/td>/);
  assert.match(html, /<p>End\.<\/p>/);
});

test("marks in headings, menu and pictures are gone, too", () => {
  const s = source("[down](#more)\n\n## More <!-- claim: a.b -->\n\n![Shot <!-- no claim -->](images/shot.png)", {
    index: "# H <!-- no claim -->\n\n1. [First <!-- no claim -->](01-a.md)\n2. [Second](02-b.md)\n",
  });
  s.chapters.set("01-a.md", s.chapters.get("01-a.md")!.replace("# The start", "# The start <!-- no claim -->"));
  const html = page(s, "a/index.html");
  assert.doesNotMatch(html, /<!--|&lt;!--|claim/);
  assert.match(html, /<title>The start · cthux handbook<\/title>/);
  assert.match(html, /<h2 id="more">/);
  assert.match(html, / alt="Shot"/);
  assert.match(html, /aria-current="page">First<\/a>/);
});

test("code is shown as typed", () => {
  const html = a("`<!-- x -->` here\n\n```\n<b>bold</b> <!-- y -->\n```");
  assert.match(html, /<code>&lt;!-- x --&gt;<\/code>/);
  assert.match(html, /&lt;b&gt;bold&lt;\/b&gt; &lt;!-- y --&gt;/);
});

test("links between chapters", () => {
  assert.match(a("[B](02-b.md#go-on) and [B](02-b.md)"), /<a href="\.\.\/b\/#go-on">B<\/a> and <a href="\.\.\/b\/">B<\/a>/);
  assert.match(a("## Here\n\n[up](#here)"), /<h2 id="here">[\s\S]*<a href="#here">/);
  assert.match(page(source(), "index.html"), /<li><a href="b\/">Second<\/a>/);
  assert.match(page(source(), "b/index.html"), /<img src="\.\.\/images\/shot\.png" alt="A shot"/);
});

test("what would be broken stops the build, all of it at once", () => {
  const wrong = (text: string, says: RegExp) => assert.throws(() => a(text), says);
  wrong("[x](03-c.md)", /01-a\.md: .*03-c\.md/);
  wrong("[x](02-b.md#gone)", /01-a\.md: .*02-b\.md#gone/);
  wrong("[x](README.md)", /01-a\.md: .*README\.md/);
  wrong("![x](images/gone.png)", /01-a\.md: .*images\/gone\.png/);
  wrong("a <b>c</b>", /01-a\.md: .*<b>/);
  wrong("<div>c</div>", /01-a\.md: .*<div>/);
  wrong("Text. <!-- claim: a.b", /01-a\.md: .*doesn't end/);
  wrong("[x](javascript:alert)", /01-a\.md: .*javascript:alert/);
  wrong("[x](03-c.md)\n\n[y](04-d.md)", /03-c\.md[\s\S]*\n[\s\S]*04-d\.md/);
  assert.throws(() => buildSite(source("Text.", { index: "# H\n\n1. [First](01-a.md)\n" }), "v1"), /02-b\.md: .*index\.md/);
});

test("the page itself", () => {
  const html = a("[out](https://example.com/)");
  assert.match(html, /^<!doctype html>\n<html lang="en">/);
  assert.match(html, /<title>The start · cthux handbook<\/title>/);
  assert.match(page(source(), "index.html"), /<title>cthux handbook<\/title>/);
  assert.match(html, /<meta name="viewport"/);
  assert.doesNotMatch(html, /<script|<link[^>]*https?:|src="https?:/);
  assert.match(html, /<link rel="stylesheet" href="\.\.\/style\.css">/);
});

test("tentacles: only decoration, and still on wish", () => {
  const html = a("Text.");
  const svg = /<svg class="tentacles"[\s\S]*?<\/svg>/.exec(html)![0];
  assert.match(svg, /^<svg class="tentacles" aria-hidden="true"/);
  assert.ok(svg.match(/<path /g)!.length >= 4 && svg.match(/<circle /g)!.length >= 20);
  assert.doesNotMatch(svg, /NaN|Infinity/);
  // The page's security policy would drop it.
  assert.doesNotMatch(html, /\sstyle=/);
  const css = readFileSync(new URL("engraving.css", import.meta.url), "utf8");
  const moves = css.split("@media (prefers-reduced-motion: no-preference)");
  assert.equal(moves.length, 2);
  assert.doesNotMatch(moves[0]!, /animation/);
});

test("a table scrolls in a box of its own", () => {
  assert.match(a("| A | B |\n|---|---|\n| 1 | 2 |"), /<div class="wide"><table>/);
});

test("the site's pictures are cleaned", () => {
  const image = png(chunk("IHDR", "0123456789abc"), chunk("tEXt", "secret"), chunk("IDAT", "x"), chunk("IEND"));
  const site = buildSite(source("Text.", { images: new Map([["shot.png", image], ["arranged.png", PICTURE]]) }), "v1");
  assert.deepEqual(Buffer.from(site.get("handbook/images/shot.png") as Uint8Array), PICTURE);
});

test("a picture carries only the picture", () => {
  const extra = ["tEXt", "iTXt", "zTXt", "eXIf", "tIME"].map((t) => chunk(t, "secret"));
  const kept = [chunk("IHDR", "0123456789abc"), chunk("sRGB", "0"), chunk("pHYs", "123456789"), chunk("IDAT", "x"), chunk("IEND")];
  assert.deepEqual(Buffer.from(cleanPng(png(kept[0]!, ...extra, ...kept.slice(1)))), png(...kept));
  // What stands after the end isn't part of the picture.
  assert.deepEqual(Buffer.from(cleanPng(Buffer.concat([png(...kept), Buffer.from("secret")]))), png(...kept));
  assert.throws(() => cleanPng(Buffer.from("GIF89a")), /no PNG/);
  assert.throws(() => cleanPng(PICTURE.subarray(0, 30)), /no PNG|cut off/);
});

const CONTACT = "Ada <Example> & Co <ada@example.com>";
const counting = (s = source(), contact = CONTACT) => buildSite(s, "v1", contact);

test("with a contact, every page counts and links to the privacy page", () => {
  const files = counting();
  assert.equal(files.get("handbook/count.js"), "// counts");
  for (const [file, up] of [["", ""], ["a/", "../"], ["b/", "../"], ["privacy/", "../"]]) {
    const html = files.get(`handbook/${file}index.html`) as string;
    assert.ok(html.includes(`<script src="${up}count.js" defer></script>`), file);
    assert.ok(html.includes(`<footer><a href="${up}privacy/"`), file);
    // The security policy would block it.
    assert.doesNotMatch(html, /<script(?![^>]* src=)|\son\w+=/);
  }
});

test("the privacy page names the contact, and is no chapter", () => {
  const html = counting().get("handbook/privacy/index.html") as string;
  assert.match(html, /<title>Privacy · cthux handbook<\/title>/);
  assert.match(html, /Ada &lt;Example&gt; &amp; Co, <a href="mailto:ada@example\.com">ada@example\.com<\/a>/);
  assert.match(html, /<p id="counting" hidden><button type="button"><\/button>/);
  assert.doesNotMatch(html, /\{\{|rel="prev"|rel="next"/);
  assert.doesNotMatch(/<nav class="menu"[\s\S]*?<\/nav>/.exec(html)![0], /privacy|aria-current/);
  assert.doesNotMatch(counting().get("handbook/b/index.html") as string, /rel="next"/);
});

test("without a contact nothing counts", () => {
  const files = buildSite(source(), "v1");
  assert.ok(!files.has("handbook/count.js") && !files.has("handbook/privacy/index.html"));
  for (const [file, html] of files) if (file.endsWith(".html")) assert.doesNotMatch(html as string, /<script|privacy|<footer/i);
});

test("no counting without a usable contact, button or place for the page", () => {
  for (const contact of ["", "Ada", "ada@example.com", "Ada <ada>"]) assert.throws(() => counting(source(), contact), /contact/);
  assert.throws(() => counting(source("Text.", { privacy: "# Privacy\n\n{{contact}}\n" })), /privacy\.md: .*button/);
  assert.throws(() => counting(source("Text.", { privacy: "# Privacy\n\n{{button}}\n" })), /privacy\.md: .*contact/);
  const s = source("Text.", { index: `${INDEX}3. [Third](03-privacy.md)\n` });
  s.chapters.set("03-privacy.md", "# Third\n");
  assert.throws(() => counting(s), /same name/);
});

const home = (contact?: string) => buildSite(source(), "v1", contact).get("index.html") as string;

test("the homepage's button loads the newest release", () => {
  assert.match(home(), /<a class="get" href="https:\/\/github\.com\/idesignz\/cthux\/releases\/latest\/download\/cthux\.dmg">Download for Mac<\/a>/);
  assert.equal(home().match(/class="get"/g)!.length, 1);
  assert.match(home(), /<h1>See which session needs you<\/h1>/);
  assert.match(home(), /For Macs with Apple silicon and macOS 26 or later\./);
});

test("everything the homepage needs is there", () => {
  for (const contact of [undefined, CONTACT]) {
    const files = buildSite(source(), "v1", contact);
    const links = [...home(contact).matchAll(/(?:href|src)="(?!https:)([^"#]+)"/g)].map((m) => m[1]!);
    assert.ok(links.includes("handbook/") && links.includes("home.css") && links.includes("handbook/images/arranged.png"));
    for (const link of links) assert.ok(files.has(link.endsWith("/") ? `${link}index.html` : link), link);
  }
});

test("the homepage counts and links to privacy only with a contact", () => {
  assert.doesNotMatch(home(), /<script|privacy/i);
  assert.match(home(CONTACT), /<script src="handbook\/count\.js" defer><\/script>/);
  assert.match(home(CONTACT), /<a href="handbook\/privacy\/">Privacy<\/a>/);
});

test("nothing inline, which the security policy would block", () => {
  assert.doesNotMatch(home(CONTACT), /\sstyle=|<style|\son\w+=|<script(?![^>]* src=)/);
});

test("the homepage's picture has to exist", () => {
  assert.throws(() => buildSite(source("Text.", { images: new Map([["shot.png", PICTURE]]) }), "v1"), /arranged\.png/);
});

test("the privacy page says what the app asks GitHub", () => {
  const updates = /^## Updates$([\s\S]*?)^## /m.exec(readFileSync(new URL("privacy.md", import.meta.url), "utf8"))?.[1] ?? "";
  assert.match(updates, /GitHub/);
  assert.match(updates, /once a day/);
  assert.match(updates, /IP address/);
});
