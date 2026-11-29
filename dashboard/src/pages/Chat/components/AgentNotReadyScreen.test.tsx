import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { message } from "antd";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";
import type { HappyClawAgent } from "../../../context/AgentContext";
import AgentNotReadyScreen from "./AgentNotReadyScreen";

function agentWith(overrides: Partial<HappyClawAgent>): HappyClawAgent {
  return {
    id: 1,
    agent_id: "a1",
    name: "小助手",
    description: null,
    persona_mbti: null,
    default_model: null,
    system_prompt: null,
    template_name: null,
    state: "failed",
    last_error: null,
    icon: null,
    icon_name: null,
    icon_url: null,
    color: null,
    ...overrides,
  };
}

function renderScreen(
  agent: HappyClawAgent,
  canConfigureModels?: boolean,
  hasUsableModels?: boolean,
) {
  return render(
    <MemoryRouter initialEntries={["/chat"]}>
      <AgentNotReadyScreen
        agent={agent}
        canConfigureModels={canConfigureModels}
        hasUsableModels={hasUsableModels}
      />
    </MemoryRouter>,
  );
}

/**
 * "No model configured" arrives as a failed agent start, so this screen used to
 * announce "专家启动失败" behind a red cross for what is really an unfinished
 * setup step. The friendly prompt already exists for that case; these pin the
 * routing between the two.
 */
describe("AgentNotReadyScreen", () => {
  it("answers a missing model with the setup prompt, not a failure", () => {
    renderScreen(
      agentWith({ last_error: "happyclaw:agent_errors.no_models_configured" }),
    );

    expect(screen.getByText("modelConfig.promptTitle")).toBeInTheDocument();
    expect(screen.queryByText("chat.agentFailed")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "modelConfig.configureButton" }),
    ).toBeInTheDocument();
  });

  it("offers no settings button to someone who cannot configure models", () => {
    renderScreen(
      agentWith({ last_error: "happyclaw:agent_errors.no_models_configured" }),
      false,
    );

    expect(screen.getByText("modelConfig.promptTitle")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "modelConfig.configureButton" }),
    ).not.toBeInTheDocument();
  });

  it("keeps the failure state for errors that are not about models", () => {
    renderScreen(agentWith({ last_error: "harness crashed on boot" }));

    expect(screen.getByText("chat.agentFailed")).toBeInTheDocument();
    expect(
      screen.queryByText("modelConfig.promptTitle"),
    ).not.toBeInTheDocument();
  });

  it("keeps a disconnected bridge ahead of the model error", () => {
    renderScreen(
      agentWith({
        last_error: "happyclaw:agent_errors.no_models_configured",
        bridge: true,
        bridge_disconnected: true,
      }),
    );

    expect(
      screen.getByText("chat.remoteExpert.disconnectedTitle"),
    ).toBeInTheDocument();
  });

  it("offers a one-click enable when a model is already configured", async () => {
    // 真 antd message 会开一个 3s 自动关闭的计时器；本用例只关心 start 请求，
    // 计时器若残留到文件结束后触发 React 提交，会在环境 teardown 后抛
    // "window is not defined"。这里把它降级为 no-op。
    const successSpy = vi
      .spyOn(message, "success")
      .mockImplementation(() => ({}) as never);
    const fetchMock = vi.fn(() =>
      Promise.resolve(
        new Response("{}", {
          status: 200,
          headers: { "content-type": "application/json" },
        }),
      ),
    );
    vi.stubGlobal("fetch", fetchMock);
    vi.stubGlobal("BASE_URL", "");

    renderScreen(agentWith({ state: "stopped" }), true, true);

    fireEvent.click(
      screen.getByRole("button", { name: "启用这个专家" }),
    );

    await waitFor(() => expect(fetchMock).toHaveBeenCalled());
    expect(String(fetchMock.mock.calls[0]?.[0])).toContain(
      "/agents/a1/start",
    );
    // 等按钮恢复可点击，确保 request → refresh → setEnabling(false) 整条链
    // 在测试内结算完成，而不是留到 teardown 之后再提交。
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "启用这个专家" }),
      ).toBeEnabled(),
    );
    successSpy.mockRestore();
  });

  it("sends an expert without a model to model configuration first", () => {
    renderScreen(agentWith({ state: "stopped" }), true, false);

    expect(screen.getByText("modelConfig.promptTitle")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "启用这个专家" }),
    ).not.toBeInTheDocument();
  });

  it("gives a fresh install two steps instead of an empty screen", () => {
    render(
      <MemoryRouter initialEntries={["/chat"]}>
        <AgentNotReadyScreen agent={null} noAgents hasUsableModels={false} />
      </MemoryRouter>,
    );

    expect(screen.getByText("两步就能开始对话")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "去配置模型" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "去创建专家" }),
    ).toBeInTheDocument();
  });
});
