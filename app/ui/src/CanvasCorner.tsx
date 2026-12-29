import { useState, type ReactNode } from "react";

/** localStorage: "hidden" while the legend is hidden. */
export const LEGEND_KEY = "cthux.legend";

const Tapered = () => (
  <svg className="legend-line" width={26} height={6} aria-hidden="true">
    <path className="tendril" d="M0,0.5 L26,2.5 L26,3.5 L0,5.5Z" />
  </svg>
);

const Dashed = () => (
  <svg className="legend-line dashed" width={26} height={2} aria-hidden="true">
    <line x1={0} y1={1} x2={26} y2={1} />
  </svg>
);

/** The canvas's bottom-left corner: what its lines mean, and the buttons for all of its cards. */
export function CanvasCorner({
  tidy,
  anyOpen,
  onArrange,
  onToggleAll,
  onFit,
  onGrid,
}: {
  tidy: boolean;
  /** At least one terminal on the canvas is open. */
  anyOpen: boolean;
  onArrange: () => void;
  onToggleAll: () => void;
  onFit: () => void;
  onGrid: () => void;
}): ReactNode {
  const [legend, setLegend] = useState(() => localStorage.getItem(LEGEND_KEY) !== "hidden");
  const show = (on: boolean) => {
    if (on) localStorage.removeItem(LEGEND_KEY);
    else localStorage.setItem(LEGEND_KEY, "hidden");
    setLegend(on);
  };
  return (
    // Clicks here must not take the focus from a terminal.
    <div className="canvas-corner" onMouseDown={(e) => e.preventDefault()}>
      {legend ? (
        <div className="legend">
          <div className="legend-row">
            <Tapered />
            <span>parent and child</span>
          </div>
          <div className="legend-row">
            <Dashed />
            <span>messages, fades after a minute</span>
            <button type="button" className="link" onClick={() => show(false)}>
              hide
            </button>
          </div>
        </div>
      ) : (
        <button type="button" className="link" onClick={() => show(true)}>
          legend
        </button>
      )}
      <div className="corner-buttons">
        <button
          type="button"
          className="corner-button"
          aria-pressed={tidy}
          title={tidy ? "Keeps the tree in rows until you drag a card." : undefined}
          onClick={onArrange}
        >
          {tidy ? "Arranged" : "Arrange"}
        </button>
        <button
          type="button"
          className="corner-button"
          title={anyOpen ? "Close every terminal on this canvas" : "Open every session's terminal on this canvas"}
          onClick={onToggleAll}
        >
          {anyOpen ? "Close all" : "Open all"}
        </button>
        <button type="button" className="corner-button" title="Show every session on this canvas (⌘0)" onClick={onFit}>
          Fit to view
        </button>
        <button type="button" className="corner-button" title="Show every terminal of this workspace side by side" onClick={onGrid}>
          Grid
        </button>
      </div>
    </div>
  );
}
