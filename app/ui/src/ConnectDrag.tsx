import { useCallback, useEffect, useRef, type JSX } from "react";
import { connection } from "./connect";
import { placeBeside } from "./IssueDrag";
import type { SessionInfo } from "./protocol";

/** Set on the card or terminal under the pointer: a drop connects it, or can't. */
const OVER = "data-drop-over";
const BLOCKED = "data-drop-blocked";

/** The session whose card or terminal this is in. */
export const sessionAt = (target: EventTarget | null): string | null =>
  target instanceof Element ? (target.closest("[data-session-drop]")?.getAttribute("data-session-drop") ?? null) : null;

/**
 * Marks what a connection dragged out of session `from` is over, and says
 * beside the pointer what a drop would do. Between `start` and `end` only
 * attributes and the label's text change: no card renders.
 */
export function useConnectDrag(sessions: SessionInfo[]): { start: (from: string) => void; end: () => void; label: JSX.Element } {
  const image = useRef<HTMLDivElement>(null);
  const latest = useRef(sessions);
  latest.current = sessions;
  const stop = useRef<(() => void) | null>(null);

  const end = useCallback(() => {
    stop.current?.();
    stop.current = null;
  }, []);
  useEffect(() => end, [end]);

  const start = useCallback(
    (from: string) => {
      end();
      const listeners = new AbortController();
      let over: Element | null = null;
      const clear = () => {
        over?.removeAttribute(OVER);
        over?.removeAttribute(BLOCKED);
        over = null;
      };
      const onMove = (e: PointerEvent) => {
        clear();
        const to = sessionAt(e.target);
        const would = to === null ? null : connection(latest.current, from, to);
        const el = image.current;
        if (el) el.hidden = would === null;
        if (!would) return;
        over = (e.target as Element).closest("[data-session-drop]");
        over?.setAttribute(would.ok ? OVER : BLOCKED, "");
        if (!el) return;
        el.textContent = would.label;
        el.classList.toggle("blocked", !would.ok);
        placeBeside(el, { x: e.clientX, y: e.clientY });
      };
      window.addEventListener("pointermove", onMove, { capture: true, signal: listeners.signal });
      stop.current = () => {
        listeners.abort();
        clear();
        if (image.current) image.current.hidden = true;
      };
    },
    [end],
  );

  return { start, end, label: <div className="connect-label" ref={image} hidden /> };
}
