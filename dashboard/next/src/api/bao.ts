/**
 * Bao API — routing, planning, dispatch ledger, conversation memory and
 * identity settings. Field names mirror the FastAPI `/api/bao/*` routes.
 */
import { request } from "./client";
import type { BaoTask } from "./types";

const enc = encodeURIComponent;

export type BaoScope = "global" | "project";
export type BaoTaskStatus = "running" | "awaiting" | "done" | "failed";
export type BaoRunStatus =
  | "planning"
  | "running"
  | "awaiting"
  | "done"
  | "failed"
  | "archived";

export interface BaoCapability {
  domains: string[];
  tools: string[];
  skills: string[];
  model_tier: "cheap" | "standard" | "strong";
  io: Record<string, unknown>;
}

export interface BaoAgentRef {
  agent_id: string;
  name: string;
  state: string;
  last_error?: string | null;
  model_ready: boolean;
  direct_dispatchable?: boolean;
  direct_dispatch_hint?: "team_member" | null;
  team_name?: string | null;
  kind?: string;
  visibility?: "library" | "run";
  capabilities?: BaoCapability;
  capability_summary?: string;
  project_key?: string;
  project_name?: string;
}

export interface BaoSessionRef {
  agent_id: string;
  agent_name: string;
  thread_id: string;
  title: string | null;
  last_active: number;
  created_at?: number;
  turn_active: boolean;
  awaiting_user: boolean;
  contributed?: boolean;
}

export interface BaoProject {
  key: string;
  name: string;
  is_default: boolean;
  workspace_dir: string;
  agents: BaoAgentRef[];
  sessions: BaoSessionRef[];
  running_agents: number;
  active_turns: number;
  awaiting_user: number;
  failed_agents: number;
}

export interface BaoRun {
  run_id: string;
  scope: BaoScope;
  project_id?: string | null;
  project_key?: string | null;
  requirement: string;
  mode: "single" | "team";
  status: BaoRunStatus;
  result_text?: string | null;
  error_text?: string | null;
  created_at: number;
  updated_at: number;
  completed_at?: number | null;
  acknowledged_at?: number | null;
  plan?: BaoPlan | Record<string, unknown>;
}

export interface BaoOverview {
  updated_at?: number;
  projects: BaoProject[];
  runs?: BaoRun[];
  unread_runs?: number;
  totals: {
    projects: number;
    agents: number;
    running_agents: number;
    active_turns: number;
    awaiting_user: number;
    failed_agents: number;
    runs?: number;
    unread_runs?: number;
  };
}

export interface BaoPlanMember {
  agent_id: string;
  name: string;
  role: string;
  reason: string;
  score: number;
}

export interface BaoPlanCandidate {
  agent_id: string;
  name: string;
  score: number;
  reasons: string[];
  capabilities?: BaoCapability;
  summary?: string;
  state?: string;
  model_ready?: boolean;
}

export interface BaoPlan {
  mode: "single" | "team";
  members: BaoPlanMember[];
  confidence: number;
  reason: string;
  domains: string[];
  needs_target: boolean;
  candidates: BaoPlanCandidate[];
  generated: {
    name: string;
    description: string;
    template_name?: string | null;
    default_model?: string | null;
    capabilities?: BaoCapability;
    visibility?: "run";
    origin?: "generated";
  } | null;
}

export interface BaoRouteDecision {
  decided: boolean;
  needs_target: boolean;
  reason: { code: string; params: Record<string, string | number> };
  project?: { key: string; name: string; is_default: boolean };
  agent?: BaoAgentRef;
  thread?: BaoSessionRef | null;
  create_thread?: boolean;
  direct_dispatchable?: boolean;
  blocked?: "team_member";
  model_attempt?: { tried: boolean; code: string; detail: string };
  candidates?: {
    projects: Array<{ key: string; name: string; is_default: boolean }>;
    agents: BaoAgentRef[];
    sessions: BaoSessionRef[];
  };
}

export interface BaoDispatchResult {
  dispatched: true;
  created: boolean;
  agent_id: string;
  agent_name: string;
  thread_id: string;
  session_title: string | null;
  project_key: string;
  project_name: string;
  dispatched_at: number;
  task_id: string;
  task: BaoTask;
}

export interface BaoChatMessage {
  id: string;
  role: "user" | "bao";
  text: string;
  intent: string;
  refs: Record<string, unknown>;
  task_id: string | null;
  created_at: number;
}

export interface BaoSettings {
  name: string;
  proactive_muted: boolean;
  identity_set: boolean;
  onboarding_done: boolean;
  shape: string;
  color: string;
  body_color: string | null;
  eye_color: string | null;
  follow_theme: boolean;
}

