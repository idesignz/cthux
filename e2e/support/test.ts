import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import path from "node:path";
import { test as base, expect, type Locator, type Page } from "@playwright/test";
import { browserName } from "./browser.ts";
import { repo, startService, type Service } from "./service.ts";
import { standIn, type Clipboard, type Outside } from "./tauri.ts";

export { expect };

// The test answers for it, nothing listens there. A secure origin, or Chromium keeps the page from the bridge.
const APP = "http://localhost:14141";
const DIST = path.join(repo, "app/dist");
const TYPES: Record<string, string> = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".woff2": "font/woff2", ".svg": "image/svg+xml", ".png": "image/png", ".wasm": "application/wasm" };

interface Recorded {
  links: string[];
  copied: string[];
  notices: { title: string; body?: string }[];
  /** What the app's security policy kept the page from. */
  blocked: string[];
}

/** cthux as one test sees it, with a service of its own. */
export class Cthux {
  private readonly did: Recorded = { links: [], copied: [], notices: [], blocked: [] };
  private picked: string | null = null;
  /** What ⌘V pastes: set by the test, or by what cthux copied. */
  clipboard: Clipboard = {};
  readonly page: Page;
  private readonly service: Service;

  constructor(page: Page, service: Service) {
    this.page = page;
    this.service = service;
  }

  /** HOME: what is shown as `~`. */
  get home() {
    return this.service.home;
  }
  /** CTHUX_HOME. */
  get state() {
    return this.service.state;
  }

  /** `shows`: what the page has once it is ready. */
  async open(shows = ".ws") {
    const outside: Outside = {
      __record: (what, value) => {
        (this.did[what] as unknown[]).push(value);
        if (what === "copied") this.clipboard = { text: value as string };
      },
      __pick: () => this.picked,
      __clipboard: () => this.clipboard,
    };
    for (const [name, answer] of Object.entries(outside)) await this.page.exposeFunction(name, answer);
    await this.page.addInitScript(standIn, this.service.url);
    // Chromium asks before a page may talk to this Mac, as the page does to the bridge.
    if (browserName === "chromium") await this.page.context().grantPermissions(["local-network-access"]);
    const headers = await policy(this.service.url);
    await this.page.route(`${APP}/**`, async (route) => {
      const name = new URL(route.request().url()).pathname;
      const file = path.join(DIST, name === "/" ? "index.html" : name);
      const body = await readFile(file).catch(() => null);
      if (body) await route.fulfill({ body, headers, contentType: TYPES[path.extname(file)] ?? "application/octet-stream" });
      else await route.fulfill({ status: 404 });
    });
    await readFile(path.join(DIST, "index.html")).catch(() => {
      throw new Error(`${DIST} is missing. Build it with: npm --prefix app run build`);
    });
    await this.reload(shows);
  }

  /** As if the window was opened again. The service keeps running. */
  async reload(shows = ".ws") {
    await this.page.goto(APP);
    await expect(this.page.locator(shows).first()).toBeVisible();
  }

  /** Makes `~/name`. */
  async folder(name: string) {
    const dir = path.join(this.home, name);
    await mkdir(dir, { recursive: true });
    return dir;
  }

  /** What a file in the home folder says; "" if there is none. */
  read(name: string) {
    return readFile(path.join(this.home, name), "utf8").catch(() => "");
  }

  /** A session in the left menu; `state`: the word it shows, such as "idle". */
  row(name: string, state?: string): Locator {
    return this.page.getByRole("navigation", { name: "Workspaces and sessions" }).getByRole("button", { name: state ? `${name} ${state}` : new RegExp(`^${name} `), exact: true });
  }

  /** A session on the canvas, as a card or a terminal. */
  card(name: string): Locator {
    return this.page.locator(".react-flow__node").filter({ has: this.page.getByText(name, { exact: true }) });
  }

  workspace(name: string): Locator {
    return this.page.getByRole("navigation", { name: "Workspaces and sessions" }).locator(".ws").filter({ hasText: name });
  }

  /** To set the scene only, never for the step that a claim describes. */
  invoke<T>(cmd: string, args: object = {}): Promise<T> {
    return this.page.evaluate(([cmd, args]) => (window as any).__TAURI_INTERNALS__.invoke(cmd, args), [cmd, args] as const);
  }

  /** Types once a terminal has the keyboard. */
  async typeInTerminal(text: string) {
    await expect(this.page.locator(".term-host :focus")).toBeAttached();
    await this.page.keyboard.type(text);
  }

  /** What cthux asked macOS for. */
  recorded(): Readonly<Recorded> {
    return this.did;
  }

  /** What the folder picker returns from now on; null: cancelled. */
  pickNext(folder: string | null) {
    this.picked = folder;
  }

  /** Whether cthux is the app in front. */
  async focused(on: boolean) {
    await this.page.evaluate((on) => {
      document.hasFocus = () => on;
      window.dispatchEvent(new Event(on ? "focus" : "blur"));
    }, on);
  }
}

