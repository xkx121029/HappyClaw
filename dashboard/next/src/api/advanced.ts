import { request } from "./client";

const enc = encodeURIComponent;

export interface LangfuseConfig {
  enabled?: boolean;
  host?: string;
  public_key?: string;
  secret_key?: string;
  sample_rate?: number;
}

export interface TlsStatus {
  enabled?: boolean;
  mode?: string;
  cert_path?: string | null;
  key_path?: string | null;
  expires_at?: number | null;
  domain?: string | null;
  task?: { running?: boolean; phase?: string; message?: string | null } | null;
}

export interface EvolutionStatus {
  enabled?: boolean;
  running?: boolean;
  last_run_at?: number | null;
  next_run_at?: number | null;
  proposals?: number;
  issues?: number;
  policy?: Record<string, unknown>;
}

export interface EvolutionProposal {
  proposal_id: string;
  title?: string;
  status?: string;
  target?: string;
  created_at?: number;
  summary?: string;
}

export interface CognitionStatus {
  enabled?: boolean;
  atoms?: number;
  entities?: number;
  episodes?: number;
  plans?: number;
  last_consolidate_at?: number | null;
}

export const observabilityApi = {
  get: () => request<LangfuseConfig>("/admin/observability/langfuse"),
  put: (body: LangfuseConfig) =>
    request<LangfuseConfig>("/admin/observability/langfuse", {
      method: "PUT",
      json: body,
    }),
  test: () =>
    request<{ ok: boolean; message?: string }>("/admin/observability/langfuse/test", {
      method: "POST",
    }),
};

export const tlsApi = {
  status: () => request<TlsStatus>("/admin/tls/status"),
  preflight: () =>
    request<{ ok: boolean; checks?: Array<{ name: string; ok: boolean; message?: string }> }>(
      "/admin/tls/preflight",
      { method: "POST" },
    ),
  issue: (body: { domain: string; email?: string }) =>
    request<{ started: boolean }>("/admin/tls/issue", { method: "POST", json: body }),
};

export const evolutionApi = {
  status: () => request<EvolutionStatus>("/evolution/status"),
  policy: () => request<Record<string, unknown>>("/evolution/policy"),
  putPolicy: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/evolution/policy", { method: "PATCH", json: body }),
  proposals: async (limit = 20) => {
    const raw = await request<{ proposals?: EvolutionProposal[] } | EvolutionProposal[]>(
      `/evolution/proposals?limit=${limit}`,
    );
    return Array.isArray(raw) ? raw : (raw.proposals ?? []);
  },
  apply: (proposalId: string) =>
    request<{ ok: boolean }>(`/evolution/proposals/${enc(proposalId)}/apply`, {
      method: "POST",
    }),
  reject: (proposalId: string) =>
    request<{ ok: boolean }>(`/evolution/proposals/${enc(proposalId)}/reject`, {
      method: "POST",
    }),
  runOnce: () => request<Record<string, unknown>>("/evolution/run-once", { method: "POST" }),
  issues: async () => {
    const raw = await request<{ issues?: Array<Record<string, unknown>> }>("/evolution/issues");
    return raw.issues ?? [];
  },
};

export const cognitionApi = {
  status: () => request<CognitionStatus>("/cognition/status"),
  capabilities: () => request<Record<string, unknown>>("/cognition/capabilities"),
  knowledge: async (limit = 20) => {
    const raw = await request<{ items?: Array<Record<string, unknown>> }>(
      `/cognition/knowledge?limit=${limit}`,
    );
    return raw.items ?? [];
  },
  conflicts: async () => {
    const raw = await request<{ conflicts?: Array<Record<string, unknown>> }>(
      "/cognition/knowledge/conflicts",
    );
    return raw.conflicts ?? [];
  },
  consolidate: () =>
    request<Record<string, unknown>>("/cognition/consolidate", { method: "POST" }),
  benchmarks: async () => {
    const raw = await request<{ benchmarks?: Array<Record<string, unknown>> }>(
      "/cognition/benchmarks",
    );
    return raw.benchmarks ?? [];
  },
};
