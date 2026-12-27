import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

const apiMock = vi.hoisted(() => ({
  list: vi.fn(async () => []),
  unified: vi.fn(async () => ({
    backend: { mode: "happyclaw", source: "default" },
    plugins: [
      {
        plugin_id: "hello",
        id: "hello",
        name: "Hello Plugin",
        version: "1.0.0",
        enabled: true,
        loaded: true,
        ui: {
          entry: "ui/dist/index.js",
          surfaces: [
            { id: "s1", slot: "home.sidebar", title: "侧栏卡片", supported: true, reason_code: null },
            { id: "s2", slot: "unknown.slot", title: "未知", supported: false, reason_code: "SURFACE_SLOT_UNKNOWN" },
          ],
        },
      },
      {
        plugin_id: "dsh-demo",
        id: "dsh-demo",
        name: "DSH Demo",
        source: "dsh",
        loaded: false,
        reason: "not loaded",
      },
    ],
  })),
  listMarket: vi.fn(async () => [
    {
      plugin_id: "hello",
      id: "hello",
      name: "Hello Plugin",
      source: "bundled",
      install_kind: "bundled",
      installed: true,
      version: "1.0.0",
    },
    {
      plugin_id: "newpack",
      id: "newpack",
      name: "New Pack",
      source: "bundled",
      install_kind: "bundled",
      installed: false,
      version: "2.0.0",
    },
  ]),
  installBundled: vi.fn(async () => ({ plugin_id: "newpack" })),
  installFromMarket: vi.fn(async () => ({ plugin_id: "newpack" })),
  uninstall: vi.fn(async () => undefined),
  setEnabled: vi.fn(async () => ({ plugin_id: "hello", enabled: false })),
  getDshRuntime: vi.fn(async () => ({ enabled: true })),
  setDshRuntime: vi.fn(async () => ({ enabled: true })),
  getBackend: vi.fn(async () => ({ mode: "happyclaw", source: "default" })),
  setBackend: vi.fn(async () => ({ mode: "happyclaw", source: "default" })),
  reload: vi.fn(async () => ({ ok: true })),
  listDshMarket: vi.fn(async () => ({
    sources: [{ url: "https://example.com/index.json", status: "ok", entry_count: 1, fetched_at: "now" }],
    entries: [
      {
        plugin_id: "dsh-tool",
        name: "DSH Tool",
        versions: ["1.0.0"],
        recommended_version: "1.0.0",
        installed: false,
        update_available: false,
        runtime: { status: "missing", reason: "", notes: [], visible_to_agents: false, executable: false },
      },
    ],
    total: 1,
    page: 1,
    page_size: 24,
    total_pages: 1,
    query: "",
  })),
  dshStatus: vi.fn(async () => ({
    schema_version: 1,
    generated_at: "now",
    runtime: { enabled: true, ready: true, reason_code: null, reason: "", node: { required: true, available: true, version: "20" } },
    stages: [],
    last_failure: null,
  })),
  installDsh: vi.fn(async () => ({ plugin_id: "dsh-tool", version: "1.0.0", status: "installed", runtime: { status: "visible", reason: "", notes: [] } })),
}));

vi.mock("@/api/resources", () => ({ pluginsApi: apiMock }));
vi.mock("@/plugins/toolRenderers/loader", () => ({
  reloadPluginToolUis: vi.fn(async () => undefined),
  updateToolPluginIndex: vi.fn(),
}));
vi.mock("@/plugins/toolRenderers/toolPluginIndex", () => ({ updateToolPluginIndex: vi.fn() }));

const { default: PluginsPage } = await import("@/pages/admin/PluginsPage");
const { default: i18n, initI18n } = await import("@/i18n");

beforeAll(async () => {
  await initI18n();
});

function renderPage() {
  return render(
    <MemoryRouter>
      <PluginsPage />
    </MemoryRouter>,
  );
}

describe("PluginsPage", () => {
  it("renders unified installed plugins with surface support notes", async () => {
    renderPage();
    expect(await screen.findByText("Hello Plugin")).toBeInTheDocument();
    expect(screen.getByText("DSH Demo")).toBeInTheDocument();
    expect(screen.getAllByText(i18n.t("plugins.uiNoSurfaceHint")).length).toBeGreaterThan(0);
    expect(screen.getByText(/SURFACE_SLOT_UNKNOWN/)).toBeInTheDocument();
    await waitFor(() => expect(apiMock.unified).toHaveBeenCalled());
  });

  it("installs a bundled plugin from the market", async () => {
    const user = userEvent.setup();
    renderPage();
    await user.click(screen.getByRole("tab", { name: new RegExp(i18n.t("plugins.tabMarket")) }));
    const button = await screen.findByRole("button", { name: i18n.t("plugins.marketInstall") });
    await user.click(button);
    await waitFor(() => expect(apiMock.installBundled).toHaveBeenCalledWith("newpack", false));
  });

  it("shows the DSH market and its explicit no-UI annotation", async () => {
    const user = userEvent.setup();
    renderPage();
    await user.click(screen.getByRole("tab", { name: new RegExp(i18n.t("plugins.tabDsh")) }));
    expect(await screen.findByText("DSH Tool")).toBeInTheDocument();
    expect(screen.getAllByText(i18n.t("plugins.uiNoSurface")).length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: new RegExp(i18n.t("plugins.dsh.loadNow")) }));
    await waitFor(() => expect(apiMock.installDsh).toHaveBeenCalledWith("dsh-tool", "1.0.0", false));
  });
});
