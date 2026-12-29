// node scripts/licenses.mjs <out>: the licences of everything in the app, as
// most of them ask for. Run by copy-sidecars.sh, so every bundle has it.
import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const APP = path.join(import.meta.dirname, "..");
/** The programs in the bundle that are Rust. */
const PROGRAMS = ["cthux-app", "rlyehd", "cthux-holder", "cthux-hook"];

/** All of them allow an app under the MIT licence, if their text comes along. MPL-2.0 also wants the address of the source. */
const KNOWN = new Set(["MIT", "MIT-0", "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unlicense", "CC0-1.0", "MPL-2.0", "OFL-1.1"]);

const names = (license) => (license ?? "none").split(/\s+(?:OR|AND)\s+|\/|[()]/).map((n) => n.trim()).filter(Boolean);
export const unknown = (license) => names(license).filter((n) => !KNOWN.has(n));

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;
const BSD3 = `Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;

/** For the parts that come without their text. */
function standardText({ name, license, authors }) {
  const holder = authors.map((a) => a.replace(/\s*<[^>]*>/, "")).join(", ") || `the authors of ${name}`;
  const may = names(license);
  if (may.includes("MIT")) return `Copyright (c) ${holder}\n\n${MIT}`;
  if (may.includes("BSD-3-Clause")) return `Copyright (c) ${holder}\n\n${BSD3}`;
  if (may.includes("MPL-2.0")) return "This part is subject to the terms of the Mozilla Public License, v. 2.0, unchanged.\nThe licence is at https://mozilla.org/MPL/2.0/, the source at the address above.";
  return null;
}

const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);

/** The file. `parts`: `{ name, version, license, url, authors, texts }`. */
export function render(parts) {
  const problems = [];
  const groups = new Map();
  for (const part of [...parts].sort(byName)) {
    const title = `${part.name} ${part.version}`.trim();
    const strange = unknown(part.license);
    if (strange.length > 0) problems.push(`${title}: ${strange.join(", ")}`);
    const own = part.texts.map((t) => t.replace(/\r\n/g, "\n").trim()).filter(Boolean);
    const text = own.length > 0 ? own.join("\n\n") : strange.length > 0 ? "" : standardText(part);
    if (text === null) problems.push(`${title}: no licence text for ${part.license}`);
    const line = `${title} (${part.license})${part.url ? `, ${part.url}` : ""}`;
    groups.set(text, [...(groups.get(text) ?? []), line]);
  }
  if (problems.length > 0) throw new Error(`Look at these licences first (app/scripts/licenses.mjs):\n${problems.join("\n")}`);
  const line = "=".repeat(78);
  return `cthux contains the work of others. Thank you!\n\n${[...groups].map(([text, titles]) => `${line}\n${titles.join("\n")}\n${line}\n\n${text}\n`).join("\n")}`;
}

/** The packages from elsewhere that `programs` are linked with, from `cargo metadata`. */
export function shippedCrates(metadata, programs) {
  const packages = new Map(metadata.packages.map((p) => [p.id, p]));
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const next = metadata.packages.filter((p) => p.source === null && programs.includes(p.name)).map((p) => p.id);
  while (next.length > 0) {
    const id = next.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) next.push(d.pkg);
  }
  return [...seen].map((id) => packages.get(id)).filter((p) => p.source !== null);
}

const read = (...at) => readFileSync(path.join(...at), "utf8");
/** Which of a part's files say how it may be used. */
export function chosen(files, license) {
  const all = files.filter((f) => /^(un)?licen[sc]e|^copying|^copyright|^notice/i.test(f));
  const mit = all.filter((f) => /[-_.]mit\b/i.test(f));
  return mit.length > 0 && names(license).includes("MIT") && !/\bAND\b/.test(license) ? mit : all;
}
const textsIn = (dir, license) => chosen(readdirSync(dir, { withFileTypes: true }).filter((f) => f.isFile()).map((f) => f.name), license).map((f) => read(dir, f));

function crates() {
  const args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", "aarch64-apple-darwin", "--manifest-path", path.join(APP, "../Cargo.toml")];
  const metadata = JSON.parse(execFileSync("cargo", args, { encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] }));
  return shippedCrates(metadata, PROGRAMS).map((p) => ({ ...p, url: p.repository ?? "", texts: textsIn(path.dirname(p.manifest_path), p.license) }));
}

function packages() {
  const list = execFileSync("npm", ["ls", "--omit=dev", "--all", "--parseable"], { cwd: APP, encoding: "utf8" });
  return list.trim().split("\n").slice(1).map((dir) => {
    const p = JSON.parse(read(dir, "package.json"));
    const author = typeof p.author === "string" ? p.author : p.author?.name;
    const url = (typeof p.repository === "string" ? p.repository : p.repository?.url)?.replace(/^git\+/, "").replace(/\.git$/, "").replace(/^[\w.-]+\/[\w.-]+$/, "https://github.com/$&");
    return { name: p.name, version: p.version, license: p.license ?? null, url: url ?? p.homepage ?? "", authors: author ? [author] : [], texts: textsIn(dir, p.license) };
  });
}

/** What no package list names. */
const others = () => [
  { name: "JetBrains Mono", version: "", license: "OFL-1.1", url: "https://github.com/JetBrains/JetBrainsMono", authors: [], texts: [read(APP, "ui/src/fonts/OFL.txt")] },
  // Compiled into ghostty-web.
  { name: "Ghostty", version: "(in ghostty-web)", license: "MIT", url: "https://github.com/ghostty-org/ghostty", authors: ["2024 Mitchell Hashimoto, Ghostty contributors"], texts: [] },
  { name: "The Rust standard library", version: "", license: "MIT OR Apache-2.0", url: "https://github.com/rust-lang/rust", authors: ["The Rust Project Contributors"], texts: [] },
];

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const out = process.argv[2];
  try {
    if (!out) throw new Error("usage: node scripts/licenses.mjs <out>");
    const parts = [...crates(), ...packages(), ...others()];
    const text = render(parts);
    mkdirSync(path.dirname(out), { recursive: true });
    writeFileSync(out, text);
    console.log(`${out}: ${parts.length} parts`);
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
