import { request } from "./client";
import type { BaoTask } from "./types";

const enc = encodeURIComponent;

export interface BaoOverview {
  running: number;
  pending: number;
  done: number;
  failed: number;
  tasks: BaoTask[];
}

interface RawOverview {
  totals?: {
    running_agents?: number;
    awaiting_user?: number;
    failed_agents?: number;
  };
  runs?: Array<{ status?: string }>;
}

export const baoApi = {
  overview: async (projectId?: string | null): Promise<BaoOverview> => {
    const raw = await request<RawOverview>(
      `/bao/overview${projectId ? `?project=${enc(projectId)}` : ""}`,
    );
    const totals = raw.totals ?? {};
    const runs = raw.runs ?? [];
    return {
      running: totals.running_agents ?? 0,
      pending: totals.awaiting_user ?? 0,
      done: runs.filter((run) => run.status === "done").length,
      failed: totals.failed_agents ?? 0,
      tasks: [],
    };
  },
  route: (body: { text: string; project_id?: string | null }) =>
    request<{ target_agent_id?: string | null; needs_target?: boolean; reason?: string }>(
      "/bao/route",
      { method: "POST", json: body },
    ),
  dispatch: (body: {
    text: string;
    target_agent_id?: string | null;
    project_id?: string | null;
  }) =>
    request<{ task_id: string }>("/bao/dispatch", { method: "POST", json: body }),
  tasks: async (params: { projectId?: string | null; limit?: number } = {}) => {
    const search = new URLSearchParams();
    if (params.projectId) search.set("project", params.projectId);
    search.set("limit", String(params.limit ?? 50));
    const raw = await request<{ tasks?: BaoTask[] }>(`/bao/tasks?${search.toString()}`);
    return raw.tasks ?? [];
  },
  ackTasks: (taskIds: string[]) =>
    request<{ ok: boolean }>("/bao/tasks/ack", { method: "POST", json: { task_ids: taskIds } }),
  runs: async (limit = 20) => {
    const raw = await request<{ runs?: Array<Record<string, unknown>> }>(
      `/bao/runs?limit=${limit}`,
    );
    return raw.runs ?? [];
  },
  settings: () => request<Record<string, unknown>>("/bao/settings"),
  putSettings: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/bao/settings", { method: "PUT", json: body }),
  chat: (body: { text: string; thread_id?: string | null }) =>
    request<{ thread_id: string }>("/bao/chat", { method: "POST", json: body }),
};
