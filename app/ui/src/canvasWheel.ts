// Who gets a scroll or a pinch on the canvas: the focused terminal while the
// pointer is over it, else the canvas.

/** A scroll goes on until it pauses this long (ms), as React Flow counts it. */
export const PAUSE_MS = 150;

/**
 * Decides before anyone below `wrap` sees the event. A terminal engine stops
 * the wheel events it gets, so one over a terminal that belongs to the canvas
 * is kept from it and given to React Flow's pane instead. The focused
 * terminal is the one marked `nowheel`, which React Flow leaves alone.
 * Returns how to stop.
 */
export function routeWheel(wrap: HTMLElement): () => void {
  /** When the canvas last scrolled. */
  let last = -Infinity;
  let forwarding = false;
  const onWheel = (e: WheelEvent) => {
    if (forwarding || !(e.target instanceof Element)) return;
    // A panel beside the canvas scrolls by itself.
    const pane = e.target.closest(".react-flow")?.querySelector(".react-flow__pane");
    if (!pane) return;
    // A scroll the canvas began stays its own, also when the focused
    // terminal comes under the pointer.
    if (e.target.closest(".nowheel") && e.timeStamp - last >= PAUSE_MS) return;
    last = e.timeStamp;
    if (!e.target.closest(".live-body, .asked-bar")) return;
    e.preventDefault();
    e.stopPropagation();
    forwarding = true;
    try {
      pane.dispatchEvent(new WheelEvent(e.type, e));
    } finally {
      forwarding = false;
    }
  };
  wrap.addEventListener("wheel", onWheel, { capture: true, passive: false });
  return () => wrap.removeEventListener("wheel", onWheel, { capture: true });
}
