// The bridge's stand-in for the updater (crates/cthux-test-bridge/src/update.rs):
// what there is to find, and how a download ends.
import { access, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import type { Cthux } from "./test.ts";

/** What "What's new" shows. */
const NOTES = "- Each card shows the branch its session is on\n- The left menu has a search for session names\n- A link in a terminal opens with one click";

/** From the next check on there is version 0.2.0. */
export const offer = (cthux: Cthux) => writeFile(path.join(cthux.state, "update.json"), JSON.stringify({ version: "0.2.0", notes: NOTES }));
/** From the next check on the check fails with `why`. */
export const noAnswer = (cthux: Cthux, why: string) => writeFile(path.join(cthux.state, "update.json"), JSON.stringify({ error: why }));
/** From the next check on there is nothing newer. */
export const noOffer = (cthux: Cthux) => rm(path.join(cthux.state, "update.json"));
/** A download, which waits at 40%, goes on or breaks off. */
export const download = (cthux: Cthux, how: "go" | "fail") => writeFile(path.join(cthux.state, "update-go"), how);
/** The next download waits again. */
export const holdDownload = (cthux: Cthux) => rm(path.join(cthux.state, "update-go"));
/** Whether cthux asked to be restarted. */
export const restarted = (cthux: Cthux) => access(path.join(cthux.state, "update-restarted")).then(() => true, () => false);

/** As at the start of cthux: it knows of 0.2.0. */
export async function known(cthux: Cthux) {
  await offer(cthux);
  await cthux.invoke("check_for_update");
}
