import { request, requestUpload, getApiUrl } from "./client";
import type {
  ConnectorInstance,
  DshInstallProgress,
  DshInstallResult,
  DshMarketView,
  DshStatusView,
  DshUninstallResult,
  KnowledgeBase,
  KnowledgeDocument,
  MarketPlugin,
  PluginBackendMode,
  PluginBackendResolution,
  PluginBackendScope,
  PluginInfo,
  PluginUiCapabilities,
  SkillPackage,
  UnifiedPluginRow,
} from "./types";

const enc = encodeURIComponent;

export const skillsApi = {
  list: () => request<SkillPackage[]>("/skill-packages"),
  get: (packageId: string) =>
    request<SkillPackage & { skills: Array<{ slug: string; name: string; description?: string }> }>(
      `/skill-packages/${enc(packageId)}`,
    ),
  create: (body: { name: string; description?: string }) =>
    request<SkillPackage>("/skill-packages", { method: "POST", json: body }),
  update: (packageId: string, body: Record<string, unknown>) =>
    request<SkillPackage>(`/skill-packages/${enc(packageId)}`, {
      method: "PATCH",
      json: body,
    }),
  remove: (packageId: string) =>
    request<void>(`/skill-packages/${enc(packageId)}`, { method: "DELETE" }),
  mounted: (agentId: string) =>
    request<{ package_ids: string[] }>(`/agents/${enc(agentId)}/skill-packages`),
  setMounted: (agentId: string, packageIds: string[]) =>
    request<{ package_ids: string[] }>(`/agents/${enc(agentId)}/skill-packages`, {
      method: "PUT",
      json: { package_ids: packageIds },
    }),
  hubSearch: (query: string) =>
    request<Array<Record<string, unknown>>>(
      `/skill-packages/hub/search?q=${enc(query)}`,
    ),
  hubRankings: () =>
    request<Array<Record<string, unknown>>>("/skill-packages/hub/rankings"),
  installFromHub: (body: { slug: string; name?: string }) =>
    request<SkillPackage>("/skill-packages/from-skillhub", { method: "POST", json: body }),
  agentSkills: async (agentId: string) => {
    try {
      return await request<
        Array<{ slug: string; name: string; description?: string; enabled?: boolean }>
      >(`/agents/${enc(agentId)}/skills`);
    } catch {
      return [];
    }
  },
  toggleAgentSkill: (agentId: string, slug: string, enabled: boolean) =>
    request<unknown>(`/agents/${enc(agentId)}/skills/${enc(slug)}`, {
      method: "PATCH",
      json: { enabled },
    }),
};

export const knowledgeApi = {
  list: () => request<KnowledgeBase[]>("/knowledge-bases"),
  capability: () =>
    request<{ enabled: boolean; embedding_ready?: boolean; ocr_ready?: boolean }>(
      "/knowledge-bases/capability",
    ),
  create: (body: { name: string; description?: string }) =>
    request<KnowledgeBase>("/knowledge-bases", { method: "POST", json: body }),
  update: (kbId: string, body: Record<string, unknown>) =>
    request<KnowledgeBase>(`/knowledge-bases/${enc(kbId)}`, { method: "PATCH", json: body }),
  remove: (kbId: string) =>
    request<void>(`/knowledge-bases/${enc(kbId)}`, { method: "DELETE" }),
  documents: (kbId: string) =>
    request<KnowledgeDocument[]>(`/knowledge-bases/${enc(kbId)}/documents`),
  uploadDocument: (kbId: string, file: File, onProgress?: (percent: number) => void) => {
    const form = new FormData();
    form.append("file", file);
    return requestUpload<KnowledgeDocument>(
      `/knowledge-bases/${enc(kbId)}/documents`,
      form,
      { onProgress },
    );
  },
  deleteDocument: (kbId: string, docId: string) =>
    request<void>(`/knowledge-bases/${enc(kbId)}/documents/${enc(docId)}`, {
      method: "DELETE",
    }),
  reindexDocument: (kbId: string, docId: string) =>
    request<{ ok: boolean }>(
      `/knowledge-bases/${enc(kbId)}/documents/${enc(docId)}/reindex`,
      { method: "POST" },
    ),
  reindexAll: (kbId: string) =>
    request<{ ok: boolean }>(`/knowledge-bases/${enc(kbId)}/reindex`, { method: "POST" }),
  documentChunks: (kbId: string, docId: string) =>
    request<Array<{ index: number; text: string }>>(
      `/knowledge-bases/${enc(kbId)}/documents/${enc(docId)}/chunks`,
    ),
};

