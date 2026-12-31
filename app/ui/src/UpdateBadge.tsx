/** Says that there is a newer cthux, and asks about it on a click. */
export function UpdateBadge({ version, onClick }: { version: string; onClick: () => void }) {
  return (
    // The press moves no focus: a terminal in use keeps the keyboard.
    <button type="button" className="update-badge" onMouseDown={(e) => e.preventDefault()} onClick={onClick}>
      Update {version}
    </button>
  );
}

/** The version that runs, while there is no newer one. */
export function VersionBadge({ version, onClick }: { version: string; onClick: () => void }) {
  return (
    <button type="button" className="version-badge" aria-label={`Version ${version}`} title="Open the settings" onMouseDown={(e) => e.preventDefault()} onClick={onClick}>
      {version}
    </button>
  );
}
