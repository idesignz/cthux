import { useContext, type ReactNode } from "react";
import { GlanceContext, type Look } from "./glance";
import type { SessionState } from "./protocol";

const LID = "M1 6Q9 -3 17 6Q9 15 1 6Z";

/** Open, open with a slit, shut, and an empty outline: told apart without their colors (styles.css). */
const SHAPES: Record<Exclude<SessionState, "working">, ReactNode> = {
  needs_you: (
    <>
      <path className="lid" d={LID} />
      <ellipse className="pupil" cx={9} cy={6} rx={1.3} ry={4} />
    </>
  ),
  idle: <path className="shut" d="M1.5 5Q9 11.5 16.5 5" />,
  unknown: <path className="outline" d={LID} />,
};

const working = (look: Look | undefined) => (
  <>
    <path className="lid" d={LID} />
    <circle className="pupil" cx={9} cy={6} r={2.4} style={look && { transform: `translate(${look[0]}px, ${look[1]}px)` }} />
  </>
);

/** The eye of session `id` on the canvas: it glances at the session it exchanges a message with. */
export function CanvasEye({ id, state }: { id: string; state: SessionState }): ReactNode {
  return <StatusEye state={state} look={useContext(GlanceContext)[id]} />;
}

/** A session's state as an eye. `look`: where its pupil is turned to, if it works: one that needs you looks at you. With `label` it is an image with that name; without, hidden from screen readers (the words stand beside it). */
export function StatusEye({ state, label, look }: { state: SessionState; label?: string; look?: Look }): ReactNode {
  const named = label === undefined ? { "aria-hidden": true } : { role: "img", "aria-label": label };
  return (
    <svg className={`eye ${state}`} width={18} height={12} viewBox="0 0 18 12" {...named}>
      {state === "working" ? working(look) : SHAPES[state]}
    </svg>
  );
}
