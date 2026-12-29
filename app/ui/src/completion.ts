import type { PathCompletion } from "./bridge";

/** What Tab does in the folder field: complete one, extend to the common prefix, or change nothing. */
export function onTab(value: string, result: PathCompletion): { value: string; candidates: string[] } {
  const { completions, common_prefix } = result;
  if (completions.length === 0) return { value, candidates: [] };
  if (completions.length === 1) return { value: completions[0], candidates: [] };
  return { value: common_prefix.length > value.length ? common_prefix : value, candidates: completions };
}

/**
 * The folder a field's text names: blank is `base`, a relative path is
 * under `base`, `~` stays for rlyehd to expand unless `home` is given.
 */
export function resolveFolder(value: string, base: string, home?: string): string {
  const v = value.trim();
  if (v === "") return base;
  if (home !== undefined && (v === "~" || v.startsWith("~/"))) return home + v.slice(1);
  if (v.startsWith("/") || v === "~" || v.startsWith("~/")) return v;
  return `${base.replace(/\/+$/, "")}/${v}`;
}
