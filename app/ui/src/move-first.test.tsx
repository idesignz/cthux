// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { quit } from "./bridge";
import { MoveFirst } from "./MoveFirst";

vi.mock("./bridge", () => ({ quit: vi.fn(async () => {}) }));
afterEach(cleanup);

it("says where cthux belongs, and quits", () => {
  render(<MoveFirst />);
  expect(screen.getByRole("heading").textContent).toBe("Move cthux to Applications first");
  const button = screen.getByRole("button", { name: "Quit cthux" });
  expect(document.activeElement).toBe(button);
  expect(quit).not.toHaveBeenCalled();
  fireEvent.click(button);
  expect(quit).toHaveBeenCalledOnce();
});
