/** Says that there is a newer cthux, and asks about it on a click. */
export function UpdateBadge({ version, onClick }: { version: string; onClick: () => void }) {
  return (
    // The press moves no focus: a terminal in use keeps the keyboard.
    <button type="button" className="update-badge" onMouseDown={(e) => e.preventDefault()} onClick={onClick}>
      Update {version}
    </button>
  );
}
