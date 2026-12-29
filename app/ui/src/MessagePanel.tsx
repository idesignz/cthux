import { useEffect, useRef } from "react";
import { hhmm, type HistoryTarget } from "./messages";
import type { MessageInfo } from "./protocol";

/** How much of the canvas's right side the panel covers. */
export const PANEL_WIDTH = 380;

/** The names in a title come from the messages (so ended sessions still read right), else the live sessions. */
function title(t: HistoryTarget, names: (id: string) => string): string {
  if (t.kind === "node") return `${names(t.id)} · messages`;
  return `${names(t.a)} ⇄ ${names(t.b)}`;
}

interface Props {
  target: HistoryTarget;
  items: MessageInfo[];
  names: (id: string) => string;
  /** For a parent and its child: takes them apart. `hint`: what that means. */
  disconnect: { hint: string; run: () => void } | null;
  onClose: () => void;
}

/** A message list, oldest first, at the right of the canvas. */
export function MessagePanel({ target, items, names, disconnect, onClose }: Props) {
  const list = useRef<HTMLDivElement>(null);
  const last = items[items.length - 1]?.id;
  useEffect(() => {
    const el = list.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [last, target]);
  return (
    <aside className="msg-panel" style={{ width: PANEL_WIDTH }} aria-label="Messages">
      <header className="msg-panel-head">
        <span className="msg-panel-title">{title(target, names)}</span>
        {disconnect && (
          <button type="button" className="msg-panel-close" title={disconnect.hint} onClick={disconnect.run}>
            Disconnect
          </button>
        )}
        <button type="button" className="msg-panel-close" onClick={onClose}>
          close
        </button>
      </header>
      <div className="msg-list" ref={list}>
        {items.length === 0 && <p className="msg-empty">No messages yet.</p>}
        {items.map((m) => (
          <article key={m.id} className="msg-item">
            <div className="msg-meta">
              {m.from_name} → {m.to_name} · {hhmm(m.at)}
              {m.read && " · read"}
            </div>
            <div className="msg-text">{m.text}</div>
          </article>
        ))}
      </div>
    </aside>
  );
}