export const connectorsApi = {
  catalog: () =>
    request<Array<{ kind: string; name: string; description?: string; icon_url?: string }>>(
      "/connectors/catalog",
    ),
  instances: () => request<ConnectorInstance[]>("/connector-instances"),
  create: (body: { kind: string; name: string; config?: Record<string, unknown> }) =>
    request<ConnectorInstance>("/connector-instances", { method: "POST", json: body }),
  update: (instanceId: string, body: Record<string, unknown>) =>
    request<ConnectorInstance>(`/connector-instances/${enc(instanceId)}`, {
      method: "PATCH",
      json: body,
    }),
  remove: (instanceId: string) =>
    request<void>(`/connector-instances/${enc(instanceId)}`, { method: "DELETE" }),
  test: (instanceId: string) =>
    request<{ ok: boolean; message?: string }>(
      `/connector-instances/${enc(instanceId)}/test`,
      { method: "POST" },
    ),
  customMcp: async () => {
    const raw = await request<{
      servers?: Record<string, { command?: string; url?: string; enabled?: boolean }>;
    }>("/connectors/custom-mcp");
    return Object.entries(raw.servers ?? {}).map(([name, config]) => ({
      name,
      command: config.command,
      url: config.url,
      enabled: config.enabled,
    }));
  },
  saveCustomMcp: (body: Record<string, unknown>) =>
    request<unknown>("/connectors/custom-mcp", { method: "POST", json: body }),
  testCustomMcp: (body: Record<string, unknown>) =>
    request<{ ok: boolean; message?: string }>("/connectors/custom-mcp/test", {
      method: "POST",
      json: body,
    }),
  pendingPairs: () =>
    request<Array<{ request_id: string; device_name?: string; created_at?: number }>>(
      "/connector/pair/pending",
    ),
  approvePair: (requestId: string) =>
    request<{ ok: boolean }>(`/connector/pair/${enc(requestId)}/approve`, {
      method: "POST",
    }),
  rejectPair: (requestId: string) =>
    request<{ ok: boolean }>(`/connector/pair/${enc(requestId)}/reject`, {
      method: "POST",
    }),
  devices: () =>
    request<Array<{ device_id: string; name?: string; last_seen?: number }>>(
      "/connector/devices",
    ),
  revokeDevice: (deviceId: string) =>
    request<void>(`/connector/devices/${enc(deviceId)}`, { method: "DELETE" }),
};

function normalizePlugin(raw: PluginInfo): PluginInfo {
  const id = raw.plugin_id || raw.id || "";
  return { ...raw, plugin_id: id, id };
}

function asPluginList(raw: PluginInfo[] | { plugins?: PluginInfo[] }): PluginInfo[] {
  const rows = Array.isArray(raw) ? raw : (raw.plugins ?? []);
  return rows.map(normalizePlugin);
}

/** Install/upload responses carry ``id``; normalise to the call-site name. */
function asPlugin(raw: PluginInfo): PluginInfo {
  return normalizePlugin(raw);
}

export interface AgentPluginTool {
  plugin_id: string;
  name: string;
  description?: string | null;
  enabled: boolean;
}

export const agentPluginsApi = {
  tools: async (agentId: string) => {
    const raw = await request<{ tools?: AgentPluginTool[] }>(
      `/plugins/agents/${enc(agentId)}/tools`,
    );
    return raw.tools ?? [];
  },
  patch: (agentId: string, plugins: Record<string, unknown>) =>
    request<Record<string, string>>(`/plugins/agents/${enc(agentId)}/tools`, {
      method: "PATCH",
      json: { plugins },
    }),
};

