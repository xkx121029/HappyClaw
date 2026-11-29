import { request } from "../request";
import type {
  HappyClawCronRow,
  HappyClawCronRun,
  HappyClawCronCreateBody,
  HappyClawCronPatchBody,
} from "../types";

export interface HappyClawCronSettings {
  timezone: string;
}

export interface CronTaskExamples {
  zh?: string[];
  en?: string[];
}

export const happyclawCronApi = {
  settings: () => request<HappyClawCronSettings>("/cron/settings"),

  list: (agentId: string) => request<HappyClawCronRow[]>(`/agents/${agentId}/cron`),

  create: (agentId: string, body: HappyClawCronCreateBody) =>
    request<HappyClawCronRow>(`/agents/${agentId}/cron`, {
      method: "POST",
      body: JSON.stringify(body),
    }),

  get: (agentId: string, cronId: string) =>
    request<HappyClawCronRow>(`/agents/${agentId}/cron/${cronId}`),

  patch: (agentId: string, cronId: string, body: HappyClawCronPatchBody) =>
    request<HappyClawCronRow>(`/agents/${agentId}/cron/${cronId}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    }),

  delete: (agentId: string, cronId: string) =>
    request<void>(`/agents/${agentId}/cron/${cronId}`, { method: "DELETE" }),

  runs: (agentId: string, cronId: string, limit = 20) =>
    request<HappyClawCronRun[]>(
      `/agents/${agentId}/cron/${cronId}/runs?limit=${limit}`,
    ),

  runNow: (agentId: string, cronId: string) =>
    request<{ run_id: string }>(`/agents/${agentId}/cron/${cronId}/run-now`, {
      method: "POST",
    }),
};
