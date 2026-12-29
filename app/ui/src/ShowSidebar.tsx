import type { Ref } from "react";
import { SidebarIcon } from "./SidebarIcon";

/** Brings the hidden sidebar back, and says meanwhile how many sessions need you, in all workspaces. */
export function ShowSidebar({ needsYou, onShow, ref }: { needsYou: number; onShow: () => void; ref: Ref<HTMLButtonElement> }) {
  return (
    <button
      ref={ref}
      type="button"
      className="sidebar-toggle show-sidebar"
      aria-label={needsYou > 0 ? `Show sidebar, ${needsYou} need you` : "Show sidebar"}
      title={`Show the sidebar (⌘B)${needsYou > 0 ? `\n${needsYou} need you` : ""}`}
      // The press moves no focus: a terminal in use keeps the keyboard.
      onMouseDown={(e) => e.preventDefault()}
      onClick={onShow}
    >
      <SidebarIcon />
      {needsYou > 0 && <span className="ws-badge">{needsYou}</span>}
    </button>
  );
}
