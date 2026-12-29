import assert from "node:assert/strict";
import { test } from "node:test";
import { chosen, render, shippedCrates, unknown } from "./licenses.mjs";

const part = (over) => ({ name: "a", version: "1.0.0", license: "MIT", url: "https://a.example/", authors: [], texts: ["Text A"], ...over });

test("each part with its licence and address, and a text once for all that share it", () => {
  const out = render([part({ name: "b", texts: ["Same"] }), part({ name: "a", texts: ["Same\n"] }), part({ name: "c", license: "ISC", texts: ["Other", "Notice"] })]);
  assert.match(out, /a 1\.0\.0 \(MIT\), https:\/\/a\.example\/\nb 1\.0\.0 \(MIT\)/);
  assert.equal(out.split("Same").length, 2);
  assert.match(out, /c 1\.0\.0 \(ISC\)[\s\S]*Other[\s\S]*Notice/);
});

test("without a text of its own: the standard one, with the authors", () => {
  const mit = render([part({ license: "Zlib OR Apache-2.0 OR MIT", texts: [], authors: ["Ada <ada@example.com>"] })]);
  assert.match(mit, /Copyright \(c\) Ada\n[\s\S]*Permission is hereby granted, free of charge/);
  assert.doesNotMatch(mit, /ada@example/);
  assert.match(render([part({ name: "x", texts: [] })]), /Copyright \(c\) the authors of x\n/);
  assert.match(render([part({ license: "BSD-3-Clause", texts: [] })]), /Redistribution and use in source and binary forms/);
  assert.match(render([part({ license: "MPL-2.0", texts: [] })]), /https:\/\/mozilla\.org\/MPL\/2\.0\//);
  assert.throws(() => render([part({ license: "ISC", texts: [] })]), /a 1\.0\.0: no licence text/);
});

test("a licence that nobody has looked at stops it", () => {
  assert.deepEqual(unknown("(MIT OR Apache-2.0) AND Unicode-3.0"), []);
  assert.deepEqual(unknown("Unlicense/MIT"), []);
  assert.deepEqual(unknown("GPL-3.0-only OR MIT"), ["GPL-3.0-only"]);
  assert.deepEqual(unknown(null), ["none"]);
  assert.throws(() => render([part({ license: "AGPL-3.0" }), part({ name: "b", license: null })]), /a 1\.0\.0: AGPL-3\.0[\s\S]*b 1\.0\.0: none/);
});

test("with a choice of licences, MIT's text is enough", () => {
  const both = ["LICENSE-APACHE", "LICENSE-MIT", "README.md", "src"];
  assert.deepEqual(chosen(both, "MIT OR Apache-2.0"), ["LICENSE-MIT"]);
  assert.deepEqual(chosen(both, "MIT/Apache-2.0"), ["LICENSE-MIT"]);
  assert.deepEqual(chosen(both, "Apache-2.0 AND MIT"), ["LICENSE-APACHE", "LICENSE-MIT"]);
  assert.deepEqual(chosen(["COPYING", "NOTICE", "UNLICENSE", "licence.txt"], "Unlicense OR MIT"), ["COPYING", "NOTICE", "UNLICENSE", "licence.txt"]);
});

test("only the crates that end up in the programs", () => {
  const pkg = (id, source = "registry") => ({ id, name: id, version: "1.0.0", license: "MIT", repository: null, authors: [], source, manifest_path: `/${id}/Cargo.toml` });
  const dep = (id, kind = null) => ({ pkg: id, dep_kinds: [{ kind }] });
  const metadata = {
    packages: [pkg("cthux-app", null), pkg("other", null), pkg("used"), pkg("below"), pkg("builds"), pkg("tests"), pkg("elsewhere")],
    resolve: {
      nodes: [
        { id: "cthux-app", deps: [dep("used"), dep("builds", "build"), dep("tests", "dev")] },
        { id: "used", deps: [dep("below")] },
        { id: "other", deps: [dep("elsewhere")] },
        ...["below", "builds", "tests", "elsewhere"].map((id) => ({ id, deps: [] })),
      ],
    },
  };
  assert.deepEqual(shippedCrates(metadata, ["cthux-app"]).map((p) => p.name).sort(), ["below", "used"]);
});
