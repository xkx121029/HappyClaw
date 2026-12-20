import { request } from "./client";

const enc = encodeURIComponent;

/* ---- voice ------------------------------------------------------------- */
export interface VoiceProvider {
  id: number;
  name: string;
  kind: string;
  capability: string;
  base_url?: string | null;
  api_key?: string | null;
  note?: string | null;
  enabled: boolean;
}

export interface VoiceActive {
  stt?: string | null;
  tts?: string | null;
  stt_realtime?: boolean;
}

export const voiceApi = {
  list: () => request<VoiceProvider[]>("/admin/voice/providers"),
  create: (body: {
    name: string;
    kind: string;
    capability: string;
    base_url?: string;
    api_key?: string;
  }) => request<VoiceProvider>("/admin/voice/providers", { method: "POST", json: body }),
  update: (id: number, body: Record<string, unknown>) =>
    request<VoiceProvider>(`/admin/voice/providers/${id}`, { method: "PATCH", json: body }),
  remove: (id: number) =>
    request<void>(`/admin/voice/providers/${id}`, { method: "DELETE" }),
  test: (id: number, mode: "stt" | "tts" = "tts") =>
    request<{ ok: boolean; error?: string }>(`/admin/voice/providers/${id}/test`, {
      method: "POST",
      json: { mode },
    }),
  active: () => request<VoiceActive>("/voice/active"),
  setActive: (body: { stt?: string | null; tts?: string | null }) =>
    request<VoiceActive>("/voice/active", { method: "PUT", json: body }),
  presets: () => request<Array<Record<string, unknown>>>("/voice/presets"),
};

/* ---- search ------------------------------------------------------------ */
export interface SearchStatus {
  source?: string;
  effective?: string;
  providers?: Array<{ id: string; name?: string; configured?: boolean }>;
  [key: string]: unknown;
}

export const searchApi = {
  status: () => request<SearchStatus>("/search/status"),
  happyStatus: () => request<Record<string, unknown>>("/search/happy/status"),
  source: () =>
    request<{ effective: string; stored: string | null; env: string | null }>(
      "/settings/search-source",
    ),
  putSource: (source: string) =>
    request<{ effective: string }>("/settings/search-source", {
      method: "PUT",
      json: { source },
    }),
  test: (providerId: string, apiKey?: string) =>
    request<{ ok: boolean; message?: string }>(
      `/search/${enc(providerId)}/test`,
      { method: "POST", json: apiKey ? { api_key: apiKey } : {} },
    ),
};

/* ---- media generation -------------------------------------------------- */
export interface MediaProvider {
  id: string;
  provider: string;
  display_name: string;
  enabled: boolean;
  base_url: string;
  image_enabled: boolean;
  video_enabled: boolean;
  image_model: string;
  video_model: string;
  api_key_set?: boolean;
}

export interface MediaSettings {
  enabled: boolean;
  providers: MediaProvider[];
  default_image_provider: string | null;
  default_video_provider: string | null;
  configured: boolean;
}

export interface MediaPreset {
  provider: string;
  display_name: string;
  base_url: string;
  image_models: string[];
  video_models: string[];
}

export const mediaApi = {
  get: () => request<MediaSettings>("/media-generation"),
  put: (body: MediaSettings) =>
    request<MediaSettings>("/media-generation", { method: "PUT", json: body }),
  presets: () => request<MediaPreset[]>("/media-generation/presets"),
  test: (body: { kind: "credentials" | "image" | "video"; provider: MediaProvider }) =>
    request<{ ok: boolean; error?: string | null }>("/media-generation/test", {
      method: "POST",
      json: body,
    }),
};

/* ---- local ONNX embedding --------------------------------------------- */
export interface OnnxCatalogItem {
  name: string;
  display_name?: string;
  size_bytes?: number;
  downloaded?: boolean;
  [key: string]: unknown;
}

export const onnxApi = {
  catalog: () => request<OnnxCatalogItem[]>("/onnx-models/catalog"),
  status: () => request<Record<string, unknown>>("/onnx-models/status"),
  config: (body: Record<string, unknown>) =>
    request<Record<string, unknown>>("/onnx-models/config", { method: "PUT", json: body }),
  download: (body: { model: string }) =>
    request<{ ok: boolean }>("/onnx-models/download", { method: "POST", json: body }),
  test: (body: { model: string }) =>
    request<{ ok: boolean; message?: string }>("/onnx-models/test", {
      method: "POST",
      json: body,
    }),
};
