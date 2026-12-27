import { request } from "./client";

export interface HappyClawStats {
  agents: number;
  threads: number;
  thread_messages: number;
  providers: number;
  users: number;
  knowledge_bases: number;
  skill_packages: number;
  published_experts: number;
  cron_jobs: number;
  channels: number;
  connectors: number;
  projects: number;
  sessions: number;
  [key: string]: number;
}

export interface HappyClawSource {
  id: string;
  kind: "local" | "docker";
  label: string;
  home: string;
  data_dir: string;
  container: { id: string; name: string; image: string; status: string } | null;
  version: string | null;
  schema_version: number | null;
  readable: boolean;
  is_target: boolean;
  warnings: string[];
  stats: HappyClawStats;
  agents: Array<{ agent_id: string; name: string }>;
  providers: Array<{ name: string; kind: string; base_url: string }>;
  size_bytes: number;
  file_count: number;
}

export interface HappyClawWarning {
  code: string;
  detail?: string;
}

export interface HappyClawTargetSummary {
  home: string;
  has_data: boolean;
  agents: number;
  threads: number;
  users: number;
}

export interface HappyClawScanResult {
  sources: HappyClawSource[];
  warnings: HappyClawWarning[];
  scanned_at: number;
  target: HappyClawTargetSummary;
}

export interface HappyClawAsset {
  name: string;
  size_bytes: number;
  file_count: number;
}

export interface HappyClawSourceDetail {
  source: HappyClawSource;
  assets: HappyClawAsset[];
  target: HappyClawTargetSummary;
  replaces_target: boolean;
  backup: boolean;
  warnings: string[];
}

export interface HappyClawJobStep {
  key: string;
  status: "pending" | "running" | "done" | "failed";
}

export interface HappyClawJobResult {
  source_id: string;
  source_kind: string;
  source_data_dir: string;
  target_home: string;
  backup_dir: string;
  stats: HappyClawStats;
  paths_rewritten: number;
  elapsed_seconds: number;
  restart_recommended?: boolean;
  files?: {
    copied: Array<{ name: string; size_bytes: number; file_count: number }>;
    errors: Array<{ name: string; error: string }>;
  };
}

export interface HappyClawJob {
  job_id: string;
  source_id: string;
  source_label: string;
  source_kind: string;
  status: "queued" | "running" | "succeeded" | "failed";
  stage: string;
  message: string;
  progress: number;
  steps: HappyClawJobStep[];
  started_at: number;
  finished_at: number | null;
  error: { code: string; message: string } | null;
  result: HappyClawJobResult | null;
}

export const happyclawMigrationApi = {
  scan: (path?: string) =>
    request<HappyClawScanResult>(
      path?.trim()
        ? `/migration/happyclaw/sources?path=${encodeURIComponent(path.trim())}`
        : "/migration/happyclaw/sources",
    ),
  detail: (sourceId: string) =>
    request<HappyClawSourceDetail>(
      `/migration/happyclaw/sources/${encodeURIComponent(sourceId)}`,
    ),
  start: (sourceId: string) =>
    request<HappyClawJob>("/migration/happyclaw/jobs", {
      method: "POST",
      json: { source_id: sourceId },
    }),
  job: (jobId: string) =>
    request<HappyClawJob>(`/migration/happyclaw/jobs/${encodeURIComponent(jobId)}`),
  jobs: () => request<HappyClawJob[]>("/migration/happyclaw/jobs"),
};