/** The part that the stub `claude` of one session plays (stubs/claude). */
export class ClaudePlayer {
  private n = 0;
  /** The step of the last dialog. */
  private asked = 0;
  private readonly dir: string;

  constructor(state: string, name: string) {
    this.dir = path.join(state, "play", name);
  }

  /** A line in its terminal. */
  says = (text: string) => this.play("say", `${text}\n`);
  works = (prompt: string) => this.hook({ hook_event_name: "UserPromptSubmit", prompt });
  goesTo = (folder: string) => this.hook({ hook_event_name: "CwdChanged", new_cwd: folder });
  /** A dialog with choices. */
  asks = (question: string, choices: string[]) =>
    this.dialog("AskUserQuestion", { questions: [{ question, header: "Question", multiSelect: false, options: choices.map((label) => ({ label, description: "" })) }] });
  /** A dialog for a permission. `more`: what else its report says. */
  wants = (tool: string, input: object, more: object = {}) => this.dialog(tool, input, more);
  /** What cthux decided on the last dialog; null: nothing, its own dialog in the terminal counts. */
  async decided(): Promise<Record<string, unknown> | null> {
    const file = path.join(this.dir, `${this.asked}.out`);
    let text: string | null = null;
    await expect.poll(async () => (text = await readFile(file, "utf8").catch(() => null)), { message: "the hook to end", timeout: 10_000 }).not.toBeNull();
    return text ? JSON.parse(text).hookSpecificOutput.decision : null;
  }
  /** Claude ends, with an error unless `code` is 0. */
  exits = (code = 0) => this.play("exit", String(code));
  /** Its turn is over. `agents`: how many work on in the background. */
  stops = (answer: string, agents = 0) =>
    this.hook({ hook_event_name: "Stop", last_assistant_message: answer, background_tasks: Array.from({ length: agents }, (_, i) => ({ id: `a${i + 1}`, type: "agent" })) });
  runs = (command: string, stdout: string) => this.hook({ hook_event_name: "PostToolUse", tool_name: "Bash", tool_input: { command }, tool_response: { stdout } });
  /** Its half of a message to another session; the other one `receives` it. */
  sends = (to: string, message: string, summary?: string) =>
    this.hook({ hook_event_name: "PostToolUse", tool_name: "SendMessage", tool_input: { to, message, summary }, tool_response: { success: true } });
  receives = (from: string, message: string) =>
    this.works(`<cross-session-message from="example" from-name="${from}">\n${message}\n</cross-session-message>`);

  /** From now on it plays nothing more, and notes the keys it gets in `~/claude-keys`. */
  notesKeys = () => this.play("keys", "");

  private hook(payload: object) {
    return this.play("hook", JSON.stringify(payload));
  }

  private async dialog(tool: string, input: object, more: object = {}) {
    await this.play("dialog", JSON.stringify({ hook_event_name: "PermissionRequest", tool_name: tool, tool_input: input, ...more }));
    this.asked = this.n;
  }

  private async play(kind: "say" | "hook" | "dialog" | "keys" | "exit", content: string) {
    const step = path.join(this.dir, String(++this.n));
    await mkdir(this.dir, { recursive: true });
    await writeFile(`${step}.new`, content);
    await rename(`${step}.new`, `${step}.${kind}`);
    await expect.poll(() => readFile(`${step}.done`).then(() => true, () => false), { message: `Claude to play step ${this.n}`, timeout: 10_000 }).toBe(true);
  }
}

interface Fixtures {
  /** More variables for the service: `test.use({ env })`. */
  env: Record<string, string>;
  service: Service;
  cthux: Cthux;
  /** The Claude in the session of that name. */
  claude: (name: string) => ClaudePlayer;
}

/** The app's security policy, as Tauri sends it. The stand-in for Tauri also talks to the bridge. */
async function policy(bridge: string): Promise<Record<string, string>> {
  const conf = JSON.parse(await readFile(path.join(import.meta.dirname, "../../app/src-tauri/tauri.conf.json"), "utf8"));
  const csp = conf.app.security.csp as Record<string, string> | null;
  if (!csp) return {};
  const all = { ...csp, "connect-src": `${csp["connect-src"]} ${new URL(bridge).origin}` };
  return { "content-security-policy": Object.entries(all).map(([name, sources]) => `${name} ${sources}`).join("; ") };
}

export const test = base.extend<Fixtures>({
  env: [{}, { option: true }],
  service: async ({ env }, use, info) => {
    const service = await startService(env);
    await use(service);
    if (info.status !== info.expectedStatus) await info.attach("rlyehd.log", { body: await service.log(), contentType: "text/plain" });
    await service.close();
  },
  cthux: async ({ page, service }, use) => {
    const cthux = new Cthux(page, service);
    await cthux.open();
    await use(cthux);
    // A test that wants something blocked empties it.
    expect(cthux.recorded().blocked, "what the app's security policy blocked").toEqual([]);
  },
  claude: async ({ service }, use) => {
    const players = new Map<string, ClaudePlayer>();
    await use((name) => {
      const player = players.get(name) ?? new ClaudePlayer(service.state, name);
      players.set(name, player);
      return player;
    });
  },
});
