import { request } from "./client";
import type { UsageSummary } from "./types";

const enc = encodeURIComponent;

export const usageApi = {
  summary: (params: { window?: string; granularity?: string } = {}) => {
    const search = new URLSearchParams();
    search.set("window", params.window ?? "last_7d");
    search.set("granularity", params.granularity ?? "by_day");
    return request<UsageSummary>(`/usage/summary?${search.toString()}`);
  },
};

export interface MemoryCounts {
  atoms?: number;
  entities?: number;
  episodes?: number;
  candidates?: number;
  journal?: number;
  [key: string]: number | undefined;
}

export const memoryApi = {
  counts: (agentId: string) =>
    request<MemoryCounts>(`/agents/${enc(agentId)}/memory/stats/counts`),
  growth: (agentId: string) =>
    request<{ buckets: Array<{ date: string; count: number }> }>(
      `/agents/${enc(agentId)}/memory/stats/growth`,
    ),
  atoms: (agentId: string, body: Record<string, unknown> = {}) =>
    request<{ items: Array<Record<string, unknown>>; total?: number }>(
      `/agents/${enc(agentId)}/memory/atoms/list`,
      { method: "POST", json: body },
    ),
  candidates: (agentId: string, body: Record<string, unknown> = {}) =>
    request<{ items: Array<Record<string, unknown>>; total?: number }>(
      `/agents/${enc(agentId)}/memory/candidates/list`,
      { method: "POST", json: body },
    ),
  promoteCandidate: (agentId: string, candidateId: string) =>
    request<{ ok: boolean }>(
      `/agents/${enc(agentId)}/memory/candidates/${enc(candidateId)}:promote`,
      { method: "POST" },
    ),
  rejectCandidate: (agentId: string, candidateId: string) =>
    request<{ ok: boolean }>(
      `/agents/${enc(agentId)}/memory/candidates/${enc(candidateId)}:reject`,
      { method: "POST" },
    ),
  journal: (agentId: string, body: Record<string, unknown> = {}) =>
    request<{ items: Array<Record<string, unknown>> }>(
      `/agents/${enc(agentId)}/memory/journal/list`,
      { method: "POST", json: body },
    ),
};

export interface MbtiType {
  code: string;
  name: string;
  description?: string;
  traits?: string[];
}

export const mbtiApi = {
  current: (agentId: string) =>
    request<{ code: string | null; name?: string | null }>("/mbti/current", {
      headers: { "X-HappyClaw-Agent-Id": agentId },
    }),
  types: async (): Promise<MbtiType[]> => {
    const raw = await request<
      Array<{
        code: string;
        name_zh?: string;
        name_en?: string;
        summary_zh?: string;
        summary_en?: string;
      }>
    >("/mbti/types");
    return raw.map((row) => ({
      code: row.code,
      name: row.name_zh || row.name_en || row.code,
      description: row.summary_zh || row.summary_en,
    }));
  },
  questions: () =>
    request<
      Array<{
        id: string;
        dimension?: string;
        question_zh?: string;
        question_en?: string;
        option_a_zh?: string;
        option_a_en?: string;
        option_b_zh?: string;
        option_b_en?: string;
      }>
    >("/mbti/test/questions"),
  submit: (answers: Record<string, string>, autoApply = false) =>
    request<{
      code: string;
      applied: boolean;
      profile?: { code: string; name_zh?: string; summary_zh?: string };
    }>("/mbti/test/submit", {
      method: "POST",
      json: { answers, auto_apply: autoApply, language: "zh" },
    }),
  apply: (agentId: string, code: string) =>
    request<{ success: boolean; code: string; message?: string }>("/mbti/apply", {
      method: "POST",
      json: { code, language: "zh" },
      headers: { "X-HappyClaw-Agent-Id": agentId },
    }),
};

export const subagentsApi = {
  catalog: async () => {
    const raw = await request<
      Array<{
        slug: string;
        division?: string;
        name?: string | { en?: string; zh?: string };
        description?: string | { en?: string; zh?: string };
      }>
    >("/subagent-catalog");
    const pick = (value?: string | { en?: string; zh?: string }) =>
      typeof value === "string" ? value : value?.zh || value?.en || "";
    return raw.map((row) => ({
      slug: row.slug,
      name: pick(row.name) || row.slug,
      description: pick(row.description),
      division: row.division,
    }));
  },
  divisions: () => request<Array<{ id: string; name: string }>>("/subagent-catalog/divisions"),
  list: async (agentId: string) => {
    try {
      return await request<Array<{ slug: string; name: string; enabled?: boolean }>>(
        `/agents/${enc(agentId)}/subagents`,
      );
    } catch {
      return [];
    }
  },
  install: (agentId: string, slug: string) =>
    request<{ slug: string }>(`/agents/${enc(agentId)}/subagents/install`, {
      method: "POST",
      json: { slug },
    }),
  toggle: (agentId: string, slug: string, enabled: boolean) =>
    request<{ ok: boolean }>(`/agents/${enc(agentId)}/subagents/${enc(slug)}`, {
      method: "PATCH",
      json: { enabled },
    }),
};

export const expertsApi = {
  hub: () =>
    request<Array<Record<string, unknown>>>("/experts/hub"),
  hubDetail: (slug: string) =>
    request<Record<string, unknown>>(`/experts/hub/${enc(slug)}`),
  install: (slug: string) =>
    request<{ agent_id: string }>("/experts/install", {
      method: "POST",
      json: { slug },
    }),
  published: () =>
    request<Array<Record<string, unknown>>>("/experts/published"),
  publish: (agentId: string, body: Record<string, unknown> = {}) =>
    request<Record<string, unknown>>(`/agents/${enc(agentId)}/publish-expert`, {
      method: "POST",
      json: body,
    }),
  installPublished: (expertId: string) =>
    request<{ agent_id: string }>(`/experts/published/${enc(expertId)}/install`, {
      method: "POST",
    }),
};

export const toolsApi = {
  list: async (agentId: string) => {
    const raw = await request<{
      tools?: Array<{ name: string; enabled: boolean; description?: string | null }>;
    }>(`/agents/${enc(agentId)}/tool-settings`);
    return (raw.tools ?? []).map((tool) => ({
      name: tool.name,
      enabled: tool.enabled,
      description: tool.description ?? undefined,
    }));
  },
  toggle: (agentId: string, tool: string, enabled: boolean) =>
    request<{ ok: boolean }>(`/agents/${enc(agentId)}/tool-settings/${enc(tool)}`, {
      method: "PATCH",
      json: { enabled },
    }),
};
