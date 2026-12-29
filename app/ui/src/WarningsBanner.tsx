import { useEffect, useState } from "react";
import type { Status } from "./sessions";

/**
 * rlyehd's warnings, each with a dismiss button. A dismissed text stays hidden
 * while it is in the list. `status`: the sidebar's status while that is
 * hidden; it stays until it is over.
 */
export function WarningsBanner({ warnings, status }: { warnings: string[]; status: Status | null }) {
  const [dismissed, setDismissed] = useState<string[]>([]);
  // A warning that left the list shows again if it comes back.
  useEffect(() => {
    setDismissed((d) => (d.every((w) => warnings.includes(w)) ? d : d.filter((w) => warnings.includes(w))));
  }, [warnings]);
  const shown = warnings.filter((w) => !dismissed.includes(w));
  if (shown.length === 0 && !status) return null;
  return (
    <div className="warnings" role="status">
      {status && (
        <div className="warning">
          <span>
            {status.message}
            {status.details && <span className="warning-details">{status.details}</span>}
          </span>
        </div>
      )}
      {shown.map((w) => (
        <div className="warning" key={w}>
          <span>{w}</span>
          <button className="dismiss" aria-label={`Dismiss: ${w}`} onClick={() => setDismissed((d) => [...d, w])}>
            dismiss
          </button>
        </div>
      ))}
    </div>
  );
}
