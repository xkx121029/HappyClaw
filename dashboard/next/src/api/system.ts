import { request, requestUpload } from "./client";
import type { HealthInfo, RuntimeActivity } from "./types";

const enc = encodeURIComponent;

export interface UpdateStatus {
  current_version?: string;
  latest_version?: string | null;
  update_available?: boolean;
  channel?: string | null;
  checked_at?: number | null;
  error?: string | null;
}

export interface UpdateProgress {
  phase?: string;
  percent?: number;
  message?: string | null;
  running?: boolean;
}

export interface EnvVar {
  key: string;
  value: string;
  masked?: boolean;
  updated_at?: number | null;
}

export interface BackupArchive {
  filename: string;
  size: number;
  created_at: number;
  kind?: string | null;
}

export interface SecurityPolicy {
  hitl?: { enabled?: boolean; tools?: string; allowed_decisions?: string[] };
  filesystem?: { enabled?: boolean; rules?: unknown[] };
  pii?: { enabled?: boolean; strategy?: string; surfaces?: string[] };
  skill_scan?: { mode?: string };
  tool_guard?: { enabled?: boolean; mode?: string };
  [key: string]: unknown;
}

export const systemApi = {
  health: () => request<HealthInfo>("/health"),
  version: () => request<{ version: string; commit?: string }>("/version"),
  activity: () => request<RuntimeActivity>("/runtime/activity"),
  overview: () => request<Record<string, unknown>>("/admin/overview"),
  auditLog: (limit = 100) =>
    request<Array<Record<string, unknown>>>(`/admin/audit-log?limit=${limit}`),
  metrics: () => request<Record<string, unknown>>("/admin/metrics"),

  updateStatus: async (): Promise<UpdateStatus> => {
    const raw = await request<{
      current_version?: string;
      latest_version?: string | null;
      has_update?: boolean;
      channel?: string | null;
      checked_at?: number | null;
      error?: string | null;
    }>("/update/status");
    return {
      current_version: raw.current_version,
      latest_version: raw.latest_version,
      update_available: Boolean(raw.has_update),
      channel: raw.channel,
      checked_at: raw.checked_at,
      error: raw.error,
    };
  },
  checkUpdate: async (): Promise<UpdateStatus> => {
    const raw = await request<{
      current_version?: string;
      latest_version?: string | null;
      has_update?: boolean;
      error?: string | null;
    }>("/update/check", { method: "POST" });
    return {
      current_version: raw.current_version,
      latest_version: raw.latest_version,
      update_available: Boolean(raw.has_update),
      error: raw.error,
    };
  },
  upgrade: () => request<{ started: boolean }>("/update/upgrade", { method: "POST" }),
  updateProgress: () => request<UpdateProgress>("/update/progress"),
  restart: () => request<{ ok: boolean }>("/update/restart", { method: "POST" }),
  updateSettings: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/update/settings", { method: "PATCH", json: body }),

  envs: () => request<EnvVar[]>("/envs"),
  putEnv: (key: string, value: string) =>
    request<EnvVar>(`/envs/${enc(key)}`, { method: "PUT", json: { value } }),
  deleteEnv: (key: string) => request<void>(`/envs/${enc(key)}`, { method: "DELETE" }),

  preferences: () => request<Record<string, unknown>>("/preferences"),
  patchPreferences: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/preferences", { method: "PATCH", json: body }),

  security: () => request<SecurityPolicy>("/admin/security"),
  putSecurity: (body: SecurityPolicy) =>
    request<SecurityPolicy>("/admin/security", { method: "PUT", json: body }),
  guardRules: async () => {
    const raw = await request<{
      rules?: Array<{
        id: string;
        tools?: string[];
        category?: string;
        severity?: string;
        description?: string;
        patterns?: string[];
      }>;
    }>("/admin/security/tool-guard/rules");
    return (raw.rules ?? []).map((rule) => ({
      id: rule.id,
      pattern: (rule.patterns ?? []).join(" | "),
      action: rule.severity ?? "warn",
      note: rule.description,
    }));
  },
  guardRulesRaw: async () => {
    const raw = await request<{ path?: string; content?: string }>(
      "/admin/security/tool-guard/rules/raw",
    );
    return { yaml: raw.content ?? "" };
  },
  putGuardRulesRaw: (yaml: string) =>
    request<{ ok?: boolean; rule_count?: number }>(
      "/admin/security/tool-guard/rules/raw",
      { method: "PUT", json: { content: yaml } },
    ),
  resetGuardRules: () =>
    request<{ ok: boolean }>("/admin/security/tool-guard/rules/reset", { method: "POST" }),
  securityDefaults: () => request<Record<string, unknown>>("/admin/security/defaults"),

  backups: async () => {
    const raw = await request<{ dir?: string; items?: BackupArchive[] }>(
      "/admin/backup/list",
    );
    return raw.items ?? [];
  },
  backupStatus: () =>
    request<{ busy: boolean; kind?: string | null; percent?: number }>("/admin/backup/status"),
  createBackup: () =>
    request<{ filename: string }>("/admin/backup/create", { method: "POST" }),
  autoBackup: () => request<Record<string, unknown>>("/admin/backup/auto"),
  putAutoBackup: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/admin/backup/auto", { method: "PUT", json: body }),
  runAutoBackup: () =>
    request<{ filename?: string }>("/admin/backup/auto/run", { method: "POST" }),
  restoreBackup: (filename: string) =>
    request<{ ok: boolean }>(`/admin/backup/files/${enc(filename)}/restore`, {
      method: "POST",
    }),
  deleteBackup: (filename: string) =>
    request<void>(`/admin/backup/files/${enc(filename)}`, { method: "DELETE" }),
  importBackup: (file: File) => {
    const form = new FormData();
    form.append("file", file);
    return requestUpload<{ filename: string }>("/admin/backup/import", form);
  },

  timezone: () => request<{ timezone: string }>("/settings/timezone"),
  uploadSettings: () =>
    request<{ max_upload_mb: number; max_upload_bytes: number }>("/settings/upload"),
  hitlSettings: () =>
    request<{ enabled: boolean; tool_guard_require_approval: boolean; show_approval_ui: boolean }>(
      "/settings/hitl",
    ),
  searchSource: () =>
    request<{ effective: string; stored: string | null; env: string | null }>(
      "/settings/search-source",
    ),
  putSearchSource: (source: string) =>
    request<{ effective: string }>("/settings/search-source", {
      method: "PUT",
      json: { source },
    }),
  searchStatus: () => request<Record<string, unknown>>("/search/status"),
};
