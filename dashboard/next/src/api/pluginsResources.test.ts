import { afterEach, describe, expect, it, vi } from "vitest";

function jsonResponse(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

function mockFetch() {
  const fn = vi.fn(async () => jsonResponse({ ok: true }));
  vi.stubGlobal("fetch", fn);
  return fn;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("pluginsApi endpoints", () => {
  it("installs a bundled plugin with force flag", async () => {
    const fetchMock = mockFetch();
    const { pluginsApi } = await import("./resources");
    await pluginsApi.installBundled("hello", true);
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/plugins/market/bundled/hello/install?force=true",
      expect.objectContaining({ method: "POST" }),
    );
  });

  it("builds DSH market and status query strings", async () => {
    const fetchMock = mockFetch();
    const { pluginsApi } = await import("./resources");
    await pluginsApi.listDshMarket({ q: "demo", page: 2, pageSize: 12 });
    expect(fetchMock).toHaveBeenCalledWith("/api/plugins/market/dsh?q=demo&page=2&page_size=12", expect.any(Object));
    await pluginsApi.dshStatus(true);
    expect(fetchMock).toHaveBeenCalledWith("/api/plugins/dsh/status?probe=true", expect.any(Object));
  });

  it("normalises unified rows and patches enable state", async () => {
    const fetchMock = vi.fn(async () => jsonResponse({ plugins: [{ id: "legacy-id" }] }));
    vi.stubGlobal("fetch", fetchMock);
    const { pluginsApi } = await import("./resources");
    const unified = await pluginsApi.unified();
    expect(unified.plugins[0].plugin_id).toBe("legacy-id");
    await pluginsApi.setEnabled("legacy-id", false);
    expect(fetchMock).toHaveBeenCalledWith(
      "/api/plugins/legacy-id",
      expect.objectContaining({ method: "PATCH", body: JSON.stringify({ enabled: false }) }),
    );
  });

  it("uses the authenticated data URL helper for plugin files", async () => {
    mockFetch();
    const { pluginsApi } = await import("./resources");
    expect(pluginsApi.dataUrl("hello", "/reports/summary.csv")).toBe(
      "/api/plugins/hello/data/reports/summary.csv",
    );
  });
});
