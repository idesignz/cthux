import { useEffect, useRef } from "react";
import { quit } from "./bridge";

/** Instead of the app, when it was opened from the disk image or Downloads. */
export function MoveFirst() {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => button.current?.focus(), []);
  return (
    <main className="move-first">
      <h1>Move cthux to Applications first</h1>
      <p>Quit cthux, drag it into your Applications folder, and open it from there.</p>
      <p>Your sessions keep running in the background, so cthux needs a place where it can stay.</p>
      <div className="actions">
        <button type="button" className="primary" ref={button} onClick={() => void quit()}>
          Quit cthux
        </button>
      </div>
    </main>
  );
}
