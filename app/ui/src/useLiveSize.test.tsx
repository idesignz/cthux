// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useLiveSize } from "./useLiveSize";

let area = { w: 1600, h: 1000 };
let report: (() => void) | null = null;
let renders = 0;

function Probe() {
  const ref = useRef<HTMLElement>(null);
  const size = useLiveSize(ref);
  renders++;
  return <main ref={ref} data-size={`${size.w}x${size.h}`} />;
}
const shown = () => document.querySelector("main")!.dataset.size;
const resizeTo = (w: number, h: number) => {
  area = { w, h };
  act(() => report!());
};
const advance = (ms: number) => act(() => void vi.advanceTimersByTime(ms));

describe("useLiveSize", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    area = { w: 1600, h: 1000 };
    renders = 0;
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => area.w);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(() => area.h);
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(cb: () => void) {
          report = cb;
        }
        observe() {}
        disconnect() {
          report = null;
        }
      },
    );
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("has_the_measured_size_before_anything_is_reported", () => {
    render(<Probe />);
    expect(shown()).toBe("1280x800");
  });

  it("changes_once_when_the_area_has_been_still", () => {
    render(<Probe />);
    resizeTo(1500, 1000);
    advance(100);
    resizeTo(2000, 1200);
    advance(149);
    expect(shown()).toBe("1280x800");
    advance(1);
    expect(shown()).toBe("1600x960");
  });

  it("a_resize_there_and_back_renders_nothing", () => {
    render(<Probe />);
    const before = renders;
    resizeTo(2000, 1200);
    resizeTo(1600, 1000);
    advance(500);
    expect(renders).toBe(before);
  });

  it("stops_with_its_component", () => {
    const { unmount } = render(<Probe />);
    resizeTo(2000, 1200);
    unmount();
    expect(report).toBeNull();
    expect(vi.getTimerCount()).toBe(0);
  });
});
