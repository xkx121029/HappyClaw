import { request } from "../request";

export type ProposalStatus =
  | "draft"
  | "ready"
  | "applied"
  | "reverted"
  | "rejected";
export type GateStatus = "pass" | "warn" | "fail";

export interface GateIssue {
  level: "fail" | "warn";
  code: string;
  message: string;
}

export interface GateReport {
  status: GateStatus;
  issues: GateIssue[];
}

export interface ProposalVersion {
  version: number;
  sha256: string;
  snapshot: string;
  applied_at: number;
}

export interface EvolutionProposal {
  id: string;
  agent_id: string;
  kind: string;
  target_path: string;
  title: string;
  rationale: string;
  content: string;
  base_sha256: string;
  status: ProposalStatus;
  gate: GateReport;
  evidence: Record<string, unknown>;
  versions: ProposalVersion[];
  created_at: number;
  updated_at: number;
  applied_at: number | null;
  rejected_reason: string | null;
  diff?: string;
}

export interface EvolutionStatus {
  enabled: boolean;
  code_lab: { enabled: boolean; root: string | null };
  counts: { proposals: number; pending: number };
  current_version: string;
}

export interface EvolutionTarget {
  kind: string;
  path: string;
  exists: boolean;
  size: number;
  sha256: string;
}

export interface EvolutionSignal {
  source: "bao_failed" | "proposal_rejected";
  count: number;
  latest_at: number;
  sample: string;
  message: string;
}

export interface CodeEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
}

export interface CodeCheckResult {
  name: string;
  ok: boolean;
  exit_code: number | null;
  duration_ms: number;
  output: string;
}

export interface CodeJob {
  id: string;
  agent_id: string;
  goal: string;
  source_root: string;
  work_dir: string;
  status: "running" | "checked" | "approved" | "discarded" | "failed";
  stage: string;
  checks: CodeCheckResult[];
  diff: string | null;
  build: {
    ok: boolean;
    name?: string;
    size?: number;
    sha256?: string;
    version?: string;
    error?: string;
    duration_ms?: number;
  } | null;
  created_at: number;
  updated_at: number;
  error: string | null;
  approved_at: number | null;
}

export interface EvolutionPolicy {
  trust_level: "L0" | "L1" | "L2" | "L3" | "L4";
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
  effective_level: "L0" | "L1" | "L2" | "L3" | "L4";
  downgrade_reason: string | null;
  trust_root_ok: boolean;
}

export interface EvolutionIssue {
  id: string;
  agent_id: string;
  target_path: string;
  kind: string;
  title: string;
  evidence: Record<string, unknown>;
  score: number;
  status: "open" | "claimed" | "done" | "dismissed";
  created_at: number;
  updated_at: number;
}

export interface EvolutionVersion {
  version: string;
  job_id: string;
  name: string;
  size: number;
  sha256: string;
  staged_at: number;
  current: boolean;
}

export interface UpgradeAttempt {
  id: string;
  from_version: string;
  to_version: string;
  channel: string;
  auto: boolean;
  status: "pending" | "confirmed" | "failed" | "rolled_back";
  boots: number;
  started_at: number;
  finished_at: number | null;
  error: string | null;
  rollback_recommended: boolean;
}

export interface UpgradeAttempts {
  attempts: UpgradeAttempt[];
  last_good_version: string | null;
  rollback_target: UpgradeAttempt | null;
}

export interface UpdatePolicy {
  auto_check: boolean;
  auto_install: boolean;
  rollback_on_failure: boolean;
}

