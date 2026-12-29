// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { InTurn } from "./turns";

/** What waits for a turn, by name; `first` is the one that goes before the others. */
const Row = ({ names, first }: { names: string[]; first?: string }) => (
  <>
    {names.map((n) => (
      <InTurn key={n} first={n === first}>
        <i>{n}</i>
      </InTurn>
    ))}
  </>
);
const shown = () => [...document.querySelectorAll("i")].map((e) => e.textContent).join("");
const now = () => act(async () => {});
const frame = () => act(async () => void vi.advanceTimersToNextFrame());

beforeEach(() => void vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] }));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it("the_first_goes_at_once_and_one_more_each_frame", async () => {
  render(<Row names={["a", "b", "c"]} />);
  await now();
  expect(shown()).toBe("a");
  await frame();
  expect(shown()).toBe("ab");
  await frame();
  expect(shown()).toBe("abc");
  await frame();
  // Nothing waits any more: the next one goes at once again.
  render(<Row names={["d"]} />);
  await now();
  expect(shown()).toBe("abcd");
});

it("the_one_marked_first_goes_before_the_others", async () => {
  const { rerender } = render(<Row names={["a", "b", "c", "d"]} first="c" />);
  await now();
  expect(shown()).toBe("c");
  // Marked while it waits.
  rerender(<Row names={["a", "b", "c", "d"]} first="d" />);
  await frame();
  expect(shown()).toBe("cd");
  await frame();
  expect(shown()).toBe("acd");
});

it("one_that_goes_away_while_it_waits_holds_up_nobody", async () => {
  const { rerender } = render(<Row names={["a", "b", "c", "d"]} />);
  await now();
  rerender(<Row names={["a", "c", "d"]} />);
  await frame();
  expect(shown()).toBe("ac");
  await frame();
  expect(shown()).toBe("acd");
});

it("all_going_away_half_done_leaves_the_queue_ready", async () => {
  const { unmount } = render(<Row names={["a", "b", "c"]} />);
  await now();
  unmount();
  render(<Row names={["x", "y"]} />);
  await now();
  expect(shown()).toBe("x");
  await frame();
  expect(shown()).toBe("xy");
});

it("without_frames_it_goes_on_by_a_timer", async () => {
  // A hidden or covered window: WebKit draws no frames.
  vi.stubGlobal("requestAnimationFrame", () => 0);
  render(<Row names={["a", "b", "c"]} />);
  await now();
  expect(shown()).toBe("a");
  await act(async () => void (await vi.advanceTimersByTimeAsync(2000)));
  expect(shown()).toBe("abc");
});
