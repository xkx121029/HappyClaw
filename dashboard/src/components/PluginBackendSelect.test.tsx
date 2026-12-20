/**
 * PluginBackendSelect.test.tsx — 插件后端选择器的继承与写入语义。
 *
 * 覆盖三条契约（对应 specs/plugin-fusion T4/T5）：
 *   1. 本层没有覆盖时展示「继承上级」，标签为 inherit；
 *   2. 选择具体模式时只写本层 key（scope + scope_id），标签转为 explicit；
 *   3. 选回「跟随上级」时写入 null（清除本层覆盖），标签回到 inherit；
 *   4. DSH 运行时关闭时 DSH / 融合两项禁用。
 */

import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

vi.mock("../api/modules/plugins", () => ({
  pluginsApi: {
    getBackend: vi.fn(),
    setBackend: vi.fn(),
  },
}));

import { pluginsApi, type PluginBackendResolution } from "../api/modules/plugins";
import { PluginBackendSelect } from "./PluginBackendSelect";

const resolution = (
  overrides: Record<string, string> = {},
  dshEnabled = true,
): PluginBackendResolution => ({
  mode: "octop",
  source: "global",
  scope_id: null,
  ignored: [],
  available: ["octop", "dsh", "fusion"],
  default: "octop",
  overrides,
  dsh_runtime: { enabled: dshEnabled, override: null, preference: null },
});

const itemDisabled = (labelKey: string): boolean => {
  const label = screen
    .getByText(labelKey)
    .closest("label.ant-segmented-item") as HTMLLabelElement | null;
  expect(label).not.toBeNull();
  return label!.className.includes("ant-segmented-item-disabled");
};

describe("<PluginBackendSelect />", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("在本层无覆盖时显示「跟随上级」并标记为继承", async () => {
    vi.mocked(pluginsApi.getBackend).mockResolvedValue(resolution());

    render(<PluginBackendSelect scope="agent" scopeId="ag1" agentId="ag1" />);

    expect(await screen.findByText("plugins.backend.inherited")).toBeInTheDocument();
    expect(itemDisabled("plugins.backend.inherit")).toBe(false);
  });

  it("选择具体模式只写本层 key，并切换为已设置", async () => {
    const user = userEvent.setup();
    vi.mocked(pluginsApi.getBackend).mockResolvedValue(resolution());
    vi.mocked(pluginsApi.setBackend).mockResolvedValue(
      resolution({ "plugins.backend.agent.ag1": "dsh" }),
    );

    render(<PluginBackendSelect scope="agent" scopeId="ag1" agentId="ag1" />);
    await screen.findByText("plugins.backend.inherited");

    await user.click(screen.getByText("plugins.backend.mode.dsh"));

    expect(pluginsApi.setBackend).toHaveBeenCalledWith({
      scope: "agent",
      scope_id: "ag1",
      mode: "dsh",
    });
    expect(await screen.findByText("plugins.backend.explicit")).toBeInTheDocument();
  });

  it("选回「跟随上级」时写入 null 清除覆盖", async () => {
    const user = userEvent.setup();
    vi.mocked(pluginsApi.getBackend).mockResolvedValue(
      resolution({ "plugins.backend.agent.ag1": "dsh" }),
    );
    vi.mocked(pluginsApi.setBackend).mockResolvedValue(resolution());

    render(<PluginBackendSelect scope="agent" scopeId="ag1" agentId="ag1" />);
    await screen.findByText("plugins.backend.explicit");

    await user.click(screen.getByText("plugins.backend.inherit"));

    expect(pluginsApi.setBackend).toHaveBeenCalledWith({
      scope: "agent",
      scope_id: "ag1",
      mode: null,
    });
    expect(await screen.findByText("plugins.backend.inherited")).toBeInTheDocument();
  });

  it("DSH 运行时关闭时禁用 DSH 与融合", async () => {
    vi.mocked(pluginsApi.getBackend).mockResolvedValue(resolution({}, false));

    render(<PluginBackendSelect scope="global" />);
    await screen.findByText("plugins.backend.explicit");

    expect(itemDisabled("plugins.backend.mode.dsh")).toBe(true);
    expect(itemDisabled("plugins.backend.mode.fusion")).toBe(true);
    expect(itemDisabled("plugins.backend.mode.octop")).toBe(false);
  });
});
