import { describe, expect, it, vi } from "vitest";

const { initializeMock } = vi.hoisted(() => ({ initializeMock: vi.fn() }));

vi.mock("mermaid", () => ({
  default: {
    initialize: initializeMock,
    parse: vi.fn(),
    render: vi.fn(),
  },
}));

import { loadMermaid } from "./mermaidLoader";

describe("loadMermaid", () => {
  it("initialises mermaid with strict security level", async () => {
    await loadMermaid();
    expect(initializeMock).toHaveBeenCalledWith(
      expect.objectContaining({ securityLevel: "strict" }),
    );
  });
});
