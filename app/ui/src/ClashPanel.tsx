import { PANEL_WIDTH } from "./MessagePanel";
import type { Clash } from "./protocol";

interface Props {
  /** The names of the two sessions. */
  a: string;
  b: string;
  /** Null: they don't conflict any more. */
  clash: Clash | null;
  onClose: () => void;
}

/** The files in which the work of two sessions would conflict, at the right of the canvas. */
export function ClashPanel({ a, b, clash, onClose }: Props) {
  const more = clash ? clash.count - clash.files.length : 0;
  return (
    <aside className="msg-panel" style={{ width: PANEL_WIDTH }} aria-label="Conflict">
      <header className="msg-panel-head">
        <span className="msg-panel-title">
          {a} ⚡ {b}
        </span>
        <button type="button" className="msg-panel-close" onClick={onClose}>
          close
        </button>
      </header>
      <div className="msg-list">
        {clash ? (
          <>
            <p className="clash-why">If both were merged now, these files would conflict. Work that isn't committed counts, too.</p>
            <ul className="clash-files">
              {clash.files.map((f) => (
                <li key={f}>{f}</li>
              ))}
            </ul>
            {more > 0 && <p className="clash-why">and {more} more</p>}
          </>
        ) : (
          <p className="msg-empty">They don't conflict any more.</p>
        )}
      </div>
    </aside>
  );
}
