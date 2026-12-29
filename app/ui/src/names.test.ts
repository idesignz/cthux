import { describe, expect, it } from "vitest";
import { NAME_RE, validateName } from "./names";

// The same lists as crates/cthux-proto/tests/proto.rs validate_name_*.
const ACCEPT = ["main", "issue-1", "a.b_c-9", "a".repeat(40)];
const REJECT = ["", "-x", "a b", "a'b; rm -rf ~", "ü", "🐙", "a".repeat(41)];

describe("names", () => {
  it("accepts what validate_name accepts", () => {
    for (const n of ACCEPT) {
      expect(NAME_RE.test(n), n).toBe(true);
      expect(validateName(n), n).toBeNull();
    }
  });

  it("rejects what validate_name rejects, with a message", () => {
    for (const n of REJECT) {
      expect(NAME_RE.test(n), n).toBe(false);
      expect(typeof validateName(n), n).toBe("string");
    }
  });

  it("rejects a trailing newline (no $ multiline slip)", () => {
    expect(validateName("main\n")).not.toBeNull();
  });
});
