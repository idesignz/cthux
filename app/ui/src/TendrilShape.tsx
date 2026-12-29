import type { Pos, SessionState } from "./protocol";
import { ROOT_WIDTH, type Tendril } from "./tendril";

interface Props {
  /** Unique on the page, for the gradient and the mask. */
  id: string;
  shape: Tendril;
  from: Pos;
  to: Pos;
  /** What the child's eye shows. */
  state: SessionState;
  /** Whether it is growing out of the parent, or drawn back into it. */
  grow: "out" | "back" | null;
}

/** A tendril as it is seen: filled in the colour of the child's state, with its suckers. */
export function TendrilShape({ id, shape, from, to, state, grow }: Props) {
  return (
    <>
      {/* The siblings' lines overlap at the parent, so the state shows only further on. */}
      <linearGradient id={id} gradientUnits="userSpaceOnUse" x1={from.x} y1={from.y} x2={to.x} y2={to.y}>
        <stop className="tendril-root" offset="25%" />
        <stop className={`tendril-end ${state}`} offset="60%" />
      </linearGradient>
      {grow && (
        <mask id={`${id}-grow`}>
          <path className={`grow-${grow}`} d={shape.path} pathLength={1} strokeWidth={ROOT_WIDTH * 2} />
        </mask>
      )}
      <g mask={grow ? `url(#${id}-grow)` : undefined}>
        <path className="tendril" d={shape.outline} fill={`url(#${id})`} />
        {shape.suckers.map((s, i) => (
          <circle key={i} className="sucker" cx={s.x} cy={s.y} r={s.r} />
        ))}
      </g>
    </>
  );
}
