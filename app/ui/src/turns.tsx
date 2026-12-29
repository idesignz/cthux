import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

/** How long a turn waits for a frame. A hidden or covered window draws none, and its terminals open all the same. */
const NO_FRAME_MS = 250;

interface Waiting {
  first: boolean;
  go: () => void;
}
const waiting = new Set<Waiting>();
/** Set while the next turn is on its way; calls it off. */
let callOff: (() => void) | null = null;

function nextTurn() {
  callOff = null;
  const next = [...waiting].find((w) => w.first) ?? [...waiting][0];
  if (!next) return;
  waiting.delete(next);
  next.go();
  const run = () => {
    callOff?.();
    nextTurn();
  };
  const frame = requestAnimationFrame(run);
  const timer = setTimeout(run, NO_FRAME_MS);
  callOff = () => {
    cancelAnimationFrame(frame);
    clearTimeout(timer);
  };
}

function join(w: Waiting) {
  waiting.add(w);
  if (callOff) return;
  // Once all that come with this one have joined, so that `first` counts among them.
  let off = false;
  callOff = () => (off = true);
  queueMicrotask(() => off || nextTurn());
}

function leave(w: Waiting) {
  waiting.delete(w);
  if (waiting.size > 0) return;
  callOff?.();
  callOff = null;
}

/**
 * Shows `children` when it is their turn: one per frame, the first at once.
 * A terminal takes tens of milliseconds to mount and draw its history, so
 * many in one go would freeze the window. `first`: before the others that wait.
 */
export function InTurn({ first, children }: { first: boolean; children: ReactNode }): ReactNode {
  const [go, setGo] = useState(false);
  const me = useRef<Waiting>({ first, go: () => setGo(true) }).current;
  useLayoutEffect(() => {
    me.first = first;
  }, [me, first]);
  useLayoutEffect(() => {
    join(me);
    return () => leave(me);
  }, [me]);
  return go ? children : null;
}
