import { useContext, type ReactNode } from "react";
import { PanelContext } from "./panel";
import { byKey, keepFocus, pressOnce } from "./WaitingParts";

/** What says that a session needs you: a click opens the panel where you answer it. `skip`: Tab passes over it, as another one stands beside it. */
export function NeedsYouMark({ session, className, skip, children }: { session: string; className?: string; skip?: boolean; children: ReactNode }) {
  const { answer } = useContext(PanelContext);
  return (
    <button
      type="button"
      className={["needs-you needs-you-mark", className].filter(Boolean).join(" ")}
      title="Answer"
      tabIndex={skip ? -1 : undefined}
      onMouseDown={keepFocus}
      onKeyDown={pressOnce}
      onClick={(e) => {
        // On a card, the click would be the card's, too.
        e.stopPropagation();
        answer(session, byKey(e));
      }}
    >
      {children}
    </button>
  );
}
