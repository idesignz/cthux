/** A sidebar section's heading, which folds it. `count`: of what needs you in it; 0 isn't shown. */
export function SectionFold({ label, count = 0, folded, onToggle }: { label: string; count?: number; folded: boolean; onToggle: () => void }) {
  return (
    <button
      type="button"
      className="section-fold"
      aria-expanded={!folded}
      // The press moves no focus: a terminal in use keeps the keyboard.
      onMouseDown={(e) => e.preventDefault()}
      onClick={onToggle}
    >
      <span className="chevron" />
      <span className="section-label">{label}</span>
      {count > 0 && <span className="ws-badge">{count}</span>}
    </button>
  );
}
