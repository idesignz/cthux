// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { loadGridPerRow, loadPerRow, saveGridPerRow, savePerRow } from "./perRow";

const KEY = "cthux.perRow";

describe("children per row", () => {
  beforeEach(() => localStorage.clear());

  it("is_three_when_unset_or_unreadable", () => {
    expect(loadPerRow()).toBe(3);
    for (const v of ["", "0", "11", "2.5", "-1", "x", "{", " 4", "1e1"]) {
      localStorage.setItem(KEY, v);
      expect(loadPerRow(), JSON.stringify(v)).toBe(3);
    }
  });

  it("reads_one_to_ten_and_all", () => {
    for (const [v, n] of [["1", 1], ["10", 10], ["all", Infinity]] as const) {
      localStorage.setItem(KEY, v);
      expect(loadPerRow()).toBe(n);
    }
  });

  it("is_remembered", () => {
    for (const n of [5, Infinity]) {
      savePerRow(n);
      expect(loadPerRow()).toBe(n);
    }
    expect(localStorage.getItem(KEY)).toBe("all");
  });
});

describe("terminals per row in the grid", () => {
  beforeEach(() => localStorage.clear());

  it("is_three_when_unset_or_unreadable", () => {
    expect(loadGridPerRow()).toBe(3);
    for (const v of ["", "0", "7", "2.5", "all", "x"]) {
      localStorage.setItem("cthux.gridPerRow", v);
      expect(loadGridPerRow(), JSON.stringify(v)).toBe(3);
    }
  });

  it("reads_one_to_six_and_is_remembered", () => {
    for (const n of [1, 6]) {
      saveGridPerRow(n);
      expect(loadGridPerRow()).toBe(n);
    }
    expect(loadPerRow()).toBe(3);
  });
});