function dshPageQuery(params?: { q?: string; page?: number; pageSize?: number }): string {
  const search = new URLSearchParams();
  const query = params?.q?.trim();
  if (query) search.set("q", query);
  if (params?.page && params.page > 1) search.set("page", String(params.page));
  if (params?.pageSize) search.set("page_size", String(params.pageSize));
  const suffix = search.toString();
  return suffix ? `?${suffix}` : "";
}

export const pluginsApi = {
  list: async () =>
    asPluginList(await request<PluginInfo[] | { plugins?: PluginInfo[] }>("/plugins")),
  /** Unified view: HappyClaw host plugins merged with DSH-market bundles. */
  unified: async (agentId?: string) => {
    const suffix = agentId ? `?agent_id=${enc(agentId)}` : "";
    const raw = await request<
      { backend?: PluginBackendResolution; plugins?: UnifiedPluginRow[] } | UnifiedPluginRow[]
    >(`/plugins/unified${suffix}`);
    const plugins = Array.isArray(raw) ? raw : (raw.plugins ?? []);
    return {
      backend: Array.isArray(raw) ? undefined : raw.backend,
      plugins: plugins.map(normalizePlugin) as UnifiedPluginRow[],
    };
  },
  market: async () =>
    asPluginList(await request<PluginInfo[] | { plugins?: PluginInfo[] }>("/plugins/market")),
  listMarket: async () =>
    asPluginList(
      await request<MarketPlugin[] | { plugins?: MarketPlugin[] }>("/plugins/market"),
    ) as MarketPlugin[],
  uiCapabilities: () => request<PluginUiCapabilities>("/plugins/ui/capabilities"),
  install: (body: { url: string }) =>
    request<PluginInfo>("/plugins/install", { method: "POST", json: body }).then(asPlugin),
  installBundled: (pluginId: string, force = false) =>
    request<PluginInfo>(
      `/plugins/market/bundled/${enc(pluginId)}/install${force ? "?force=true" : ""}`,
      { method: "POST" },
    ).then(asPlugin),
  installFromMarket: (pluginId: string, version?: string) =>
    request<PluginInfo>(
      `/plugins/market/${enc(pluginId)}/install${version ? `?version=${enc(version)}` : ""}`,
      { method: "POST" },
    ).then(asPlugin),
  upload: (file: File, force = false) => {
    const form = new FormData();
    form.append("file", file);
    if (force) form.append("force", "true");
    return requestUpload<PluginInfo>("/plugins/upload", form).then(asPlugin);
  },
  update: (pluginId: string, body: Record<string, unknown>) =>
    request<PluginInfo>(`/plugins/${enc(pluginId)}`, { method: "PATCH", json: body }),
  setEnabled: (pluginId: string, enabled: boolean) =>
    request<PluginInfo>(`/plugins/${enc(pluginId)}`, {
      method: "PATCH",
      json: { enabled },
    }).then(normalizePlugin),
  setVisibility: (
    pluginId: string,
    body: { visibility: "all" | "groups"; group_ids?: string[] },
  ) =>
    request<PluginInfo>(`/plugins/${enc(pluginId)}`, { method: "PATCH", json: body }).then(
      normalizePlugin,
    ),
  remove: (pluginId: string) =>
    request<{ status?: string; id?: string } | void>(`/plugins/${enc(pluginId)}`, {
      method: "DELETE",
    }),
  uninstall: (pluginId: string) =>
    request<{ status?: string; id?: string } | void>(`/plugins/${enc(pluginId)}`, {
      method: "DELETE",
    }),
  reload: () =>
    request<{ ok?: boolean; status?: string }>("/plugins/reload", { method: "POST" }),
  backend: () => request<PluginBackendResolution>("/plugins/backend"),
  getBackend: (params: { agent_id?: string; thread_id?: string; project_id?: string } = {}) => {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(params)) {
      if (value) query.set(key, value);
    }
    const suffix = query.toString();
    return request<PluginBackendResolution>(`/plugins/backend${suffix ? `?${suffix}` : ""}`);
  },
  setBackend: (body: {
    scope: PluginBackendScope;
    scope_id?: string | null;
    mode: PluginBackendMode | null;
  }) => request<PluginBackendResolution>("/plugins/backend", { method: "PUT", json: body }),
  setBackendRaw: (backend: string) =>
    request<{ backend: string }>("/plugins/backend", { method: "PUT", json: { backend } }),
  dshRuntime: () => request<PluginBackendResolution["dsh_runtime"]>("/plugins/dsh/runtime"),
  getDshRuntime: () => request<PluginBackendResolution["dsh_runtime"]>("/plugins/dsh/runtime"),
  setDshRuntime: (enabled: boolean | null) =>
    request<PluginBackendResolution["dsh_runtime"]>("/plugins/dsh/runtime", {
      method: "PUT",
      json: { enabled },
    }),
  /* ---- DSH market ------------------------------------------------------- */
  listDshMarket: (params?: { q?: string; page?: number; pageSize?: number }) =>
    request<DshMarketView>(`/plugins/market/dsh${dshPageQuery(params)}`),
  refreshDshMarket: (params?: { q?: string; page?: number; pageSize?: number }) =>
    request<DshMarketView>(`/plugins/market/dsh/refresh${dshPageQuery(params)}`, {
      method: "POST",
    }),
  dshStatus: (probe = false) =>
    request<DshStatusView>(`/plugins/dsh/status${probe ? "?probe=true" : ""}`),
  dshInstallProgress: (pluginId: string) =>
    request<{ plugin_id: string; progress: DshInstallProgress | null }>(
      `/plugins/dsh/progress?plugin_id=${enc(pluginId)}`,
    ),
  addDshSource: (url: string) =>
    request<{ sources: string[] }>("/plugins/market/dsh/sources", {
      method: "POST",
      json: { url },
    }),
  removeDshSource: (url: string) =>
    request<{ sources: string[] }>(`/plugins/market/dsh/sources?url=${enc(url)}`, {
      method: "DELETE",
    }),
  installDsh: (pluginId: string, version?: string, force = false) => {
    const params = new URLSearchParams({ plugin_id: pluginId });
    if (version) params.set("version", version);
    if (force) params.set("force", "true");
    return request<DshInstallResult>(`/plugins/market/dsh/install?${params.toString()}`, {
      method: "POST",
    });
  },
  upgradeDsh: (pluginId: string, version?: string) => {
    const params = new URLSearchParams({ plugin_id: pluginId });
    if (version) params.set("version", version);
    return request<DshInstallResult>(`/plugins/market/dsh/upgrade?${params.toString()}`, {
      method: "POST",
    });
  },
  uninstallDsh: (pluginId: string, version?: string) => {
    const params = new URLSearchParams({ plugin_id: pluginId });
    if (version) params.set("version", version);
    return request<DshUninstallResult>(`/plugins/market/dsh/plugin?${params.toString()}`, {
      method: "DELETE",
    });
  },
  /* ---- plugin UI invoke / data ------------------------------------------ */
  invokeTool: <T = unknown>(
    pluginId: string,
    toolName: string,
    args?: Record<string, unknown>,
  ) =>
    request<{ ok: boolean; data?: T; code?: string; message?: string }>(
      `/plugins/${enc(pluginId)}/tools/${enc(toolName)}`,
      { method: "POST", json: args ?? {} },
    ),
  invokeToolUpload: <T = unknown>(pluginId: string, toolName: string, form: FormData) =>
    requestUpload<{ ok: boolean; data?: T; code?: string; message?: string }>(
      `/plugins/${enc(pluginId)}/tools/${enc(toolName)}`,
      form,
    ),
  dataUrl: (pluginId: string, path: string) =>
    getApiUrl(`/plugins/${enc(pluginId)}/data/${path.replace(/^\/+/, "")}`),
};
