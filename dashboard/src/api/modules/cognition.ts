/**
 * cognition — talks to the cognitive layer mounted at ``/api/cognition/*``.
 *
 * Shapes mirror ``happyclaw.infra.cognition`` dataclasses; the backend keeps
 * field names stable so this client stays a thin projection.
 */

import { request } from "../request";

export interface CognitionCapability {
  name: string;
  version: string;
  description: string;
  requires: string[];
  healthy: boolean;
}

export interface LessonFeedbackRow {
  lesson: string;
  applied: number;
  succeeded: number;
  failed: number;
  reliability: number;
  last_applied: number;
  retired: boolean;
}

export interface CognitionStatus {
  capabilities: CognitionCapability[];
  memory: {
    episodes: number;
    with_lessons: number;
    success_rate: number;
  };
  knowledge: {
    iteration: number;
    atoms: number;
    active: number;
    deprecated: number;
    avg_confidence: number;
  };
  autolearn: {
    pending: number;
  };
  feedback: LessonFeedbackRow[];
  retired_lessons: number;
  causal: {
    observations: number;
    causes: number;
    effects: number;
  };
}

export interface DimensionScore {
  dimension: string;
  score: number;
  passed: number;
  total: number;
  details: Array<Record<string, unknown>>;
}

export interface BenchmarkReport {
  overall: number;
  reasoning: DimensionScore;
  generalization: DimensionScore;
  improvement: DimensionScore;
  created_at: number;
}

export interface DimensionDelta {
  dimension: string;
  previous: number;
  current: number;
  delta: number;
  regressed: boolean;
}

export interface BenchmarkTrend {
  previous_at: number;
  current_at: number;
  overall_delta: number;
  dimensions: DimensionDelta[];
  regressions: string[];
  regressed: boolean;
}

export interface KnowledgeAtom {
  id: string;
  statement: string;
  kind: string;
  support: number;
  confidence: number;
  evidence: string[];
  version: number;
  status: string;
  created_at: number;
  updated_at: number;
  last_seen: number;
}

export interface CognitionEpisode {
  id: string;
  task: string;
  outcome: string;
  lessons: string[];
  tags: string[];
  success: boolean;
  agent_id: string;
  created_at: number;
}

export interface PlanStep {
  id: string;
  action: string;
  rationale: string;
  depends_on: string[];
  confidence: number;
  evidence: string[];
}

export interface PlanGap {
  goal: string;
  missing: string[];
  rule_id: string;
  confidence: number;
  deeper: PlanGap[];
  explanation: string;
}

export interface DecisionPlan {
  task: string;
  steps: PlanStep[];
  confidence: number;
  warnings: string[];
  gaps: PlanGap[];
  /** Transfer summary behind the ``recall`` step (absent on older payloads). */
  memory?: {
    samples: number;
    success_rate: number;
    sources: string[];
  };
  /** Present when the plan was persisted and can be resumed by id. */
  plan_id?: string;
}

export interface PlanRequest {
  task: string;
  goal?: string;
  facts?: string[];
  rules?: Array<{
    id: string;
    premises: string[];
    conclusion: string;
    confidence?: number;
    explanation?: string;
  }>;
  use_memory?: boolean;
  use_knowledge?: boolean;
  use_causal?: boolean;
  /** Reuse the procedure of the most similar finished plan. */
  use_plans?: boolean;
  /** Persist the plan so a later turn can resume it by ``plan_id``. */
  persist?: boolean;
}

export interface PlanStepOutcome {
  step_id: string;
  status: "done" | "failed" | "skipped";
  note?: string;
}

export interface PlanProgress {
  task: string;
  done: string[];
  failed: string[];
  blocked: string[];
  remaining: string[];
  next_step: string | null;
  confidence: number;
  complete: boolean;
  notes: string[];
}

export interface ReplanResult {
  plan: DecisionPlan;
  reason: string;
  dropped: string[];
  added: string[];
  kept: string[];
  progress: PlanProgress;
  /** Set when the repaired plan was persisted (same id as the original). */
  plan_id?: string;
  repaired_progress?: PlanProgress;
}

/** Response of ``/plan/track`` when the plan was referenced by id. */
export interface StoredPlanTrack {
  plan_id: string;
  plan: DecisionPlan;
  progress: PlanProgress;
  complete: boolean;
}

/** A persisted plan as listed by ``GET /plans``. */
export interface StoredPlanRow {
  id: string;
  plan: DecisionPlan;
  progress: PlanProgress | null;
  complete: boolean;
  created_at: number;
  updated_at: number;
}

export const cognitionApi = {
  getStatus: () => request<CognitionStatus>("/cognition/status"),
  getKnowledge: (limit = 50) =>
    request<{ stats: CognitionStatus["knowledge"]; atoms: KnowledgeAtom[] }>(
      `/cognition/knowledge?limit=${limit}`,
    ),
  getMemory: (limit = 50) =>
    request<{ episodes: CognitionEpisode[] }>(
      `/cognition/memory?limit=${limit}`,
    ),
  getBenchmarks: (limit = 20) =>
    request<{ reports: BenchmarkReport[] }>(
      `/cognition/benchmarks?limit=${limit}`,
    ),
  getBenchmarkTrend: () =>
    request<{ trend: BenchmarkTrend | null }>("/cognition/benchmarks/trend"),
  getPlans: (limit = 20) =>
    request<{ plans: StoredPlanRow[] }>(`/cognition/plans?limit=${limit}`),
  runBenchmark: () =>
    request<BenchmarkReport>("/cognition/benchmark", { method: "POST" }),
  consolidate: () =>
    request<{ delta: Record<string, unknown> | null; pending: number }>(
      "/cognition/consolidate",
      { method: "POST" },
    ),
  plan: (body: PlanRequest) =>
    request<DecisionPlan>("/cognition/plan", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  trackPlan: (body: {
    task?: string;
    steps?: PlanStep[];
    outcomes: PlanStepOutcome[];
    plan_id?: string;
  }) =>
    request<PlanProgress | StoredPlanTrack>("/cognition/plan/track", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  replan: (body: {
    task?: string;
    steps?: PlanStep[];
    outcomes: PlanStepOutcome[];
    lessons?: string[];
    plan_id?: string;
  }) =>
    request<ReplanResult>("/cognition/plan/replan", {
      method: "POST",
      body: JSON.stringify(body),
    }),
};
