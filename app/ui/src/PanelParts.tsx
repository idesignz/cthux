// What the blocks of a session's panel share.
import { useEffect, useState, type ReactNode } from "react";
import { repoAddress } from "./bridge";
import { Markdown, Repo } from "./Markdown";
import type { SessionInfo } from "./protocol";
import { keepFocus, pressOnce } from "./WaitingParts";

/** What session `s` wrote: numbers in it, like "#196", belong to the repository it works in. */
export function WrittenBy({ session: s, children }: { session: SessionInfo; children: ReactNode }) {
  const [repo, setRepo] = useState<string | null>(null);
  const folder = s.agent_cwd ?? s.cwd;
  useEffect(() => {
    let current = true;
    repoAddress(s.id).then(
      (url) => current && setRepo(url),
      (e: unknown) => {
        console.warn("cthux: repo_address:", e);
        if (current) setRepo(null);
      },
    );
    return () => void (current = false);
  }, [s.id, folder]);
  return <Repo value={repo}>{children}</Repo>;
}

/** Claude's message. */
export function Context({ text }: { text: string }) {
  return (
    // Focusable, so that the keyboard can scroll it.
    <div className="panel-context" tabIndex={0} role="region" aria-label="Message">
      <Markdown text={text} />
    </div>
  );
}

/** Why nothing was typed into a session, and the way to it. */
export function NotTyped({ why, onOpenTerminal }: { why: string; onOpenTerminal: () => void }) {
  return (
    <div role="alert" className="panel-failed">
      <p>{why}</p>
      <button type="button" className="pill" onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={onOpenTerminal}>
        Open terminal
      </button>
    </div>
  );
}
