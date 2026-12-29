// Finished work that a session registered for the user to try.
import type { AskedQuestion } from "./protocol";

/** Whether it is work to sign off, and not a question. */
export const isWork = (q: AskedQuestion): boolean => q.steps.length > 0;

/** What a list, a card or a notification says about it. */
export const askedLine = (q: AskedQuestion): string => (isWork(q) ? `Ready to try: ${q.text}` : q.text);

/** What the session gets: one line, as the user would type it. No remark: it is approved. */
export const verdictText = (work: AskedQuestion, remark: string | null): string =>
  (remark === null ? `Signoff: approved. ${work.text}` : `Signoff: sent back. ${work.text} — ${remark}`).replace(/\s+/g, " ").trim();
