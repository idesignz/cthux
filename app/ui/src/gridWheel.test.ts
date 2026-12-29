// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PAUSE_MS } from "./canvasWheel";
import { routeGridWheel } from "./gridWheel";

describe("routeGridWheel", () => {
  let scroller: HTMLElement;
  let stop: () => void;
  const seen = vi.fn();
  beforeEach(() => {
    seen.mockClear();
    document.body.innerHTML = `<div id="scroller"><header></header><div class="live-body" id="other"><i></i></div><div class="live-body nowheel" id="used"><i></i></div></div>`;
    scroller = document.getElementById("scroller")!;
    for (const body of document.querySelectorAll(".live-body")) body.addEventListener("wheel", seen);
    stop = routeGridWheel(scroller);
  });
  afterEach(() => stop());

  const wheel = (selector: string, init: WheelEventInit, at = 1000) => {
    const e = new WheelEvent("wheel", { bubbles: true, cancelable: true, ...init });
    Object.defineProperty(e, "timeStamp", { value: at });
    document.querySelector(selector)!.dispatchEvent(e);
    return e;
  };

  it("over_another_terminal_the_grid_scrolls", () => {
    expect(wheel("#other i", { deltaY: 40 }).defaultPrevented).toBe(true);
    expect(scroller.scrollTop).toBe(40);
    expect(seen).not.toHaveBeenCalled();
  });

  it("the_terminal_in_use_scrolls_itself", () => {
    expect(wheel("#used i", { deltaY: 40 }).defaultPrevented).toBe(false);
    expect(scroller.scrollTop).toBe(0);
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("a_scroll_the_grid_began_stays_its_own", () => {
    wheel("#other i", { deltaY: 40 }, 1000);
    wheel("#used i", { deltaY: 30 }, 1000 + PAUSE_MS - 1);
    expect(scroller.scrollTop).toBe(70);
    expect(seen).not.toHaveBeenCalled();
    wheel("#used i", { deltaY: 30 }, 1000 + 2 * PAUSE_MS);
    expect(scroller.scrollTop).toBe(70);
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("lines_count_as_lines", () => {
    wheel("#other i", { deltaY: 3, deltaMode: 1 });
    expect(scroller.scrollTop).toBe(48);
  });

  it("a_pinch_does_nothing", () => {
    expect(wheel("#other i", { deltaY: 40, ctrlKey: true }).defaultPrevented).toBe(true);
    expect(scroller.scrollTop).toBe(0);
    expect(seen).not.toHaveBeenCalled();
  });

  it("elsewhere_the_browser_scrolls", () => {
    expect(wheel("header", { deltaY: 40 }, 1000).defaultPrevented).toBe(false);
    expect(scroller.scrollTop).toBe(0);
    wheel("#used i", { deltaY: 30 }, 1050);
    expect(scroller.scrollTop).toBe(30);
  });
});
