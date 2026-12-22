import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ToolCallView } from "@/api/types";
import { ToolCallCard } from "./ToolCallCard";
import {
  clearToolRenderers,
  registerToolRenderer,
  unregisterPluginRenderers,
} from "@/plugins/toolRenderers/registry";
import { clearToolPluginIndex } from "@/plugins/toolRenderers/toolPluginIndex";
import type { ToolRenderProps } from "@/plugins/toolRenderers/types";

const { default: i18n, initI18n } = await import("@/i18n");

beforeAll(async () => {
  await initI18n();
});

function makeCall(overrides: Partial<ToolCallView> = {}): ToolCallView {
  return {
    id: "call-1",
    name: "task_progress_about",
    args: '{"verbose":true}',
    result: '{"text":"工具输出文本"}',
    status: "done",
    ...overrides,
  };
}

describe("ToolCallCard", () => {
  it("renders the builtin collapsible card and reveals args/result", async () => {
    clearToolRenderers();
    const user = userEvent.setup();
    render(<ToolCallCard call={makeCall()} agentId="main" />);

    expect(screen.getByText("task_progress_about")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { expanded: false }));
    expect(await screen.findByText(i18n.t("toolUi.args"))).toBeInTheDocument();
    expect(screen.getAllByText(/"verbose": true/).length).toBeGreaterThan(0);
    expect(screen.getAllByText("工具输出文本").length).toBeGreaterThan(0);
  });

  it("prefers a plugin renderer matched by the happyclaw_ui hint", async () => {
    clearToolRenderers();
    const PluginCard = ({ data, toolName }: ToolRenderProps) => (
      <div data-testid="plugin-card">
        {toolName}:{JSON.stringify(data)}
      </div>
    );
    registerToolRenderer({
      id: "progress-card",
      pluginId: "demo-plugin",
      tools: ["task_progress_about"],
      component: PluginCard,
    });

    render(
      <ToolCallCard
        call={makeCall({
          result: JSON.stringify({
            happyclaw_ui: { renderer: "progress-card", version: 1 },
            data: { items: [{ title: "第一步" }] },
          }),
        })}
      />,
    );

    const card = await screen.findByTestId("plugin-card");
    expect(card).toHaveTextContent("task_progress_about");
    expect(card).toHaveTextContent("第一步");
    unregisterPluginRenderers("demo-plugin");
  });

  it("falls back to the builtin card when a plugin renderer throws", async () => {
    clearToolRenderers();
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const Broken = () => {
      throw new Error("boom");
    };
    registerToolRenderer({
      id: "broken",
      pluginId: "broken-plugin",
      tools: ["broken_tool"],
      component: Broken,
    });

    render(
      <ToolCallCard
        call={makeCall({
          name: "broken_tool",
          result: JSON.stringify({ text: "兜底文本" }),
        })}
      />,
    );

    await waitFor(() => {
      expect(screen.getAllByText("兜底文本").length).toBeGreaterThan(0);
    });
    warn.mockRestore();
    unregisterPluginRenderers("broken-plugin");
  });

  it("shows the missing-plugin note for bridge agents with a happyclaw_ui hint", async () => {
    clearToolRenderers();
    clearToolPluginIndex();
    const { updateToolPluginIndex } = await import("@/plugins/toolRenderers/toolPluginIndex");
    updateToolPluginIndex([]);
    render(
      <ToolCallCard
        agentId="bridge:conn-1:remote-agent"
        call={makeCall({
          name: "remote_tool",
          result: JSON.stringify({
            happyclaw_ui: { renderer: "remote-card" },
            text: "远端返回",
          }),
        })}
      />,
    );
    expect(await screen.findByText(i18n.t("chat.pluginUiNotInstalled"))).toBeInTheDocument();
  });
});
