// What a session is about, beside its name: the user's words, or what its brief says.
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { isCreateError, setTitle } from "./bridge";
import type { Briefs } from "./briefs";
import { isComposingKey } from "./keymap";
import type { BriefInfo, SessionInfo } from "./protocol";
import { dropRepeats, keepFocus } from "./WaitingParts";

const MAX_TITLE = 80;

/** Where a title is edited: a session can stand in the left menu and on the canvas at once. */
export type TitlePlace = "list" | "canvas" | "grid" | "full";
interface Spot {
  id: string;
  place: TitlePlace;
}

/** What cthux knows by itself; null: nothing yet. */
export const autoTitle = (b: BriefInfo | null | undefined): string | null => b?.name ?? b?.issue?.title ?? null;

/** Null: there is none, or it would only repeat the name. */
export function titleOf(s: SessionInfo, b: BriefInfo | null | undefined): string | null {
  const title = s.title ?? autoTitle(b);
  return title === s.name ? null : title;
}

interface Titles {
  of: (s: SessionInfo) => string | null;
  editing: Spot | null;
  save: (s: SessionInfo, text: string) => void;
  /** The field is gone. `back`: the keyboard goes to where it was. */
  end: (back: boolean) => void;
}
export const TitlesContext = createContext<Titles>({ of: (s) => titleOf(s, null), editing: null, save: () => {}, end: () => {} });

/** Apart from the titles, as it never changes: a card that only uses this doesn't render for every brief. */
export const RenameContext = createContext<{
  edit: (id: string, place: TitlePlace) => void;
  menu: (e: MouseEvent, id: string, place: TitlePlace) => void;
}>({ edit: () => {}, menu: () => {} });

const inField = (e: MouseEvent) => e.target instanceof Element && e.target.closest("input") !== null;

/** A press for the menu moves no focus, so the keyboard can go back to where it was. */
export const keepForMenu = (e: MouseEvent) => {
  if ((e.button === 2 || e.ctrlKey) && !inField(e)) e.preventDefault();
};

/** `where`: changes when other sessions or views are shown, which ends an edit. */
export function useTitles(sessions: SessionInfo[], briefs: Briefs, where: string, onError: (what: string, why: string) => void) {
  const [editing, setEditing] = useState<Spot | null>(null);
  const [menu, setMenu] = useState<(Spot & { x: number; y: number }) | null>(null);
  /** What had the keyboard before the menu or the field. */
  const before = useRef<Element | null>(null);

  const end = useCallback((back: boolean) => {
    setMenu(null);
    setEditing(null);
    const el = before.current;
    before.current = null;
    if (back && el instanceof HTMLElement && el !== document.body && el.isConnected) el.focus();
  }, []);

  const rename = useMemo(
    () => ({
      edit: (id: string, place: TitlePlace) => {
        before.current ??= document.activeElement;
        setMenu(null);
        setEditing({ id, place });
      },
      menu: (e: MouseEvent, id: string, place: TitlePlace) => {
        // A text field has the Mac's own menu.
        if (inField(e)) return;
        e.preventDefault();
        before.current = document.activeElement;
        setEditing(null);
        setMenu({ id, place, x: e.clientX, y: e.clientY });
      },
    }),
    [],
  );

  const at = editing ?? menu;
  const gone = at !== null && !sessions.some((s) => s.id === at.id);
  useEffect(() => {
    if (gone) end(true);
  }, [gone, end]);
  const seen = useRef(where);
  useEffect(() => {
    if (seen.current === where) return;
    seen.current = where;
    before.current = null;
    setMenu(null);
    setEditing(null);
  }, [where]);

  const titles = useMemo<Titles>(
    () => ({
      of: (s) => titleOf(s, briefs.get(s.id)),
      editing,
      save: (s, text) => {
        const words = text.trim();
        const title = words === "" || words === autoTitle(briefs.get(s.id)) ? null : words;
        if (title === s.title) return;
        setTitle(s.id, title).catch((e: unknown) => onError(`Couldn't rename ${s.name}`, isCreateError(e) ? e.message : String(e)));
      },
      end,
    }),
    [briefs, editing, end, onError],
  );
  const shown = menu && !gone && <SessionMenu x={menu.x} y={menu.y} onRename={() => rename.edit(menu.id, menu.place)} onClose={() => end(true)} />;
  return { titles, rename, menu: shown };
}

