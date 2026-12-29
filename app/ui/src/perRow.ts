// How many children an arranged workspace puts in one row, for all workspaces.
// Infinity: all of them.

export const DEFAULT_PER_ROW = 3;
export const MAX_PER_ROW = 10;

const KEY = "cthux.perRow";

/** The saved number; the default if there is none, or none that makes sense. */
export function loadPerRow(): number {
  const v = localStorage.getItem(KEY);
  if (v === "all") return Infinity;
  const n = v !== null && /^\d+$/.test(v) ? Number(v) : 0;
  return n >= 1 && n <= MAX_PER_ROW ? n : DEFAULT_PER_ROW;
}

export function savePerRow(n: number): void {
  localStorage.setItem(KEY, n === Infinity ? "all" : String(n));
}

/** How many terminals the grid puts side by side. */
export const DEFAULT_GRID_PER_ROW = 3;
export const MAX_GRID_PER_ROW = 6;

const GRID_KEY = "cthux.gridPerRow";

export function loadGridPerRow(): number {
  const v = localStorage.getItem(GRID_KEY);
  const n = v !== null && /^\d+$/.test(v) ? Number(v) : 0;
  return n >= 1 && n <= MAX_GRID_PER_ROW ? n : DEFAULT_GRID_PER_ROW;
}

export function saveGridPerRow(n: number): void {
  localStorage.setItem(GRID_KEY, String(n));
}
