import { describe, expect, it } from "vitest";
import { isSilentPluginUiData } from "./isPinnedToolUi";

describe("isSilentPluginUiData", () => {
  it("treats an explicit silent flag as silent", () => {
    expect(isSilentPluginUiData({ silent: true })).toBe(true);
  });

  it("treats an empty item list as silent", () => {
    expect(isSilentPluginUiData({ items: [] })).toBe(true);
  });

  it("keeps non-empty payloads visible", () => {
    expect(isSilentPluginUiData({ items: [1] })).toBe(false);
    expect(isSilentPluginUiData({ title: "Hello" })).toBe(false);
  });

  it("ignores primitives and arrays", () => {
    expect(isSilentPluginUiData(null)).toBe(false);
    expect(isSilentPluginUiData("silent")).toBe(false);
    expect(isSilentPluginUiData([])).toBe(false);
  });
});
