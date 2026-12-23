import { request } from "./client";
import type { Provider, ResolvedModel } from "./types";

const enc = encodeURIComponent;

export interface FetchedModel {
  id: string;
  name?: string;
  context_window?: number | null;
  max_input_tokens?: number | null;
  max_output_tokens?: number | null;
  reasoning?: boolean;
  reasoning_config?: {
    supported?: boolean;
    efforts?: string[];
    default_effort?: string;
  } | null;
}

export interface FetchModelsResult {
  ok?: boolean;
  models: FetchedModel[];
  error?: string;
}

export interface ProviderPreset {
  id: string;
  name: string;
  kind: string;
  base_url?: string | null;
  models?: Array<string | Record<string, unknown>>;
  description?: string | null;
}

export interface ProviderDraft {
  name: string;
  kind: string;
  base_url?: string | null;
  api_key?: string | null;
  models?: Array<string | Record<string, unknown>>;
  enabled?: boolean;
}

export const modelsApi = {
  list: () => request<Provider[]>("/providers"),
  presets: () => request<ProviderPreset[]>("/providers/presets"),
  resolved: () => request<ResolvedModel[]>("/providers/resolved"),
  activeModel: async (): Promise<{
    provider_name: string;
    model: string;
  } | null> => {
    const raw = await request<{ provider_name?: string; model?: string }>(
      "/providers/active-model",
    );
    if (!raw.model) return null;
    return { provider_name: raw.provider_name ?? "", model: raw.model };
  },
  setActiveModel: (body: { provider_name: string; model: string }) =>
    request<{ provider_name: string; model: string }>(
      "/providers/active-model",
      {
        method: "PUT",
        json: body,
      },
    ),

  adminList: () => request<Provider[]>("/admin/providers"),
  create: (body: ProviderDraft) =>
    request<Provider>("/admin/providers", { method: "POST", json: body }),
  update: (providerId: string, body: Partial<ProviderDraft>) =>
    request<Provider>(`/admin/providers/${enc(providerId)}`, {
      method: "PATCH",
      json: body,
    }),
  remove: (providerId: string) =>
    request<void>(`/admin/providers/${enc(providerId)}`, { method: "DELETE" }),
  test: (providerId: string) =>
    request<{ ok: boolean; message?: string; latency_ms?: number }>(
      `/admin/providers/${enc(providerId)}/test`,
      { method: "POST" },
    ),
  testDraft: (body: ProviderDraft) =>
    request<{ ok: boolean; message?: string; latency_ms?: number }>(
      "/admin/providers/test-draft",
      { method: "POST", json: body },
    ),
  fetchModels: (body: ProviderDraft) =>
    request<FetchModelsResult>("/admin/providers/fetch-models", {
      method: "POST",
      json: body,
    }),

  ollamaList: () =>
    request<{ models: Array<{ name: string; size?: number }> }>(
      "/ollama-models",
    ),
  ollamaService: () =>
    request<{ running: boolean; base_url?: string | null }>(
      "/ollama-models/service",
    ),
  ollamaDownload: (name: string) =>
    request<{ task_id: string }>("/ollama-models/download", {
      method: "POST",
      json: { name },
    }),
  ollamaDownloadStatus: (taskId: string) =>
    request<{ status: string; percent?: number; error?: string | null }>(
      `/ollama-models/download/${enc(taskId)}`,
    ),

  embeddingConfig: () =>
    request<{ provider: string; model: string; options?: string[] }>(
      "/embedding/config",
    ),
  embeddingModels: () => request<{ models: string[] }>("/embedding/models"),
  applyEmbedding: (body: { provider: string; model: string }) =>
    request<unknown>("/embedding/apply", { method: "POST", json: body }),
};
