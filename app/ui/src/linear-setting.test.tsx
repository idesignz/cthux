// @vitest-environment jsdom
import { cleanup, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { connectLinear, disconnectLinear, getLinear } from "./bridge";
import type { LinearStatus } from "./protocol";
import { SettingsDialog } from "./SettingsDialog";

vi.mock("./bridge", () => ({ getLinear: vi.fn(), connectLinear: vi.fn(), disconnectLinear: vi.fn(async () => {}), isCreateError: (e: unknown) => typeof e === "object" }));

const ADA: LinearStatus = { state: "connected", name: "Ada", organisation: "Acme" };
const onLinear = vi.fn();
const none = () => {};

async function show(status: LinearStatus) {
  vi.mocked(getLinear).mockResolvedValue(status);
  render(
    <SettingsDialog perRow={3} onPerRow={none} gridPerRow={3} onGridPerRow={none} engine="xterm" onEngine={none} settings={null} onWriter={none} onLinear={onLinear} update={null} onCheck={none} onUpdate={none} onClose={none} />,
  );
  await waitFor(() => expect(screen.queryByRole("button", { name: status.state === "connected" ? "Disconnect" : "Connect" })).toBeTruthy());
}
const field = () => screen.getByLabelText<HTMLInputElement>("Linear API key");
const type = (text: string) => fireEvent.change(field(), { target: { value: text } });

beforeEach(() => vi.clearAllMocks());
afterEach(cleanup);

describe("Linear in the settings", () => {
  it("connects and shows who you are", async () => {
    await show({ state: "not_connected" });
    expect(field().type).toBe("password");
    vi.mocked(connectLinear).mockResolvedValue(ADA);
    type("lin_api_x");
    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    expect(await screen.findByText("Connected as Ada, Acme.")).toBeTruthy();
    expect(connectLinear).toHaveBeenCalledWith("lin_api_x");
    expect(screen.queryByLabelText("Linear API key")).toBeNull();
    expect(onLinear).toHaveBeenCalledTimes(1);
  });

  it("a key that isn't accepted stays in the field", async () => {
    await show({ state: "not_connected" });
    type("bad");
    for (const [status, text] of [
      [{ state: "key_refused" }, "Linear doesn't accept this key."],
      [{ state: "failed" }, "Linear didn't answer. Try again in a moment."],
    ] as [LinearStatus, string][]) {
      vi.mocked(connectLinear).mockResolvedValue(status);
      fireEvent.keyDown(field(), { key: "Enter" });
      expect(await screen.findByText(text)).toBeTruthy();
      expect(field().value).toBe("bad");
    }
    vi.mocked(connectLinear).mockRejectedValue({ code: "bad_request", message: "The key can't be kept: no." });
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(await screen.findByText("The key can't be kept: no.")).toBeTruthy();
    expect(onLinear).not.toHaveBeenCalled();
  });

  it("keeps the keyboard, so Esc still closes the dialog", async () => {
    await show({ state: "not_connected" });
    vi.mocked(connectLinear).mockResolvedValue(ADA);
    field().focus();
    type("lin_api_x");
    fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Disconnect" })));
    fireEvent.click(document.activeElement!);
    await waitFor(() => expect(document.activeElement).toBe(field()));
  });

  it("says what it is doing", async () => {
    await show(ADA);
    vi.mocked(disconnectLinear).mockReturnValueOnce(new Promise(() => {}));
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    expect(screen.getByRole("status").textContent).toBe("Disconnecting…");
  });

  it("disconnects", async () => {
    await show(ADA);
    fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
    await waitFor(() => expect(field()).toBeTruthy());
    expect(disconnectLinear).toHaveBeenCalled();
    expect(onLinear).toHaveBeenCalledTimes(1);
  });

  it("a key that stopped working can be replaced or removed", async () => {
    await show({ state: "key_refused" });
    expect(screen.getByText("Linear doesn't accept this key.")).toBeTruthy();
    expect(field()).toBeTruthy();
    expect(screen.getByRole("button", { name: "Disconnect" })).toBeTruthy();
  });

  it("the field can be clicked, and Tab reaches it", async () => {
    await show({ state: "not_connected" });
    const press = createEvent.mouseDown(field());
    fireEvent(field(), press);
    expect(press.defaultPrevented).toBe(false);
    const seen = new Set<Element | null>();
    for (let i = 0; i < 20; i++) {
      fireEvent.keyDown(document.activeElement!, { key: "Tab" });
      seen.add(document.activeElement);
    }
    expect(seen.has(field())).toBe(true);
  });
});
