import { useLayoutEffect, useState, type RefObject } from "react";
import { LIVE, liveSize, type Size } from "./layout";
import { TrailingDebounce } from "./stream";

/** Terminals change once `area` has been still this long: each change makes the programs in them redraw. */
const RESIZE_MS = 150;

/** The size of an open terminal, from the size of the canvas's `area`. The same object while nothing changes. */
export function useLiveSize(area: RefObject<HTMLElement | null>): Size {
  const [size, setSize] = useState<Size>(LIVE);
  useLayoutEffect(() => {
    const el = area.current!;
    let last: Size = LIVE;
    const measure = () => {
      const now = liveSize({ w: el.clientWidth, h: el.clientHeight });
      if (now.w === last.w && now.h === last.h) return;
      last = now;
      setSize(now);
    };
    // Before the first paint, so that no terminal opens at another size first.
    measure();
    const later = new TrailingDebounce(RESIZE_MS);
    const ro = new ResizeObserver(() => later.call(measure));
    ro.observe(el);
    return () => {
      ro.disconnect();
      later.cancel();
    };
  }, [area]);
  return size;
}
