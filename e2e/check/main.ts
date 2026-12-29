// Fails if a claim in the handbook has no test. `--list` also shows what the
// chapters say without one.
import path from "node:path";
import { check, readTree } from "./claims.ts";

const report = check(readTree(path.resolve(import.meta.dirname, "../..")));
if (process.argv.includes("--list")) {
  console.log("Untested, to try by hand before a release:");
  for (const u of report.untested) console.log(`  ${u.at}: ${u.text}\n    ${u.reason}`);
  console.log("Says nothing about cthux:");
  for (const n of report.noClaim) console.log(`  ${n.at}: ${n.text}`);
}
for (const e of report.errors) console.error(e);
process.exit(report.errors.length > 0 ? 1 : 0);
