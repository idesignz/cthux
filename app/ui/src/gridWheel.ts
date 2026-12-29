import { PAUSE_MS } from "./canvasWheel";

const LINE_PX = 16;

/**
 * The grid scrolls, unless the pointer is over the terminal in use (`nowheel`):
 * the rule of the canvas (`routeWheel`). A terminal engine scrolls by itself,
 * partly in the browser, so an event it isn't to have is stopped and undone,
 * and the grid moved by hand. Returns how to stop.
 */
export function routeGridWheel(scroller: HTMLElement): () => void {
  /** When the grid last scrolled. */
  let last = -Infinity;
  const onWheel = (e: WheelEvent) => {
    if (!(e.target instanceof Element)) return;
    if (e.target.closest(".nowheel") && e.timeStamp - last >= PAUSE_MS) return;
    last = e.timeStamp;
    if (!e.target.closest(".live-body, .asked-bar")) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.ctrlKey) return;
    const unit = e.deltaMode === WheelEvent.DOM_DELTA_LINE ? LINE_PX : e.deltaMode === WheelEvent.DOM_DELTA_PAGE ? scroller.clientHeight : 1;
    scroller.scrollTop += e.deltaY * unit;
  };
  scroller.addEventListener("wheel", onWheel, { capture: true, passive: false });
  return () => scroller.removeEventListener("wheel", onWheel, { capture: true });
}
