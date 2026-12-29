import { useEffect, useId, useRef, useState } from "react";
import { connectLinear, disconnectLinear, getLinear, isCreateError } from "./bridge";
import type { LinearStatus } from "./protocol";

/** Why there is no connection; "" if there is just no key. */
const WHY: Record<Exclude<LinearStatus["state"], "connected">, string> = {
  not_connected: "",
  key_refused: "Linear doesn't accept this key.",
  key_denied: "macOS didn't give cthux the Linear key.",
  failed: "Linear didn't answer. Try again in a moment.",
};

/** The key that cthux reads issues from Linear with. `onChanged`: there is another one, or none any more. */
export function LinearSetting({ onChanged }: { onChanged: () => void }) {
  const id = useId();
  /** With the key that is kept; null: not known yet. */
  const [status, setStatus] = useState<LinearStatus | null>(null);
  const [key, setKey] = useState("");
  /** What is under way. */
  const [busy, setBusy] = useState<string | null>(null);
  /** How the last try went; null: none since. */
  const [said, setSaid] = useState<string | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    getLinear().then(
      (s) => alive.current && setStatus((now) => now ?? s),
      () => alive.current && setStatus((now) => now ?? { state: "failed" }),
    );
    return () => void (alive.current = false);
  }, []);

  const controls = useRef<HTMLDivElement>(null);
  /** The focus was on a control that goes: without another one, the dialog would hear no keys. */
  const refocus = useRef(false);
  useEffect(() => {
    if (refocus.current) controls.current?.querySelector<HTMLElement>("input, button")?.focus();
    refocus.current = false;
  }, [status]);

  const run = async (says: string, what: () => Promise<void>) => {
    if (busy) return;
    refocus.current = controls.current?.contains(document.activeElement) ?? false;
    setBusy(says);
    setSaid(null);
    try {
      await what();
    } catch (e) {
      if (alive.current) setSaid(isCreateError(e) ? e.message : String(e));
    } finally {
      if (alive.current) setBusy(null);
    }
  };
  const connect = () =>
    key.trim() &&
    run("Connecting…", async () => {
      const s = await connectLinear(key);
      if (s.state === "connected") onChanged();
      if (!alive.current) return;
      if (s.state !== "connected") return setSaid(WHY[s.state]);
      setStatus(s);
      setKey("");
    });
  const disconnect = () =>
    run("Disconnecting…", async () => {
      await disconnectLinear();
      onChanged();
      if (alive.current) setStatus({ state: "not_connected" });
    });

  const connected = status?.state === "connected";
  const line = busy ?? (said ?? (status === null || status.state === "connected" ? "" : WHY[status.state]));
  return (
    <div className="setting">
      <label htmlFor={id}>Linear</label>
      <div className="linear-key" ref={controls}>
        {status !== null && !connected && (
          <>
            <input
              id={id}
              type="password"
              aria-label="Linear API key"
              placeholder="API key"
              autoComplete="off"
              spellCheck={false}
              value={key}
              onChange={(e) => setKey(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void connect();
              }}
            />
            <button type="button" className="setting-button" disabled={busy !== null || !key.trim()} onClick={() => void connect()}>
              Connect
            </button>
          </>
        )}
        {status !== null && status.state !== "not_connected" && (
          <button type="button" className="setting-button" disabled={busy !== null} onClick={() => void disconnect()}>
            Disconnect
          </button>
        )}
      </div>
      {connected && !line && (
        <p className="hint">
          Connected as {status.name}, {status.organisation}.
        </p>
      )}
      {line && (
        <p className="hint" role="status">
          {line}
        </p>
      )}
      {!connected && (
        <p className="hint">
          Create a key in Linear under Settings &gt; Account &gt; Security &amp; access. The permission "Read" is enough. cthux keeps it in your Mac's keychain.
        </p>
      )}
    </div>
  );
}
