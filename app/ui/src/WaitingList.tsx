import { useContext, useEffect, useMemo, useState } from "react";
import { PanelContext } from "./panel";
import { loadFold, saveFold, WAITING_FOLD } from "./folds";
import type { SessionInfo } from "./protocol";
import { SectionFold } from "./SectionFold";
import { waitedFor, waitingCount, waitingGroups, type WaitingGroup, type WaitingRow } from "./waiting";
import { AnsweredButton, byKey, DIM_WORDS, keepFocus, pressOnce, useRowFocus } from "./WaitingParts";
import { SessionTitle } from "./titles";

const TICK_MS = 30_000;

/** Opens the panel of the next session that waits for the user. `count`: shown in it, where no heading says it. */
export function NextButton({ count, disabled, onNext }: { count?: number; disabled?: boolean; onNext: (byKey: boolean) => void }) {
  return (
    <button
      type="button"
      className="next-waiting"
      aria-label={count === undefined ? "Next" : `Next, ${count} waiting`}
      title="Next one that waits for you (⌘J)"
      disabled={disabled}
      onMouseDown={keepFocus}
      onKeyDown={pressOnce}
      onClick={(e) => onNext(byKey(e))}
    >
      {count !== undefined && <span className="ws-badge">{count}</span>}
      Next ▸
    </button>
  );
}

interface Props {
  sessions: SessionInfo[];
  rows: WaitingRow[];
  /** False: `rows` may be incomplete. */
  known: boolean;
  /** There is somewhere for Next to go. */
  hasNext: boolean;
  onNext: (byKey: boolean) => void;
}

/** Every question that waits for the user, in all workspaces, under the session it is about. */
export function WaitingList({ sessions, rows, known, hasNext, onNext }: Props) {
  const [folded, setFolded] = useState(() => loadFold(WAITING_FOLD));
  const fold = () => {
    saveFold(WAITING_FOLD, !folded);
    setFolded(!folded);
  };
  const groups = useMemo(() => waitingGroups(sessions, rows), [sessions, rows]);
  const empty = known && rows.length === 0;
  const rowFocus = useRowFocus([".wait", ".wait-close"], () => rowFocus.ref.current?.querySelector<HTMLElement>(".section-fold")?.focus());
  const listed = !folded && rows.length > 0;
  // Renders again, for the times.
  const [, setTicks] = useState(0);
  useEffect(() => {
    if (!listed) return;
    const timer = setInterval(() => setTicks((n) => n + 1), TICK_MS);
    return () => clearInterval(timer);
  }, [listed]);

  return (
    <section {...rowFocus} className="waiting" aria-label="Waiting for you">
      {/* The press on a disabled Next arrives here. */}
      <div className="waiting-head" onMouseDown={keepFocus}>
        <SectionFold label={empty ? "Nothing is waiting for you" : "Waiting for you"} count={known ? waitingCount(rows) : 0} folded={folded} onToggle={fold} />
        {!empty && <NextButton disabled={!hasNext} onNext={onNext} />}
      </div>
      {listed && (
        <div className="waiting-rows">
          <Groups groups={groups} now={Date.now()} />
        </div>
      )}
    </section>
  );
}

function Groups({ groups, now }: { groups: WaitingGroup[]; now: number }) {
  return (
    <ul className="wait-groups">
      {groups.map((g) => (
        <li key={g.session.id}>
          <span className="wait-name">
            {g.session.name}
            <SessionTitle session={g.session} />
          </span>
          <ul className="wait-list">
            {g.rows.map((r) => (
              <Row key={r.key} row={r} now={now} />
            ))}
          </ul>
          {g.below.length > 0 && <Groups groups={g.below} now={now} />}
        </li>
      ))}
    </ul>
  );
}

function Row({ row: r, now }: { row: WaitingRow; now: number }) {
  const { open } = useContext(PanelContext);
  const time = r.dim ? DIM_WORDS[r.dim] : r.since > 0 ? waitedFor(r.since, now) : null;
  return (
    <li className="wait-row" data-key={r.key}>
      <button type="button" className={r.dim ? "wait dim" : "wait"} title={r.full} onMouseDown={keepFocus} onKeyDown={pressOnce} onClick={(e) => open(r.under.id, byKey(e))}>
        <span className="wait-body">
          <span className="wait-text">{r.text}</span>
          {r.asker.id !== r.under.id && <span className="wait-by">asked by {r.asker.name}</span>}
          {r.gone !== null && <span className="wait-by">about {r.gone}</span>}
        </span>
        {r.more > 0 && <span className="wait-more">+{r.more}</span>}
        {time !== null && <span className="wait-time">{time}</span>}
      </button>
      {(r.kind === "asked" || r.kind === "text") && <AnsweredButton session={r.asker.id} number={r.number} text={r.text} />}
    </li>
  );
}
