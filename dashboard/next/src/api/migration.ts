import { request } from "./client";

export interface OctopStats {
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

export interface OctopSource {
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
  stats: OctopStats;
  agents: Array<{ agent_id: string; name: string }>;
  providers: Array<{ name: string; kind: string; base_url: string }>;
  size_bytes: number;
  file_count: number;
}

export interface OctopWarning {
  code: string;
  detail?: string;
}

export interface OctopTargetSummary {
  home: string;
  has_data: boolean;
  agents: number;
  threads: number;
  users: number;
}

export interface OctopScanResult {
  sources: OctopSource[];
  warnings: OctopWarning[];
  scanned_at: number;
  target: OctopTargetSummary;
}

export interface OctopAsset {
  name: string;
  size_bytes: number;
  file_count: number;
}

export interface OctopSourceDetail {
  source: OctopSource;
  assets: OctopAsset[];
  target: OctopTargetSummary;
  replaces_target: boolean;
  backup: boolean;
  warnings: string[];
}

export interface OctopJobStep {
  key: string;
  status: "pending" | "running" | "done" | "failed";
}

export interface OctopJobResult {
  source_id: string;
  source_kind: string;
  source_data_dir: string;
  target_home: string;
  backup_dir: string;
  stats: OctopStats;
  paths_rewritten: number;
  elapsed_seconds: number;
  restart_recommended?: boolean;
  files?: {
    copied: Array<{ name: string; size_bytes: number; file_count: number }>;
    errors: Array<{ name: string; error: string }>;
  };
}

export interface OctopJob {
  job_id: string;
  source_id: string;
  source_label: string;
  source_kind: string;
  status: "queued" | "running" | "succeeded" | "failed";
  stage: string;
  message: string;
  progress: number;
  steps: OctopJobStep[];
  started_at: number;
  finished_at: number | null;
  error: { code: string; message: string } | null;
  result: OctopJobResult | null;
}

export const octopMigrationApi = {
  scan: (path?: string) =>
    request<OctopScanResult>(
      path?.trim()
        ? `/migration/octop/sources?path=${encodeURIComponent(path.trim())}`
        : "/migration/octop/sources",
    ),
  detail: (sourceId: string) =>
    request<OctopSourceDetail>(
      `/migration/octop/sources/${encodeURIComponent(sourceId)}`,
    ),
  start: (sourceId: string) =>
    request<OctopJob>("/migration/octop/jobs", {
      method: "POST",
      json: { source_id: sourceId },
    }),
  job: (jobId: string) =>
    request<OctopJob>(`/migration/octop/jobs/${encodeURIComponent(jobId)}`),
  jobs: () => request<OctopJob[]>("/migration/octop/jobs"),
};
