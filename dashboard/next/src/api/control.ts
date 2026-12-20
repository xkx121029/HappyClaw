import { request } from "./client";
import type {
  AcpRunner,
  BridgeConnection,
  DeviceLinkStatus,
  PhoneAccessState,
} from "./types";

const enc = encodeURIComponent;

export const phoneAccessApi = {
  get: () => request<PhoneAccessState>("/phone-access"),
  set: (enabled: boolean) =>
    request<PhoneAccessState>("/phone-access", { method: "PUT", json: { enabled } }),
  rotateToken: () =>
    request<PhoneAccessState>("/phone-access/token", { method: "POST" }),
};

export const deviceLinkApi = {
  status: async (): Promise<DeviceLinkStatus> => {
    const raw = await request<{
      status?: string;
      host?: string;
      port?: number;
      device_name?: string | null;
      last_heartbeat_at?: number | null;
    }>("/device-link/status");
    const status = raw.status ?? "idle";
    return {
      paired: status !== "idle",
      connected: status === "connected",
      device_name: raw.device_name ?? null,
      last_seen: raw.last_heartbeat_at ?? null,
      address: raw.host ? `${raw.host}${raw.port ? `:${raw.port}` : ""}` : null,
    };
  },
  today: () => request<Record<string, unknown>>("/device-link/today"),
  commands: async () => {
    const raw = await request<{ commands?: Array<Record<string, unknown>> }>(
      "/device-link/commands",
    );
    return raw.commands ?? [];
  },
  pair: (body: { host: string; port: number; code: string; client_name?: string }) =>
    request<{ ok: boolean }>("/device-link/pair", { method: "POST", json: body }),
  connect: (body: { host?: string; port?: number } = {}) =>
    request<{ ok: boolean }>("/device-link/connect", { method: "POST", json: body }),
  disconnect: () =>
    request<{ ok: boolean }>("/device-link/disconnect", { method: "POST" }),
  command: (body: {
    name: string;
    params?: Record<string, unknown>;
    command_id?: string;
    timeout_ms?: number;
  }) =>
    request<{ ok: boolean; result?: unknown }>("/device-link/command", {
      method: "POST",
      json: body,
    }),
};

export const bridgeApi = {
  list: () => request<BridgeConnection[]>("/bridge/connections"),
  probe: (body: { address: string; password?: string }) =>
    request<{ ok: boolean; agents?: Array<{ agent_id: string; name: string }>; message?: string }>(
      "/bridge/probe",
      { method: "POST", json: body },
    ),
  create: (body: { address: string; password?: string; display_name?: string }) =>
    request<BridgeConnection>("/bridge/connections", { method: "POST", json: body }),
  connect: (connectionId: string) =>
    request<{ ok: boolean }>(`/bridge/connections/${enc(connectionId)}/connect`, {
      method: "POST",
    }),
  disconnect: (connectionId: string) =>
    request<{ ok: boolean }>(`/bridge/connections/${enc(connectionId)}/disconnect`, {
      method: "POST",
    }),
  remove: (connectionId: string) =>
    request<void>(`/bridge/connections/${enc(connectionId)}`, { method: "DELETE" }),
  agents: (connectionId: string) =>
    request<Array<{ agent_id: string; name: string; state?: string }>>(
      `/bridge/connections/${enc(connectionId)}/agents`,
    ),
};

interface AcpRunnerConfig {
  enabled?: boolean;
  command?: string;
  args?: string[];
  description?: string | null;
}

function normalizeRunners(raw: Record<string, AcpRunnerConfig> | undefined): AcpRunner[] {
  if (!raw) return [];
  return Object.entries(raw).map(([runner, config]) => ({
    runner,
    name: runner,
    installed: Boolean(config.enabled),
    description: config.command
      ? [config.command, ...(config.args ?? [])].join(" ")
      : null,
    raw: config as Record<string, unknown>,
  }));
}

export const acpApi = {
  list: async (): Promise<AcpRunner[]> => {
    const raw = await request<{ runners?: Record<string, AcpRunnerConfig> }>("/acp");
    return normalizeRunners(raw.runners);
  },
  update: (runner: string, body: Record<string, unknown>) =>
    request<unknown>(`/acp/${enc(runner)}`, { method: "PUT", json: body }),
  remove: (runner: string) =>
    request<void>(`/acp/${enc(runner)}`, { method: "DELETE" }),
  agentConfig: async (agentId: string) => {
    const raw = await request<{
      tool_enabled?: boolean;
      runners?: Record<string, AcpRunnerConfig>;
    }>(`/agents/${enc(agentId)}/acp`);
    return { runners: normalizeRunners(raw.runners), tool_enabled: raw.tool_enabled };
  },
  updateAgentConfig: (agentId: string, body: Record<string, unknown>) =>
    request<unknown>(`/agents/${enc(agentId)}/acp`, { method: "PUT", json: body }),
};

export const browserApi = {
  envStatus: async () => {
    const raw = await request<{
      playwright?: boolean;
      browsers_ok?: boolean;
      harness_browser?: boolean;
    }>("/browser/env-status");
    return {
      available: Boolean(raw.harness_browser && raw.browsers_ok),
      engine: raw.playwright ? "playwright" : undefined,
    };
  },
  sessions: async () => {
    const raw = await request<{
      sessions?: Array<{ session_id: string; title?: string; url?: string; active?: boolean }>;
    }>("/browser/harness-sessions");
    return raw.sessions ?? [];
  },
  shutdown: () => request<{ ok: boolean }>("/browser/shutdown", { method: "POST" }),
};

export const desktopApi = {
  status: () =>
    request<{ available: boolean; platform?: string; message?: string }>("/desktop/status"),
};
