// Session names: the same rule as cthux-proto's validate_name.

export const NAME_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$/;

/** An error message for an invalid name, or null if it's fine. */
export function validateName(s: string): string | null {
  if (NAME_RE.test(s)) return null;
  if (s.length === 0) return "Give the session a name.";
  if (s.length > 40) return "At most 40 characters.";
  if (!/^[A-Za-z0-9]/.test(s)) return "Start with a letter or digit.";
  return "Use only letters, digits, dot, dash and underscore.";
}
