// What is folded in the sidebar, remembered in localStorage.

export const WAITING_FOLD = "cthux.fold.waiting";
export const SESSIONS_FOLD = "cthux.fold.sessions";
export const ISSUES_FOLD = "cthux.fold.issues";
export const workspaceFold = (id: string) => `cthux.fold.ws.${id}`;

export const loadFold = (key: string): boolean => localStorage.getItem(key) === "folded";

export function saveFold(key: string, folded: boolean): void {
  if (folded) localStorage.setItem(key, "folded");
  else localStorage.removeItem(key);
}
