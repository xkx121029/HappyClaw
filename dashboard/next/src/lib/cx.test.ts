import { describe, expect, it } from "vitest";
import { cx } from "./cx";

describe("cx", () => {
  it("joins strings and numbers", () => {
    expect(cx("a", 2, "b")).toBe("a 2 b");
  });

  it("skips falsy values", () => {
    expect(cx("a", null, undefined, false, 0, "b")).toBe("a b");
  });

  it("includes truthy object keys only", () => {
    expect(cx("base", { active: true, hidden: false, maybe: null })).toBe("base active");
  });

  it("returns an empty string with no arguments", () => {
    expect(cx()).toBe("");
  });
});
