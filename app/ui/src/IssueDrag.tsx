import { useCallback, useEffect, useLayoutEffect, useRef, useState, type JSX } from "react";
import type { IssueInfo, Pos } from "./protocol";
import { DRAG_THRESHOLD } from "./SessionNode";

/** From the pointer to the drag image, and from the image to the window's edge at least. */
const OFFSET = 12;
const MARGIN = 8;

/** Set on the element an issue would be dropped on. */
const OVER = "data-drop-over";
/** Set on the image while a drop would make a new session: what it says about that. */
const NEW_SESSION = "data-new-session";

/** Moves a drag image beside the pointer, inside the window. */
export function placeBeside(el: HTMLElement, at: Pos) {
  const x = Math.min(at.x + OFFSET, window.innerWidth - el.offsetWidth - MARGIN);
  const y = Math.min(at.y + OFFSET, window.innerHeight - el.offsetHeight - MARGIN);
  el.style.transform = `translate(${x}px, ${y}px)`;
}

/** What an issue is dropped on: a session, or the empty canvas at a point of the window. */
export type DropTarget = { session: string } | { canvas: Pos };

/**
 * What takes a drop under the pointer: a card, a live node or the full-size
 * section, else the empty canvas (React Flow's pane, which has the cards
 * inside). What lies over a terminal inside such an element (the brief, the
 * mini-map) carries `data-no-drop`; the canvas's own panels and buttons lie
 * outside the pane.
 */
function targetAt(e: PointerEvent): Element | null {
  const hit = document.elementFromPoint(e.clientX, e.clientY)?.closest("[data-session-drop], [data-no-drop], .react-flow__pane");
  return hit && !hit.hasAttribute("data-no-drop") ? hit : null;
}

const sessionOf = (target: Element | null) => target?.getAttribute("data-session-drop") ?? null;
/** A press on an issue, until its release. */
interface Press {
  /** It moved far enough. */
  dragging: boolean;
  /** Ends it without a drop. */
  cancel: () => void;
}

/**
 * Drags an issue from the list onto a session or the empty canvas. With pointer events, as Tauri's
 * webview may keep HTML's drag and drop for itself. The row captures the
 * pointer, so neither the terminals nor the canvas get any of it, and nothing
 * but the image and an attribute on the target changes on the way.
 *
 * `starting`: the key of the issue whose drop is being answered. The image
 * stays where it was dropped and says so, and no other drag starts.
 * `parentName`: the name of a session if a drop on it makes a child, else null.
 */
export function useIssueDrag(
  onDrop: (issue: IssueInfo, target: DropTarget) => void,
  starting: string | null,
  parentName: (session: string) => string | null,
): { press: (e: PointerEvent, issue: IssueInfo) => void; ghost: JSX.Element | null } {
  const [dragged, setDragged] = useState<IssueInfo | null>(null);
  const image = useRef<HTMLDivElement>(null);
  /** Where the pointer is, or let go of the issue. */
  const at = useRef<Pos>({ x: 0, y: 0 });
  /** What is lit. */
  const target = useRef<Element | null>(null);
  const current = useRef<Press | null>(null);
  const latest = useRef({ onDrop, starting, parentName });
  latest.current = { onDrop, starting, parentName };

  /** Moves the image to the pointer, inside the window. */
  const place = useCallback(() => {
    const el = image.current;
    if (!el) return;
    // Before it is measured: it adds a line.
    const session = sessionOf(target.current);
    const parent = session !== null ? latest.current.parentName(session) : null;
    if (parent !== null) el.setAttribute(NEW_SESSION, `New child of ${parent}`);
    // A target that is no session is the canvas.
    else if (target.current && session === null) el.setAttribute(NEW_SESSION, "New session");
    else el.removeAttribute(NEW_SESSION);
    placeBeside(el, at.current);
  }, []);
  // Every time: what a drop would make changes with the sessions, also under
  // a pointer that keeps still. Without an image, it does nothing.
  useLayoutEffect(place);

  const press = useCallback(
    (e: PointerEvent, issue: IssueInfo) => {
      // ⌃-click opens a menu, as the right button does.
      if (e.button !== 0 || e.ctrlKey || latest.current.starting !== null) return;
      (e.target as Element).closest(".issue-row")?.setPointerCapture(e.pointerId);
      const listeners = new AbortController();
      let over: Element | null = null;
      const light = (el: Element | null) => {
        if (el === over) return;
        over?.removeAttribute(OVER);
        el?.setAttribute(OVER, "");
        over = el;
        target.current = el;
      };
      const end = () => {
        listeners.abort();
        light(null);
        current.current = null;
        setDragged(null);
      };
      const my: Press = { dragging: false, cancel: end };
      current.current = my;

      // On the window: the events still come if the row goes away, say
      // because its issue was closed.
      const on = (type: "pointerdown" | "pointermove" | "pointerup" | "pointercancel" | "lostpointercapture", handle: (ev: PointerEvent) => void) =>
        window.addEventListener(type, (ev) => ev.pointerId === e.pointerId && handle(ev), { capture: true, signal: listeners.signal });
      on("pointermove", (ev) => {
        // The button isn't held any more: its release got lost.
        if ((ev.buttons & 1) === 0) return end();
        if (!my.dragging && Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) <= DRAG_THRESHOLD) return;
        at.current = { x: ev.clientX, y: ev.clientY };
        if (!my.dragging) {
          my.dragging = true;
          setDragged(issue);
        }
        light(targetAt(ev));
        place();
      });
      on("pointerup", (ev) => {
        // Only onto what was lit: cards may have moved under a still pointer.
        const now = targetAt(ev);
        const same = my.dragging && over !== null && now !== null && sessionOf(over) === sessionOf(now);
        end();
        if (!same) return;
        const session = sessionOf(now);
        latest.current.onDrop(issue, session !== null ? { session } : { canvas: { x: ev.clientX, y: ev.clientY } });
      });
      // Another press: the release of this one got lost.
      on("pointerdown", end);
      on("pointercancel", end);
      // The row went away. (After a release, nothing listens any more.)
      on("lostpointercapture", end);
      // The window's own: an element's doesn't bubble up here.
      window.addEventListener("blur", end, { signal: listeners.signal });
    },
    [place],
  );

  // Esc cancels a drag and goes no further. Nor do the repeats and the
  // release of that press, which come after the drag: a held Esc would
  // interrupt Claude.
  useEffect(() => {
    /** The last press of Esc was for a drag. */
    let taken = false;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const dragging = current.current?.dragging ?? false;
      if (e.type === "keydown" && (dragging || !e.repeat)) taken = dragging;
      if (!taken) return;
      e.preventDefault();
      e.stopPropagation();
      if (dragging) current.current?.cancel();
    };
    window.addEventListener("keydown", onKey, { capture: true });
    window.addEventListener("keyup", onKey, { capture: true });
    return () => {
      window.removeEventListener("keydown", onKey, { capture: true });
      window.removeEventListener("keyup", onKey, { capture: true });
      current.current?.cancel();
    };
  }, []);

  const ghost = dragged ? (
    <div className="drag-image" ref={image}>
      <span className="issue-num">{dragged.key}</span> {dragged.title}
    </div>
  ) : starting !== null ? (
    <div className="drag-image" ref={image} role="status">
      Starting {starting}…
    </div>
  ) : null;
  return { press, ghost };
}