export interface BaoChatResponse {
  intent: string;
  reply_code: string;
  reply_params: Record<string, string | number>;
  reply_text: string;
  messages: BaoChatMessage[];
  task: BaoTask | null;
  settings?: BaoSettings;
  needs_target?: boolean;
  candidates?: BaoRouteDecision["candidates"];
  decision?: BaoRouteDecision;
  tasks?: BaoTask[];
  dispatch?: BaoDispatchResult;
}

export interface BaoTasksResponse {
  updated_at?: number;
  tasks: BaoTask[];
  retention?: { max_per_user: number; max_age_days: number };
}

export interface BaoChatHistory {
  updated_at?: number;
  messages: BaoChatMessage[];
  settings?: BaoSettings;
}

export const baoApi = {
  overview: (sessionLimit = 20, projectKey?: string | null) => {
    const params = new URLSearchParams({ session_limit: String(sessionLimit) });
    if (projectKey) params.set("project", projectKey);
    return request<BaoOverview>(`/bao/overview?${params.toString()}`);
  },

  route: (body: {
    text: string;
    scope: BaoScope;
    project_key?: string | null;
  }) =>
    request<BaoRouteDecision>("/bao/route", { method: "POST", json: body }),

  /** `thread_id: null` asks the backend to create a fresh conversation. */
  dispatch: (body: {
    agent_id: string;
    thread_id?: string | null;
    text: string;
    route_reason?: { code: string; params: Record<string, string | number> };
    source?: string;
    run_id?: string | null;
  }) =>
    request<BaoDispatchResult>("/bao/dispatch", {
      method: "POST",
      json: { source: "bao", ...body },
    }),

  plan: (body: {
    text: string;
    scope: BaoScope;
    project_key?: string | null;
    allow_generated?: boolean;
  }) =>
    request<{ plan: BaoPlan; updated_at?: number }>("/bao/plan", {
      method: "POST",
      json: { allow_generated: true, ...body },
    }),

  createRun: (body: {
    text: string;
    scope: BaoScope;
    project_key?: string | null;
    agent_id?: string | null;
    thread_id?: string | null;
    plan?: BaoPlan | Record<string, unknown> | null;
    generated?: BaoPlan["generated"];
  }) =>
    request<{ run: BaoRun; dispatch: BaoDispatchResult }>("/bao/runs", {
      method: "POST",
      json: body,
    }),

  createTeamFromPlan: (body: {
    text: string;
    scope: BaoScope;
    project_key?: string | null;
    name?: string | null;
    members: BaoPlanMember[];
    status?: "ephemeral" | "saved";
    plan?: BaoPlan | Record<string, unknown> | null;
  }) =>
    request<{ run: BaoRun; team: unknown; dispatch: BaoDispatchResult }>(
      "/bao/teams/from-plan",
      { method: "POST", json: { status: "ephemeral", ...body } },
    ),

  runs: (limit = 50, ack = true) =>
    request<{ updated_at?: number; runs: BaoRun[]; unread?: number }>(
      `/bao/runs?limit=${limit}&ack=${ack}`,
    ),

  ackRuns: (ids: string[]) =>
    request<{ ok: boolean; acknowledged: number }>("/bao/runs/ack", {
      method: "POST",
      json: { ids },
    }),

  /** `ack=false` keeps the unread counters used by the Home inbox. */
  tasks: (params: { limit?: number; ack?: boolean } = {}) => {
    const search = new URLSearchParams();
    search.set("limit", String(params.limit ?? 50));
    if (params.ack === false) search.set("ack", "false");
    return request<BaoTasksResponse>(`/bao/tasks?${search.toString()}`);
  },

  ackTasks: (ids: string[]) =>
    request<{ ok: boolean; acknowledged?: number }>("/bao/tasks/ack", {
      method: "POST",
      json: { ids },
    }),

  importTasks: (tasks: unknown[]) =>
    request<{ imported: number; skipped: number }>("/bao/tasks/import", {
      method: "POST",
      json: { tasks },
    }),

  chatHistory: (limit = 100) =>
    request<BaoChatHistory>(`/bao/chat?limit=${enc(String(limit))}`),

  chat: (body: {
    text: string;
    scope?: BaoScope;
    project_key?: string | null;
    agent_id?: string | null;
    thread_id?: string | null;
  }) =>
    request<BaoChatResponse>("/bao/chat", { method: "POST", json: body }),

  settings: () => request<BaoSettings>("/bao/settings"),

  updateSettings: (patch: Partial<BaoSettings>) =>
    request<BaoSettings>("/bao/settings", { method: "PATCH", json: patch }),
};
