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
  current_version?: string;
  code_lab?: { enabled?: boolean; root?: string | null };
  counts?: { proposals?: number; pending?: number };
}

export interface EvolutionGateIssue {
  level: string;
  code: string;
  message: string;
}

export interface EvolutionGate {
  status: "pass" | "warn" | "fail" | string;
  issues?: EvolutionGateIssue[];
}

export interface EvolutionProposalVersion {
  version: number;
  sha256: string;
  snapshot: string;
  applied_at: number;
}

export interface EvolutionProposal {
  id?: string;
  proposal_id?: string;
  agent_id?: string;
  kind?: string;
  target_path?: string;
  target?: string;
  title?: string;
  rationale?: string;
  content?: string;
  base_sha256?: string;
  status?: string;
  gate?: EvolutionGate;
  evidence?: Record<string, unknown>;
  versions?: EvolutionProposalVersion[];
  created_at?: number;
  updated_at?: number;
  applied_at?: number | null;
  rejected_reason?: string | null;
  diff?: string;
  summary?: string;
}

export interface EvolutionSignal {
  source: string;
  count: number;
  latest_at: number;
  sample: string;
  message: string;
}

export interface EvolutionIssue {
  id: string;
  agent_id: string;
  target_path: string;
  kind: string;
  title: string;
  evidence?: Record<string, unknown>;
  score: number;
  status: "open" | "claimed" | "done" | "dismissed" | string;
  created_at: number;
  updated_at: number;
}

export interface EvolutionPolicy {
  trust_level: string;
  auto_apply: boolean;
  eval_on_apply: boolean;
  mine_interval_s: number;
  daily_issue_limit: number;
  daily_apply_limit: number;
  task_timeout_s: number;
  max_consecutive_failures: number;
  build_enabled: boolean;
  canary_timeout_s: number;
  paused: boolean;
  effective_level: string;
  downgrade_reason: string | null;
  trust_root_ok: boolean;
}

export interface EvolutionCodeJob {
  id: string;
  agent_id: string;
  goal: string;
  source_root: string;
  work_dir: string;
  status: string;
  stage: string;
  checks?: Array<{ name?: string; ok?: boolean; [key: string]: unknown }>;
  diff?: string | null;
  build?: Record<string, unknown> | null;
  created_at: number;
  updated_at: number;
  error?: string | null;
  approved_at?: number | null;
}

export interface EvolutionCodeFileEntry {
  path: string;
  name?: string;
  type?: string;
  is_dir?: boolean;
  [key: string]: unknown;
}

export interface EvolutionVersion {
  version?: string;
  current?: boolean;
  created_at?: number;
  [key: string]: unknown;
}

