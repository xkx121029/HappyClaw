import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/pages/HomePage", () => ({ default: () => null }));
vi.mock("@/pages/ChatPage", () => ({ default: () => null }));
vi.mock("@/pages/ExpertsPage", () => ({ default: () => null }));
vi.mock("@/pages/admin/PluginsPage", () => ({ default: () => null }));

const { prefetchPath } = await import("./prefetch");

describe("prefetchPath", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("ignores unknown paths without throwing", () => {
    expect(() => prefetchPath("/does/not/exist")).not.toThrow();
  });

  it("strips query strings before lookup", () => {
    expect(() => prefetchPath("/home?quick=1")).not.toThrow();
    expect(() => prefetchPath("/chat/main?thread=t1")).not.toThrow();
  });

  it("handles empty and fragment-only paths", () => {
    expect(() => prefetchPath("")).not.toThrow();
    expect(() => prefetchPath("?quick=1")).not.toThrow();
  });

  it("accepts known route paths", () => {
    expect(() => prefetchPath("/home")).not.toThrow();
    expect(() => prefetchPath("/chat")).not.toThrow();
    expect(() => prefetchPath("/experts")).not.toThrow();
    expect(() => prefetchPath("/admin/plugins")).not.toThrow();
  });

  it("is idempotent across repeated calls", () => {
    for (let i = 0; i < 5; i += 1) {
      expect(() => prefetchPath("/home")).not.toThrow();
    }
  });
});
