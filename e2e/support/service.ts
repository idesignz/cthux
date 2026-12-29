// A service of its own for one test: the bridge (crates/cthux-test-bridge)
// with an empty state folder and an empty home folder.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { createInterface } from "node:readline";

export const repo = path.resolve(import.meta.dirname, "../..");
const bin = (name: string) => path.join(repo, "target/debug", name);

export interface Service {
  /** The page's WebSocket. */
  url: string;
  /** HOME, which cthux and the shells show as `~`. */
  home: string;
  /** CTHUX_HOME. */
  state: string;
  /** The bridge's. */
  pid: number;
  log(): Promise<string>;
  /** Ends everything the bridge started, and removes both folders. */
  close(): Promise<void>;
}

/** `more`: further variables for the service, which the bridge has to know. */
export async function startService(more: Record<string, string> = {}): Promise<Service> {
  for (const name of ["cthux-test-bridge", "rlyehd", "cthux-holder", "cthux-hook"]) {
    if (!existsSync(bin(name))) {
      throw new Error(`${bin(name)} is missing. Build it with: lockf -k /private/tmp/cthux-check.lock cargo build -p cthux-test-bridge -p rlyehd -p cthux-holder -p cthux-hook`);
    }
  }
  const state = `/tmp/cxh-${randomBytes(4).toString("hex")}`;
  // Not below `state`, which must be empty at the start; and without the link
  // /tmp, or a shell wouldn't show it as `~`.
  const home = `/private${state}-h`;
  const token = randomBytes(16).toString("hex");
  const stubs = path.join(import.meta.dirname, "stubs");
  await mkdir(path.join(home, ".config/ghostty"), { recursive: true });
  await writeFile(path.join(home, ".zprofile"), `path=('${stubs}' $path)\n`);
  await writeFile(path.join(home, ".zshrc"), "PS1='%~ %% '\n");
  await writeFile(path.join(home, ".config/ghostty/config"), "cursor-style-blink = false\n");

  const bridge = spawn(bin("cthux-test-bridge"), {
    stdio: ["pipe", "pipe", "pipe"],
    // Nothing inherited: this may run inside the user's cthux.
    env: {
      HOME: home,
      ZDOTDIR: home,
      PATH: `${stubs}:/usr/bin:/bin:/usr/sbin:/sbin`,
      LANG: "en_US.UTF-8",
      CTHUX_HOME: state,
      CTHUX_BRIDGE_TOKEN: token,
      CTHUX_RLYEHD_BIN: bin("rlyehd"),
      CTHUX_HOLDER_BIN: bin("cthux-holder"),
      CTHUX_HOOK_BIN: bin("cthux-hook"),
      CTHUX_SHELL: "/bin/zsh",
      // Never the user's Keychain, nor Linear itself.
      CTHUX_LINEAR_KEY_FILE: path.join(home, "linear-key"),
      CTHUX_LINEAR_BIN: path.join(stubs, "linear"),
      CTHUX_END_GRACE_MS: "0",
      ...more,
    },
  });
  let errors = "";
  bridge.stderr.on("data", (d) => (errors += d));
  const exited = once(bridge, "exit");
  const log = async () => errors + (await readFile(path.join(state, "rlyehd.log"), "utf8").catch(() => ""));
  const close = async () => {
    bridge.stdin.end();
    await exited;
    await Promise.all([state, home].map((dir) => rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 20 })));
  };
  const line = await Promise.race([once(createInterface(bridge.stdout), "line").then(([l]) => l as string), exited.then(() => null)]);
  if (line === null) {
    await close();
    throw new Error(`The bridge didn't start: ${errors}`);
  }
  const { port } = JSON.parse(line) as { port: number };
  return { url: `ws://127.0.0.1:${port}/?token=${token}`, home, state, pid: bridge.pid!, log, close };
}
