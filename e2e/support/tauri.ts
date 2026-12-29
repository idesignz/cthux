// What the page gets instead of Tauri: its calls go to the bridge, and what
// only macOS can do goes to `Outside`.

/** Answered by the test, over functions Playwright puts into the page. */
export interface Outside {
  __record(what: "links" | "copied" | "notices" | "blocked", value: unknown): void;
  __pick(): string | null;
  __clipboard(): Clipboard;
}

/** What is on the clipboard, which is never the one of this Mac. */
export interface Clipboard {
  text?: string;
  /** A picture, as after a screenshot. */
  image?: boolean;
}

/** Runs in the page before anything else, so it can use nothing from here. */
export function standIn(url: string) {
  type Callback = (message: unknown) => void;
  const outside = window as unknown as { [K in keyof Outside]: (...args: Parameters<Outside[K]>) => Promise<ReturnType<Outside[K]>> };
  const callbacks = new Map<number, Callback>();
  const calls = new Map<number, { resolve: Callback; reject: Callback }>();
  let last = 0;

  document.addEventListener("securitypolicyviolation", (e) => void outside.__record("blocked", `${e.effectiveDirective} ${e.blockedURI}`));

  const ws = new WebSocket(url);
  ws.binaryType = "arraybuffer";
  const open = new Promise((resolve) => ws.addEventListener("open", resolve));
  ws.addEventListener("message", ({ data }) => {
    if (data instanceof ArrayBuffer) {
      const head = new DataView(data);
      callbacks.get(head.getUint32(0, true))?.({ index: head.getUint32(4, true), message: data.slice(8) });
      return;
    }
    const m = JSON.parse(data);
    if ("channel" in m) return callbacks.get(m.channel)?.({ index: m.index, message: m.message });
    const call = calls.get(m.id);
    calls.delete(m.id);
    if ("error" in m) call?.reject(m.error);
    else call?.resolve(m.ok);
  });

  const invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === "open_link") return outside.__record("links", args.url);
    if (cmd === "open_apple_intelligence") return outside.__record("links", "Apple Intelligence");
    if (cmd === "clipboard_write") return outside.__record("copied", args.text);
    if (cmd === "plugin:dialog|open") return outside.__pick();
    const id = ++last;
    const answer = new Promise((resolve, reject) => calls.set(id, { resolve, reject }));
    // Before the wait, as the arguments may change after the call.
    const text = JSON.stringify({ id, cmd, args });
    if (ws.readyState !== WebSocket.OPEN) await open;
    ws.send(text);
    return answer;
  };

  Object.assign(window, {
    __TAURI_INTERNALS__: {
      invoke,
      transformCallback(callback: Callback, once = false) {
        const id = ++last;
        callbacks.set(id, (m) => {
          if (once) callbacks.delete(id);
          callback(m);
        });
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
    },
    // As Tauri's own script does.
    Notification: class {
      static permission = "granted";
      static async requestPermission(): Promise<string> {
        return "granted";
      }
      constructor(title: string, options?: { body?: string }) {
        void outside.__record("notices", { title, body: options?.body });
      }
    },
  });

  // ghostty-web copies what is selected by itself.
  Object.defineProperty(navigator, "clipboard", { value: { writeText: (text: string) => outside.__record("copied", text) } });

  // ⌘V is the app menu's Paste, unless the page takes the key. The browser's own would read this Mac's clipboard.
  window.addEventListener(
    "keydown",
    (e) => {
      if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "v") return;
      let taken = false;
      e.preventDefault();
      Object.defineProperties(e, { defaultPrevented: { get: () => taken }, preventDefault: { value: () => (taken = true) } });
      setTimeout(async () => {
        if (taken) return;
        const { text, image } = await outside.__clipboard();
        const clipboardData = new DataTransfer();
        if (text !== undefined) clipboardData.setData("text/plain", text);
        if (image) clipboardData.items.add(new File([new Uint8Array(1)], "image.png", { type: "image/png" }));
        const paste = new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true });
        if ((document.activeElement ?? document.body).dispatchEvent(paste) && text !== undefined) document.execCommand("insertText", false, text);
      });
    },
    { capture: true },
  );
}
