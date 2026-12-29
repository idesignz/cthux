import { useRef, useState } from "react";
import type { Blocked, SessionInfo } from "./protocol";
import { typeInto } from "./typeInto";

interface Failure {
  why: string;
  /** What the reply was to. */
  about: string[];
}

/** Why a reply wasn't typed, by its key: the panel may show another session when that comes. */
const failures = new Map<string, Failure>();

/**
 * Sends what the user wrote in one block of the panel, once at a time.
 * `onBusy`: told when it starts and ends. `open`: what can still be replied to; a
 * failure is gone with what it was about.
 */
export function useReply(key: string, onBusy: (busy: boolean) => void, open: string[] = []) {
  const [sending, setSending] = useState(false);
  const [failed, setFailed] = useState(() => failures.get(key) ?? null);
  const busy = useRef(false);

  /** True: it was typed. */
  const reply = async (s: SessionInfo, about: string[], send: (unsent: boolean) => Promise<Blocked | null>): Promise<boolean> => {
    if (busy.current) return false;
    busy.current = true;
    setSending(true);
    setFailed(null);
    failures.delete(key);
    onBusy(true);
    const why = await typeInto(s, send);
    busy.current = false;
    setSending(false);
    const failure = why === null ? null : { why, about };
    setFailed(failure);
    if (failure) failures.set(key, failure);
    onBusy(false);
    return why === null;
  };
  /** The user changed what it was about. */
  const forget = () => {
    failures.delete(key);
    setFailed(null);
  };
  return { sending, failed: failed?.about.every((a) => open.includes(a)) ? failed.why : null, reply, forget };
}
