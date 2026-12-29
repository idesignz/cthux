import { openLink } from "./bridge";
import type { PullRequest } from "./protocol";
import { keepFocus, pressOnce } from "./WaitingParts";

const line = (p: PullRequest) => `PR #${p.number}${p.title && ` ${p.title}`} (${p.state})`;

/** A session's newest pull request; a click opens it in the browser. */
export function PullButton({ pulls, className }: { pulls: PullRequest[]; className?: string }) {
  const p = pulls[pulls.length - 1];
  if (!p) return null;
  const label = p.state === "open" ? `PR #${p.number}` : `PR #${p.number} ${p.state}`;
  return (
    <button
      type="button"
      className={["pull", p.state, className].filter(Boolean).join(" ")}
      title={[...pulls].reverse().map(line).join("\n")}
      onMouseDown={keepFocus}
      onKeyDown={pressOnce}
      onClick={(e) => {
        e.stopPropagation();
        // The second click of a double-click.
        if (e.detail < 2) openLink(p.url);
      }}
    >
      {label}
    </button>
  );
}
