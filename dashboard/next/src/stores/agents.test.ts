import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Agent } from "@/api/types";

const apiMock = vi.hoisted(() => ({
  list: vi.fn<() => Promise<Agent[]>>(),
}));

vi.mock("@/api/agents", () => ({ agentsApi: apiMock }));
vi.mock("@/api/client", () => ({ setActiveAgentId: vi.fn() }));

const { refreshAgents, runningAgents, setActiveAgent, agentsStore } = await import("./agents");
const { setActiveAgentId } = await import("@/api/client");

function agent(id: string, state = "idle", template: string | null = null): Agent {
  return {
    id: 1,
    agent_id: id,
    name: id,
    description: null,
    persona_mbti: null,
    default_model: null,
    system_prompt: null,
    template_name: template,
    state: state as Agent["state"],
    last_error: null,
    icon: null,
    icon_name: null,
    icon_url: null,
    color: null,
    config: {},
  };
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  agentsStore.set({
    agents: [],
    activeId: null,
    loading: false,
    loaded: false,
    error: null,
  });
});

describe("runningAgents", () => {
  it("keeps only running agents", () => {
    const list = [agent("a", "running"), agent("b", "idle"), agent("c", "running")];
    expect(runningAgents(list).map((a) => a.agent_id)).toEqual(["a", "c"]);
  });

  it("returns empty for an empty list", () => {
    expect(runningAgents([])).toEqual([]);
  });
});

describe("refreshAgents", () => {
  it("loads agents and prefers the happyclaw template", async () => {
    apiMock.list.mockResolvedValue([
      agent("other"),
      agent("happyclaw", "running", "happyclaw"),
    ]);
    await refreshAgents();
    expect(agentsStore.get().agents).toHaveLength(2);
    expect(agentsStore.get().activeId).toBe("happyclaw");
    expect(agentsStore.get().loaded).toBe(true);
    expect(agentsStore.get().loading).toBe(false);
    expect(setActiveAgentId).toHaveBeenCalledWith("happyclaw");
  });

  it("keeps the current active agent when it still exists", async () => {
    agentsStore.set((prev) => ({ ...prev, activeId: "keep" }));
    apiMock.list.mockResolvedValue([agent("keep"), agent("happyclaw", "idle", "happyclaw")]);
    await refreshAgents();
    expect(agentsStore.get().activeId).toBe("keep");
  });

  it("falls back to the first agent when the active one is gone", async () => {
    agentsStore.set((prev) => ({ ...prev, activeId: "gone" }));
    apiMock.list.mockResolvedValue([agent("first")]);
    await refreshAgents();
    expect(agentsStore.get().activeId).toBe("first");
  });

  it("records an error message when loading fails", async () => {
    apiMock.list.mockRejectedValue(new Error("offline"));
    await refreshAgents();
    expect(agentsStore.get().error).toBe("offline");
    expect(agentsStore.get().loaded).toBe(true);
    expect(agentsStore.get().loading).toBe(false);
  });

  it("coalesces concurrent refreshes into a single request", async () => {
    apiMock.list.mockResolvedValue([agent("a")]);
    await Promise.all([refreshAgents(), refreshAgents(), refreshAgents()]);
    expect(apiMock.list).toHaveBeenCalledTimes(1);
  });
});

describe("setActiveAgent", () => {
  it("updates state, storage and the API scope", () => {
    setActiveAgent("chosen");
    expect(agentsStore.get().activeId).toBe("chosen");
    expect(localStorage.getItem("hc.activeAgent")).toBe("\"chosen\"");
    expect(setActiveAgentId).toHaveBeenCalledWith("chosen");
  });

  it("allows clearing the active agent", () => {
    setActiveAgent(null);
    expect(agentsStore.get().activeId).toBeNull();
    expect(localStorage.getItem("hc.activeAgent")).toBe("null");
  });
});
