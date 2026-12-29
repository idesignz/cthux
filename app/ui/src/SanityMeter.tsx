import { useEffect, useState } from "react";
import { sanity } from "./sanity";
import type { WaitingRow } from "./waiting";

const TICK_MS = 30_000;

interface Props {
  rows: WaitingRow[];
  /** When the user went from one session's terminal to another's. */
  switches: number[];
}

/** How much is on the user right now. It only shows. */
export function SanityMeter({ rows, switches }: Props) {
  // Renders again, for the times.
  const [, setTicks] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setTicks((n) => n + 1), TICK_MS);
    return () => clearInterval(timer);
  }, []);
  const { points, word, reasons } = sanity(rows, switches, Date.now());
  return (
    <div
      className={`sanity ${word}`}
      role="meter"
      aria-label="Sanity"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={points}
      aria-valuetext={`${word}, ${points} of 100`}
      title={`Sanity: ${points} of 100. Answer what waits and stay with one session, and it comes back.`}
    >
      <div className="sanity-line">
        <span className="section-label">Sanity</span>
        <span className="sanity-bar">
          <span style={{ width: `${points}%` }} />
        </span>
        <span className="sanity-word">{word}</span>
      </div>
      {reasons.length > 0 && <div className="sanity-why">{reasons.join(" · ")}</div>}
    </div>
  );
}