export const evolutionApi = {
  getStatus: () => request<EvolutionStatus>("/evolution/status"),
  listTargets: (agentId: string) =>
    request<{ agent_id: string; targets: EvolutionTarget[] }>(
      `/evolution/targets?agent_id=${encodeURIComponent(agentId)}`,
    ),
  readTarget: (agentId: string, kind: string, path: string) => {
    const query = new URLSearchParams({
      agent_id: agentId,
      kind,
      path,
    });
    return request<{ content: string }>(
      `/evolution/targets/content?${query.toString()}`,
    );
  },
  listSignals: (agentId: string, limit = 10) => {
    const query = new URLSearchParams({ agent_id: agentId, limit: String(limit) });
    return request<{ agent_id: string; signals: EvolutionSignal[] }>(
      `/evolution/signals?${query.toString()}`,
    );
  },
  listProposals: (params: {
    agentId?: string;
    status?: string;
    limit?: number;
  }) => {
    const query = new URLSearchParams();
    if (params.agentId) query.set("agent_id", params.agentId);
    if (params.status) query.set("status", params.status);
    query.set("limit", String(params.limit ?? 50));
    return request<{ proposals: EvolutionProposal[] }>(
      `/evolution/proposals?${query.toString()}`,
    );
  },
  getProposal: (id: string) =>
    request<EvolutionProposal>(`/evolution/proposals/${encodeURIComponent(id)}`),
  createProposal: (body: {
    agent_id: string;
    kind: string;
    target_path: string;
    title: string;
    rationale: string;
    content: string;
  }) =>
    request<EvolutionProposal>("/evolution/proposals", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  evaluateProposal: (id: string) =>
    request<EvolutionProposal>(
      `/evolution/proposals/${encodeURIComponent(id)}/evaluate`,
      { method: "POST" },
    ),
  applyProposal: (id: string, force = false) =>
    request<EvolutionProposal>(
      `/evolution/proposals/${encodeURIComponent(id)}/apply`,
      { method: "POST", body: JSON.stringify({ force }) },
    ),
  revertProposal: (id: string) =>
    request<EvolutionProposal>(
      `/evolution/proposals/${encodeURIComponent(id)}/revert`,
      { method: "POST" },
    ),
  rejectProposal: (id: string, reason = "") =>
    request<EvolutionProposal>(
      `/evolution/proposals/${encodeURIComponent(id)}/reject`,
      { method: "POST", body: JSON.stringify({ reason }) },
    ),
  listCodeJobs: (limit = 20) =>
    request<{ jobs: CodeJob[] }>(`/evolution/code/jobs?limit=${limit}`),
  createCodeJob: (goal: string) =>
    request<CodeJob>("/evolution/code/jobs", {
      method: "POST",
      body: JSON.stringify({ agent_id: "main", goal }),
    }),
  getCodeJob: (id: string) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}`),
  listCodeFiles: (id: string, path = "") => {
    const query = new URLSearchParams({ path });
    return request<{ path: string; entries: CodeEntry[] }>(
      `/evolution/code/jobs/${encodeURIComponent(id)}/files?${query.toString()}`,
    );
  },
  readCodeFile: (id: string, path: string) => {
    const query = new URLSearchParams({ path });
    return request<{ path: string; content: string }>(
      `/evolution/code/jobs/${encodeURIComponent(id)}/file?${query.toString()}`,
    );
  },
  writeCodeFile: (id: string, path: string, content: string) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}/file`, {
      method: "PUT",
      body: JSON.stringify({ path, content }),
    }),
  runCodeChecks: (id: string, checks: string[]) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}/checks`, {
      method: "POST",
      body: JSON.stringify({ checks }),
    }),
  codeJobDiff: (id: string) =>
    request<{ job_id: string; diff: string }>(
      `/evolution/code/jobs/${encodeURIComponent(id)}/diff`,
    ),
  approveCodeJob: (id: string) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}/approve`, {
      method: "POST",
    }),
  discardCodeJob: (id: string) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}/discard`, {
      method: "POST",
    }),
  mergeCodeJob: (id: string) =>
    request<{ branch: string; applied: boolean; commit: string | null }>(
      `/evolution/code/jobs/${encodeURIComponent(id)}/merge`,
      { method: "POST", body: JSON.stringify({ branch: null }) },
    ),
  listUpgradeAttempts: (limit = 20) =>
    request<UpgradeAttempts>(`/update/attempts?limit=${limit}`),
  rollbackUpgrade: () =>
    request<{
      success: boolean;
      attempt_id: string;
      version: string;
      error: string | null;
    }>("/update/rollback", { method: "POST" }),
  getUpdatePolicy: () => request<UpdatePolicy>("/update/policy"),
  patchUpdatePolicy: (patch: Partial<UpdatePolicy>) =>
    request<UpdatePolicy>("/update/policy", {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),
  getPolicy: () => request<EvolutionPolicy>("/evolution/policy"),
  patchPolicy: (patch: Partial<EvolutionPolicy>) =>
    request<EvolutionPolicy>("/evolution/policy", {
      method: "PATCH",
      body: JSON.stringify(patch),
    }),
  listIssues: (params: { agentId?: string; status?: string; limit?: number } = {}) => {
    const query = new URLSearchParams();
    if (params.agentId) query.set("agent_id", params.agentId);
    if (params.status) query.set("status", params.status);
    query.set("limit", String(params.limit ?? 50));
    return request<{ issues: EvolutionIssue[] }>(
      `/evolution/issues?${query.toString()}`,
    );
  },
  claimIssue: (id: string) =>
    request<EvolutionIssue>(`/evolution/issues/${encodeURIComponent(id)}/claim`, {
      method: "POST",
    }),
  dismissIssue: (id: string) =>
    request<EvolutionIssue>(`/evolution/issues/${encodeURIComponent(id)}/dismiss`, {
      method: "POST",
    }),
  runOnce: (agentId = "main") =>
    request<Record<string, unknown>>(
      `/evolution/run-once?agent_id=${encodeURIComponent(agentId)}`,
      { method: "POST" },
    ),
  buildCodeJob: (id: string) =>
    request<CodeJob>(`/evolution/code/jobs/${encodeURIComponent(id)}/build`, {
      method: "POST",
    }),
  promoteCodeJob: (id: string, version?: string) =>
    request<Record<string, unknown>>(
      `/evolution/code/jobs/${encodeURIComponent(id)}/promote`,
      { method: "POST", body: JSON.stringify({ version: version ?? null }) },
    ),
  listVersions: () =>
    request<{ current: string | null; versions: EvolutionVersion[] }>(
      "/evolution/versions",
    ),
  rollbackVersion: (version: string) =>
    request<Record<string, unknown>>(
      `/evolution/versions/${encodeURIComponent(version)}/rollback`,
      { method: "POST" },
    ),
  getProposalEval: (id: string) =>
    request<{ proposal_id: string; eval: Record<string, unknown> | null }>(
      `/evolution/eval/${encodeURIComponent(id)}`,
    ),
};
