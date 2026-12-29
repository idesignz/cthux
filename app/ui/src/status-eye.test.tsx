// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { SessionState } from "./protocol";
import { LOOK_X, LOOK_Y } from "./glance";
import { StatusEye } from "./StatusEye";

afterEach(cleanup);

const STATES: SessionState[] = ["working", "needs_you", "idle", "unknown"];

describe("StatusEye", () => {
  it("each_state_has_its_own_shape", () => {
    // Without the classes, and so without the colors.
    const shapes = STATES.map((state) => {
      const { container } = render(<StatusEye state={state} />);
      expect(container.querySelector("svg")!.getAttribute("class")).toBe(`eye ${state}`);
      return container.querySelector("svg")!.innerHTML.replace(/ class="[^"]*"/g, "");
    });
    expect(new Set(shapes).size).toBe(4);
  });

  it("only_a_working_eye_looks_somewhere", () => {
    for (const state of STATES) {
      const { container } = render(<StatusEye state={state} look={[2, 1]} />);
      const turned = container.querySelector<SVGElement>("[style*=translate]");
      expect(turned?.style.transform ?? null).toBe(state === "working" ? "translate(2px, 1px)" : null);
    }
  });

  it("a_pupil_stays_inside_the_lid", () => {
    // The lid's edge is a curve, 18t(1-t) from the middle line at x = 1 + 16t.
    const halfHeight = (x: number) => 18 * ((x - 1) / 16) * (1 - (x - 1) / 16);
    for (let a = 0; a < 360; a += 5) {
      const [lookX, lookY] = [LOOK_X * Math.cos((a * Math.PI) / 180), LOOK_Y * Math.sin((a * Math.PI) / 180)];
      for (let b = 0; b < 360; b += 5) {
        const x = 9 + lookX + 2.4 * Math.cos((b * Math.PI) / 180);
        const y = lookY + 2.4 * Math.sin((b * Math.PI) / 180);
        expect(Math.abs(y), `look ${a}°, edge ${b}°`).toBeLessThan(halfHeight(x));
      }
    }
  });

  it("with_a_label_it_is_a_named_image", () => {
    render(<StatusEye state="needs_you" label="needs you" />);
    expect(screen.getByRole("img", { name: "needs you" })).toBeTruthy();
  });

  it("without_a_label_it_is_hidden_from_screen_readers", () => {
    const { container } = render(<StatusEye state="idle" />);
    const svg = container.querySelector("svg")!;
    expect(svg.getAttribute("aria-hidden")).toBe("true");
    expect(svg.getAttribute("role")).toBeNull();
  });
});
