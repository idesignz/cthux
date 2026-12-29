// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { listLinearTeams, setIssueSource } from "./bridge";
import { IssueSourceDialog } from "./IssueSourceDialog";
import type { IssueSource, LinearTeam } from "./protocol";

vi.mock("./bridge", () => ({ listLinearTeams: vi.fn(), setIssueSource: vi.fn(async () => {}), isCreateError: (e: unknown) => typeof e === "object" }));

const SHOP: LinearTeam = { id: "t1", key: "SHOP", name: "Webshop" };
const HUB: LinearTeam = { id: "t2", key: "HUB", name: "Hub" };
const onSettings = vi.fn();
const onClose = vi.fn();

const show = (issues?: IssueSource, linked = 0) =>
  render(<IssueSourceDialog workspace={{ id: "a", name: "Website", folder: "/w", tidy: false, issues }} linked={linked} onSettings={onSettings} onClose={onClose} />);
const choose = (name: RegExp) => fireEvent.click(screen.getByRole("radio", { name }));
const save = () => screen.getByRole<HTMLButtonElement>("button", { name: "Save" });

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(listLinearTeams).mockResolvedValue({ teams: [HUB, SHOP] });
});
afterEach(cleanup);

describe("where a workspace's issues come from", () => {
  it("a team is chosen and saved", async () => {
    show();
    expect(screen.getByRole("heading").textContent).toBe("Issues of Website");
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "GitHub, by the folder's repository" }).checked).toBe(true);
    expect(listLinearTeams).not.toHaveBeenCalled();
    choose(/^Linear$/);
    await screen.findByRole("option", { name: "SHOP · Webshop" });
    expect(save().disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Team"), { target: { value: "t1" } });
    fireEvent.click(save());
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(setIssueSource).toHaveBeenCalledWith("a", { tracker: "linear", team: SHOP });
  });

  it("the only team is chosen already, and so is the present one", async () => {
    vi.mocked(listLinearTeams).mockResolvedValue({ teams: [SHOP] });
    show();
    choose(/^Linear$/);
    await waitFor(() => expect(screen.getByLabelText<HTMLSelectElement>("Team").value).toBe("t1"));
    cleanup();
    vi.mocked(listLinearTeams).mockResolvedValue({ teams: [HUB, SHOP] });
    show({ tracker: "linear", team: SHOP });
    await waitFor(() => expect(screen.getByLabelText<HTMLSelectElement>("Team").value).toBe("t1"));
  });

  it("starts at the present choice, and warns if the team's key has changed", async () => {
    vi.mocked(listLinearTeams).mockResolvedValue({ teams: [{ ...SHOP, key: "STORE" }] });
    show({ tracker: "linear", team: SHOP }, 1);
    expect(document.activeElement).toBe(screen.getByRole("radio", { name: "Linear" }));
    expect(await screen.findByText("1 session loses the link to its issue. It keeps running.")).toBeTruthy();
  });

  it("without a key it leads to the settings", async () => {
    vi.mocked(listLinearTeams).mockResolvedValue({ teams: [], problem: "signed_out" });
    show();
    choose(/^Linear$/);
    expect(await screen.findByText("Connect Linear in the settings first.")).toBeTruthy();
    expect(save().disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Open settings" }));
    expect(onSettings).toHaveBeenCalled();
  });

  it("says when the teams can't be read", async () => {
    vi.mocked(listLinearTeams).mockResolvedValue({ teams: [], problem: "failed" });
    show();
    choose(/^Linear$/);
    expect(await screen.findByText("Linear didn't answer. Try again in a moment.")).toBeTruthy();
  });

  it("warns before links are lost, only if the source changes", async () => {
    show({ tracker: "linear", team: SHOP }, 3);
    const warning = "3 sessions lose the link to their issue. They keep running.";
    await waitFor(() => expect(screen.getByLabelText<HTMLSelectElement>("Team").value).toBe("t1"));
    expect(screen.queryByText(warning)).toBeNull();
    fireEvent.change(screen.getByLabelText("Team"), { target: { value: "t2" } });
    expect(screen.getByText(warning)).toBeTruthy();
    cleanup();
    show({ tracker: "linear", team: SHOP }, 1);
    choose(/^GitHub/);
    expect(screen.getByText("1 session loses the link to its issue. It keeps running.")).toBeTruthy();
  });

  it("stays open and says why if it can't be saved", async () => {
    vi.mocked(setIssueSource).mockRejectedValue({ code: "bad_request", message: "no." });
    show({ tracker: "linear", team: SHOP });
    choose(/^GitHub/);
    fireEvent.click(save());
    expect(await screen.findByText("Couldn't save it: no.")).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
  });
});
