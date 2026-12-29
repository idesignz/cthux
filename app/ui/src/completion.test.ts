import { describe, expect, it } from "vitest";
import { onTab, resolveFolder } from "./completion";

describe("onTab", () => {
  it("completes a single candidate", () => {
    expect(onTab("~/pr", { completions: ["~/projects/"], common_prefix: "~/projects/" })).toEqual({ value: "~/projects/", candidates: [] });
  });
  it("uses the common prefix and lists several", () => {
    const r = onTab("~/p", { completions: ["~/pa/", "~/pb/"], common_prefix: "~/p" });
    expect(r).toEqual({ value: "~/p", candidates: ["~/pa/", "~/pb/"] });
    expect(onTab("~/", { completions: ["~/pa/", "~/pb/"], common_prefix: "~/p" }).value).toBe("~/p");
  });
  it("leaves the value unchanged for none", () => {
    expect(onTab("/zz", { completions: [], common_prefix: "" })).toEqual({ value: "/zz", candidates: [] });
  });
});

describe("resolveFolder", () => {
  it("keeps absolute and ~ paths, resolves relative ones against the base", () => {
    expect(resolveFolder("/a/b", "/w")).toBe("/a/b");
    expect(resolveFolder("~/p", "/w")).toBe("~/p");
    expect(resolveFolder("x/y", "/w")).toBe("/w/x/y");
    expect(resolveFolder("x", "/w/")).toBe("/w/x");
    expect(resolveFolder("  ", "/w")).toBe("/w");
  });
  it("expands ~ when given the home folder", () => {
    expect(resolveFolder("~", "/w", "/h")).toBe("/h");
    expect(resolveFolder("~/p", "/w", "/h")).toBe("/h/p");
    expect(resolveFolder("~/p", "~/w")).toBe("~/p");
  });
});