/** The title of a session, or the field to change it. */
export function SessionTitle({ session: s, place }: { session: SessionInfo; place?: TitlePlace }) {
  const { of, editing } = useContext(TitlesContext);
  if (place && editing?.id === s.id && editing.place === place) return <TitleField session={s} />;
  const title = of(s);
  return title === null ? null : (
    <span className="sess-title" title={title}>
      {title}
    </span>
  );
}

/** A terminal's name on the canvas, with its title: a double-click or ✎ changes that. */
export function EditableName({ session: s }: { session: SessionInfo }) {
  const { edit } = useContext(RenameContext);
  const { editing } = useContext(TitlesContext);
  const here = editing?.id === s.id && editing.place === "canvas";
  return (
    <span
      className="named"
      // As `keepForMenu`. In the capture phase: React Flow stops the press.
      onMouseDownCapture={(e) => !inField(e) && e.preventDefault()}
      onDoubleClick={(e) => !e.metaKey && edit(s.id, "canvas")}
    >
      <span className="node-name">{s.name}</span>
      <SessionTitle session={s} place="canvas" />
      {!here && (
        <button
          type="button"
          className="title-edit nodrag"
          aria-label={`Rename ${s.name}`}
          title="Rename (or double-click the name)"
          onMouseDown={keepFocus}
          onClick={(e) => {
            e.stopPropagation();
            edit(s.id, "canvas");
          }}
        >
          ✎
        </button>
      )}
    </span>
  );
}

const stop = (e: MouseEvent) => e.stopPropagation();

export function TitleField({ session: s }: { session: SessionInfo }) {
  const { of, save, end } = useContext(TitlesContext);
  // What it is about can change meanwhile: that isn't the user's edit.
  const [first] = useState(() => of(s) ?? "");
  const [text, setText] = useState(first);
  const ref = useRef<HTMLInputElement>(null);
  /** Taking the field away can blur it: that must not save what Esc dropped. */
  const over = useRef(false);
  useLayoutEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);

  const finish = (keep: boolean, back: boolean) => {
    if (over.current) return;
    over.current = true;
    if (keep && text !== first) save(s, text);
    end(back);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (isComposingKey(e.nativeEvent)) return;
    if (e.key === "Enter" || e.key === "Escape") {
      e.preventDefault();
      // The terminal that gets the keyboard back must not get this key.
      dropRepeats(e.nativeEvent);
      finish(e.key === "Enter", true);
    }
    // The canvas moves cards with the arrow keys.
    if (!e.metaKey) e.stopPropagation();
  };
  return (
    <input
      ref={ref}
      className="title-field nodrag nopan nokey"
      aria-label={`Title of ${s.name}`}
      placeholder="What is it about?"
      maxLength={MAX_TITLE}
      spellCheck={false}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onKeyDown={onKeyDown}
      // Another window in front is no reason to end the edit.
      onBlur={() => document.activeElement !== ref.current && finish(true, false)}
      onMouseDown={stop}
      onClick={stop}
      onDoubleClick={stop}
    />
  );
}

function SessionMenu({ x, y, onRename, onClose }: { x: number; y: number; onRename: () => void; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const close = useRef(onClose);
  close.current = onClose;
  useLayoutEffect(() => {
    const el = ref.current!;
    setPos({ left: Math.max(4, Math.min(x, window.innerWidth - el.offsetWidth - 4)), top: Math.max(4, Math.min(y, window.innerHeight - el.offsetHeight - 4)) });
    el.querySelector("button")!.focus();
  }, [x, y]);
  useEffect(() => {
    const listeners = new AbortController();
    const outside = (e: Event) => {
      if (!(e.target instanceof Node && ref.current?.contains(e.target))) close.current();
    };
    for (const type of ["pointerdown", "wheel"]) window.addEventListener(type, outside, { capture: true, passive: true, signal: listeners.signal });
    window.addEventListener("resize", () => close.current(), { signal: listeners.signal });
    return () => listeners.abort();
  }, []);
  return (
    <div
      ref={ref}
      className="session-menu"
      role="menu"
      style={pos}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") dropRepeats(e.nativeEvent);
        else if (e.key === "Escape" || e.key === "Tab") {
          e.preventDefault();
          dropRepeats(e.nativeEvent);
          onClose();
        }
        if (!e.metaKey) e.stopPropagation();
      }}
    >
      <button type="button" role="menuitem" onMouseDown={keepFocus} onClick={onRename}>
        Rename…
      </button>
    </div>
  );
}