export interface EvolutionRunResult {
  mined?: number;
  level?: string;
  downgrade_reason?: string | null;
  skipped?: string;
  issue?: string;
  ok?: boolean;
  error?: string;
  proposal_id?: string;
  gate?: string;
  applied?: string;
  [key: string]: unknown;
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

export interface CreateProposalBody {
  agent_id: string;
  kind: string;
  target_path: string;
  title?: string;
  rationale?: string;
  content: string;
  evidence?: Record<string, unknown>;
}

export const evolutionApi = {
  status: () => request<EvolutionStatus>("/evolution/status"),
  targets: (agentId: string) =>
    request<{ agent_id: string; targets: Array<Record<string, unknown>> }>(
      `/evolution/targets?agent_id=${enc(agentId)}`,
    ),
  targetContent: (agentId: string, kind: string, path: string) =>
    request<{ content: string }>(
      `/evolution/targets/content?agent_id=${enc(agentId)}&kind=${enc(kind)}&path=${enc(path)}`,
    ),
  signals: async (agentId: string, limit = 10) => {
    const raw = await request<{ agent_id: string; signals: EvolutionSignal[] }>(
      `/evolution/signals?agent_id=${enc(agentId)}&limit=${limit}`,
    );
    return raw.signals ?? [];
  },
  policy: () => request<EvolutionPolicy>("/evolution/policy"),
  putPolicy: (body: Partial<EvolutionPolicy>) =>
    request<EvolutionPolicy>("/evolution/policy", { method: "PATCH", json: body }),
  proposals: async (opts: { agentId?: string; status?: string; limit?: number } = {}) => {
    const params = new URLSearchParams();
    if (opts.agentId) params.set("agent_id", opts.agentId);
    if (opts.status) params.set("status", opts.status);
    params.set("limit", String(opts.limit ?? 50));
    const raw = await request<{ proposals?: EvolutionProposal[] } | EvolutionProposal[]>(
      `/evolution/proposals?${params.toString()}`,
    );
    return Array.isArray(raw) ? raw : (raw.proposals ?? []);
  },
  getProposal: (proposalId: string) =>
    request<EvolutionProposal>(`/evolution/proposals/${enc(proposalId)}`),
  createProposal: (body: CreateProposalBody) =>
    request<EvolutionProposal>("/evolution/proposals", { method: "POST", json: body }),
  evaluateProposal: (proposalId: string) =>
    request<EvolutionProposal>(`/evolution/proposals/${enc(proposalId)}/evaluate`, {
      method: "POST",
    }),
  apply: (proposalId: string, force = false) =>
    request<EvolutionProposal>(`/evolution/proposals/${enc(proposalId)}/apply`, {
      method: "POST",
      json: { force },
    }),
  revert: (proposalId: string) =>
    request<EvolutionProposal>(`/evolution/proposals/${enc(proposalId)}/revert`, {
      method: "POST",
    }),
  reject: (proposalId: string, reason = "") =>
    request<EvolutionProposal>(`/evolution/proposals/${enc(proposalId)}/reject`, {
      method: "POST",
      json: { reason },
    }),
  proposalEval: (proposalId: string) =>
    request<{ proposal_id: string; eval?: Record<string, unknown> | null }>(
      `/evolution/eval/${enc(proposalId)}`,
    ),
  runOnce: (agentId = "main") =>
    request<EvolutionRunResult>(`/evolution/run-once?agent_id=${enc(agentId)}`, {
      method: "POST",
    }),
  issues: async (opts: { agentId?: string; status?: string; limit?: number } = {}) => {
    const params = new URLSearchParams();
    if (opts.agentId) params.set("agent_id", opts.agentId);
    if (opts.status) params.set("status", opts.status);
    params.set("limit", String(opts.limit ?? 50));
    const raw = await request<{ issues?: EvolutionIssue[] }>(`/evolution/issues?${params.toString()}`);
    return raw.issues ?? [];
  },
  claimIssue: (issueId: string) =>
    request<EvolutionIssue>(`/evolution/issues/${enc(issueId)}/claim`, { method: "POST" }),
  dismissIssue: (issueId: string) =>
    request<EvolutionIssue>(`/evolution/issues/${enc(issueId)}/dismiss`, { method: "POST" }),

  createCodeJob: (agentId = "main", goal = "") =>
    request<EvolutionCodeJob>("/evolution/code/jobs", {
      method: "POST",
      json: { agent_id: agentId, goal },
    }),
  codeJobs: async (limit = 20) => {
    const raw = await request<{ jobs?: EvolutionCodeJob[] }>(`/evolution/code/jobs?limit=${limit}`);
    return raw.jobs ?? [];
  },
  getCodeJob: (jobId: string) => request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}`),
  codeFiles: async (jobId: string, path = "") => {
    const raw = await request<{ path: string; entries: EvolutionCodeFileEntry[] }>(
      `/evolution/code/jobs/${enc(jobId)}/files?path=${enc(path)}`,
    );
    return raw.entries ?? [];
  },
  readCodeFile: (jobId: string, path: string) =>
    request<{ path: string; content: string }>(
      `/evolution/code/jobs/${enc(jobId)}/file?path=${enc(path)}`,
    ),
  writeCodeFile: (jobId: string, path: string, content: string) =>
    request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}/file`, {
      method: "PUT",
      json: { path, content },
    }),
  runCodeChecks: (jobId: string, checks: string[]) =>
    request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}/checks`, {
      method: "POST",
      json: { checks },
    }),
  codeJobDiff: (jobId: string) =>
    request<{ job_id: string; diff: string }>(`/evolution/code/jobs/${enc(jobId)}/diff`),
  approveCodeJob: (jobId: string) =>
    request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}/approve`, { method: "POST" }),
  discardCodeJob: (jobId: string) =>
    request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}/discard`, { method: "POST" }),
  mergeCodeJob: (jobId: string, branch?: string) =>
    request<Record<string, unknown>>(`/evolution/code/jobs/${enc(jobId)}/merge`, {
      method: "POST",
      json: branch ? { branch } : {},
    }),
  buildCodeJob: (jobId: string) =>
    request<EvolutionCodeJob>(`/evolution/code/jobs/${enc(jobId)}/build`, { method: "POST" }),
  promoteCodeJob: (jobId: string, version?: string) =>
    request<Record<string, unknown>>(`/evolution/code/jobs/${enc(jobId)}/promote`, {
      method: "POST",
      json: version ? { version } : {},
    }),

  versions: async () => {
    const raw = await request<{ current?: string; versions: EvolutionVersion[] }>(
      "/evolution/versions",
    );
    return { current: raw.current, versions: raw.versions ?? [] };
  },
  rollbackVersion: (version: string) =>
    request<Record<string, unknown>>(`/evolution/versions/${enc(version)}/rollback`, {
      method: "POST",
    }),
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
