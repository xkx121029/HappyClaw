import { setActiveAgentId } from "@/api/client";
import i18n from "@/i18n";
import { agentsApi } from "@/api/agents";
import type { Agent } from "@/api/types";
import { createStore, readStorage, writeStorage } from "./createStore";

const ACTIVE_KEY = "hc.activeAgent";

export interface AgentsState {
  agents: Agent[];
  activeId: string | null;
  loading: boolean;
  loaded: boolean;
  error: string | null;
}

const storedActive = readStorage<string | null>(ACTIVE_KEY, null);

export const agentsStore = createStore<AgentsState>({
  agents: [],
  activeId: storedActive,
  loading: false,
  loaded: false,
  error: null,
});

setActiveAgentId(storedActive);

let inflight: Promise<void> | null = null;

export async function refreshAgents(options: { silent?: boolean } = {}): Promise<void> {
  if (inflight) return inflight;
  if (!options.silent) {
    agentsStore.set((prev) => ({ ...prev, loading: true, error: null }));
  }
  inflight = (async () => {
    try {
      const agents = await agentsApi.list();
      agentsStore.set((prev) => {
        const current = prev.activeId;
        const stillThere = current && agents.some((a) => a.agent_id === current);
        const preferred =
          agents.find((a) => a.template_name === "happyclaw" || a.agent_id === "happyclaw") ??
          agents[0];
        const nextId = stillThere ? current : (preferred?.agent_id ?? null);
        if (nextId !== current) {
          setActiveAgentId(nextId);
          writeStorage(ACTIVE_KEY, nextId);
        }
        return { ...prev, agents, activeId: nextId, loading: false, loaded: true, error: null };
      });
    } catch (error) {
      agentsStore.set((prev) => ({
        ...prev,
        loading: false,
        loaded: true,
        error: error instanceof Error ? error.message : i18n.t("errors.loadAgentsFailed"),
      }));
    } finally {
      inflight = null;
    }
  })();
  return inflight;
}

export function setActiveAgent(agentId: string | null): void {
  setActiveAgentId(agentId);
  writeStorage(ACTIVE_KEY, agentId);
  agentsStore.set((prev) => ({ ...prev, activeId: agentId }));
}

export function useAgents(): AgentsState {
  return agentsStore.use();
}

export function useActiveAgent(): Agent | null {
  const state = agentsStore.use();
  return state.agents.find((agent) => agent.agent_id === state.activeId) ?? null;
}

export function runningAgents(agents: Agent[]): Agent[] {
  return agents.filter((agent) => agent.state === "running");
}
