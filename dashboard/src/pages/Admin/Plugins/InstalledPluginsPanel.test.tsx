import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App } from "antd";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { type UnifiedPluginRow } from "../../../api/modules/plugins";
import { InstalledPluginsPanel } from "./InstalledPluginsPanel";

const listUnified = vi.fn();
const uninstall = vi.fn();
const uninstallDsh = vi.fn();
const setEnabled = vi.fn();

vi.mock("../../../api/modules/plugins", () => ({
  pluginsApi: {
    listUnified: () => listUnified(),
    uninstall: (...args: unknown[]) => uninstall(...args),
    uninstallDsh: (...args: unknown[]) => uninstallDsh(...args),
    setEnabled: (...args: unknown[]) => setEnabled(...args),
    reload: vi.fn(),
    install: vi.fn(),
    upload: vi.fn(),
  },
}));

vi.mock("../../../plugins/toolRenderers", () => ({
  ensureBuiltinToolRenderers: vi.fn(),
  reloadPluginToolUis: vi.fn(),
}));

vi.mock("../../../plugins/toolRenderers/toolPluginIndex", () => ({
  updateToolPluginIndex: vi.fn(),
}));

// The global setup mock returns a fresh `t` object every render, which makes
// `fetchPlugins` (dep `[t]`) re-run in a fetch loop. Panel tests need a stable
// `t` so fetch counts and post-reload DOM queries stay deterministic.
const stableT = (key: string): string => key;

vi.mock("react-i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react-i18next")>();
  return {
    ...actual,
    useTranslation: () => ({
      t: stableT,
      i18n: { language: "zh", changeLanguage: () => Promise.resolve() },
    }),
  };
});

function octopRow(): UnifiedPluginRow {
  return {
    id: "weather",
    name: "Weather",
    kind: "tool",
    group: null,
    version: "1.0.0",
    icon: null,
    description: "weather plugin",
    loaded: true,
    enabled: true,
    source: "octop",
    tools: [],
  };
}

function dshRow(overrides: Partial<UnifiedPluginRow> = {}): UnifiedPluginRow {
  return {
    id: "dsh:bili-tools",
    native_id: "bili-tools",
    name: "Bili Tools",
    kind: null,
    group: null,
    version: "0.3.1",
    icon: null,
    description: "B 站工具集",
    loaded: false,
    enabled: true,
    source: "dsh",
    state: "not_visible",
    reason_code: "DSH_NOT_VISIBLE",
    reason: "插件已安装但未加载",
    versions: ["0.3.1"],
    install_dir: "C:\\dsh-home\\bili-tools",
    source_url: "https://example.com/index.json",
    tools: [],
    ...overrides,
  };
}

beforeEach(() => {
  listUnified.mockResolvedValue({
    backend: {
      mode: "fusion",
      source: "default",
      scope_id: null,
      ignored: [],
      available: ["octop", "dsh", "fusion"],
      default: "fusion",
      overrides: {},
      dsh_runtime: { enabled: true, override: null, preference: null },
    },
    plugins: [octopRow(), dshRow()],
  });
  uninstall.mockResolvedValue({ status: "ok", id: "weather" });
  uninstallDsh.mockResolvedValue({
    plugin_id: "dsh:bili-tools",
    version: "0.3.1",
    install_dir: "C:\\dsh-home\\bili-tools",
    cleaned: true,
    remaining_versions: [],
  });
});

describe("<InstalledPluginsPanel /> unified list", () => {
  it("merges Octop and DSH rows into one list with source tags", async () => {
    render(
      <MemoryRouter>
        <App>
          <InstalledPluginsPanel />
        </App>
      </MemoryRouter>
    );

    expect(await screen.findByText("Weather")).toBeInTheDocument();
    expect(screen.getByText("Bili Tools")).toBeInTheDocument();

    // One merged list: both source tags render, and the old standalone DSH
    // section heading is gone.
    expect(screen.getAllByText("plugins.sourceOctop").length).toBeGreaterThan(
      0,
    );
    expect(screen.getAllByText("plugins.sourceDsh").length).toBeGreaterThan(0);
    expect(
      screen.queryByText("plugins.dshInstalledTitle"),
    ).not.toBeInTheDocument();
    expect(screen.getByText("plugins.totalPlugins")).toBeInTheDocument();
  });

  it("renders DSH runtime state from the unified row", async () => {
    render(
      <MemoryRouter>
        <App>
          <InstalledPluginsPanel />
        </App>
      </MemoryRouter>
    );

    expect(
      await screen.findByText("plugins.dsh.runtimeNotVisible"),
    ).toBeInTheDocument();

    // The DSH row's enable switch mirrors the global runtime switch: rendered
    // disabled, never claiming a per-plugin toggle.
    const switches = screen.getAllByRole("switch");
    expect(switches).toHaveLength(2);
    expect(switches[0]).toBeEnabled();
    expect(switches[1]).toBeDisabled();
  });

  it("routes uninstall per row source (octop → /plugins, dsh → market/dsh)", async () => {
    const user = userEvent.setup();
    render(
      <MemoryRouter>
        <App>
          <InstalledPluginsPanel />
        </App>
      </MemoryRouter>
    );

    await screen.findByText("Weather");

    const trashButtons = screen.getAllByRole("button", {
      name: "plugins.uninstall",
    });
    expect(trashButtons).toHaveLength(2);

    // First row is Octop.
    await user.click(trashButtons[0]);
    await user.click(await screen.findByRole("button", { name: "OK" }));
    await waitFor(() => {
      expect(uninstall).toHaveBeenCalledWith("weather");
      expect(uninstallDsh).not.toHaveBeenCalled();
    });

    // The panel reloads after uninstall (event listener + direct refetch);
    // wait for the reload to settle, then re-query before touching the next
    // row so we never click a detached node.
    await waitFor(() => {
      expect(listUnified.mock.calls.length).toBeGreaterThan(1);
    });
    const reloadedTrash = screen.getAllByRole("button", {
      name: "plugins.uninstall",
    });

    // Second row is DSH.
    await user.click(reloadedTrash[1]);
    await user.click(await screen.findByRole("button", { name: "OK" }));
    await waitFor(() => {
      expect(uninstallDsh).toHaveBeenCalledWith("dsh:bili-tools");
    });
  });
});
