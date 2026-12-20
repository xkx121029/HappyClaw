import { request } from "./client";
import type { CronJob, CronRun } from "./types";

const enc = encodeURIComponent;

export const cronApi = {
  settings: () => request<{ timezone: string }>("/cron/settings"),
  list: (agentId: string) => request<CronJob[]>(`/agents/${enc(agentId)}/cron`),
  create: (agentId: string, body: Record<string, unknown>) =>
    request<CronJob>(`/agents/${enc(agentId)}/cron`, { method: "POST", json: body }),
  patch: (agentId: string, cronId: string, body: Record<string, unknown>) =>
    request<CronJob>(`/agents/${enc(agentId)}/cron/${enc(cronId)}`, {
      method: "PATCH",
      json: body,
    }),
  remove: (agentId: string, cronId: string) =>
    request<void>(`/agents/${enc(agentId)}/cron/${enc(cronId)}`, { method: "DELETE" }),
  runs: (agentId: string, cronId: string, limit = 20) =>
    request<CronRun[]>(
      `/agents/${enc(agentId)}/cron/${enc(cronId)}/runs?limit=${limit}`,
    ),
  runNow: (agentId: string, cronId: string) =>
    request<{ run_id: string }>(
      `/agents/${enc(agentId)}/cron/${enc(cronId)}/run-now`,
      { method: "POST" },
    ),
};
