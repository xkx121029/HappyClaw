import { request } from "./client";

const enc = encodeURIComponent;

export interface ChannelRuntime {
  status?: string;
  reason?: string | null;
  last_inbound_at?: number | null;
  last_outbound_at?: number | null;
}

export interface ChannelRow {
  id: string;
  agent_id: string;
  kind: string;
  name: string;
  enabled: boolean;
  runtime?: ChannelRuntime;
  config?: Record<string, unknown>;
}

export interface PluginChannelKind {
  kind: string;
  label?: string;
  icon?: string | null;
  intro_url?: string | null;
  fields?: Array<{ key: string; label?: string; required?: boolean; secret?: boolean }>;
  plugin_id?: string;
}

export interface ChannelProbeResult {
  ok: boolean;
  status?: string;
  reason?: string | null;
  message?: string | null;
}

export const channelsApi = {
  list: (agentId: string) =>
    request<ChannelRow[]>(`/agents/${enc(agentId)}/channels`),
  get: (agentId: string, channelId: string) =>
    request<ChannelRow>(`/agents/${enc(agentId)}/channels/${enc(channelId)}`),
  create: (
    agentId: string,
    body: { kind: string; name: string; config?: Record<string, unknown> },
  ) =>
    request<ChannelRow>(`/agents/${enc(agentId)}/channels`, {
      method: "POST",
      json: body,
    }),
  patch: (
    agentId: string,
    channelId: string,
    body: {
      kind?: string;
      name?: string;
      config?: Record<string, unknown>;
      enabled?: boolean;
    },
  ) =>
    request<ChannelRow>(`/agents/${enc(agentId)}/channels/${enc(channelId)}`, {
      method: "PATCH",
      json: body,
    }),
  remove: (agentId: string, channelId: string) =>
    request<void>(`/agents/${enc(agentId)}/channels/${enc(channelId)}`, {
      method: "DELETE",
    }),
  test: (agentId: string, channelId: string) =>
    request<ChannelProbeResult>(
      `/agents/${enc(agentId)}/channels/${enc(channelId)}/test`,
      { method: "POST" },
    ),
  probe: (
    agentId: string,
    body: { kind: string; config?: Record<string, unknown> },
  ) =>
    request<ChannelProbeResult>(`/agents/${enc(agentId)}/channels/probe`, {
      method: "POST",
      json: body,
    }),
  pluginKinds: () => request<PluginChannelKind[]>("/channels/plugin-kinds"),

  /** QR / one-click binding flows, keyed by channel kind. */
  qrcode: {
    dingtalkGenerate: (agentId: string) =>
      request<{
        registration_id: string;
        qrcode_url: string;
        user_code: string;
        expires_in: number;
        interval: number;
      }>(`/agents/${enc(agentId)}/channels/dingtalk/qrcode/generate`, {
        method: "POST",
      }),
    dingtalkPoll: (agentId: string, registrationId: string) =>
      request<{ status: string; channel_id?: string; message?: string }>(
        `/agents/${enc(agentId)}/channels/dingtalk/qrcode/poll`,
        { method: "POST", json: { registration_id: registrationId } },
      ),
    wecomGenerate: (agentId: string) =>
      request<{ scode: string; auth_url: string }>(
        `/agents/${enc(agentId)}/channels/wecom/qrcode/generate`,
        { method: "POST" },
      ),
    wecomPoll: (agentId: string, scode: string) =>
      request<{ status: string; bot_id?: string; secret?: string; reason?: string }>(
        `/agents/${enc(agentId)}/channels/wecom/qrcode/poll`,
        { method: "POST", json: { scode } },
      ),
    weixinGenerate: (agentId: string) =>
      request<{ qrcode_token: string; qrcode_url: string }>(
        `/agents/${enc(agentId)}/channels/weixin/qrcode/generate`,
        { method: "POST" },
      ),
    weixinPoll: (agentId: string, token: string) =>
      request<{
        status: string;
        account_id?: string;
        token?: string;
        base_url?: string;
        message?: string;
      }>(`/agents/${enc(agentId)}/channels/weixin/qrcode/poll`, {
        method: "POST",
        json: { qrcode_token: token },
      }),
    feishuStart: (agentId: string, options?: Record<string, unknown>) =>
      request<{ status: string; pid: number }>(
        `/agents/${enc(agentId)}/channels/feishu/bot-creator/start`,
        { method: "POST", json: options ?? {} },
      ),
    feishuPoll: (agentId: string) =>
      request<{
        status: string;
        events?: Array<{ step?: string; message?: string; level?: string }>;
        qr_url?: string;
        app_id?: string;
        app_secret?: string;
      }>(`/agents/${enc(agentId)}/channels/feishu/bot-creator/poll`, {
        method: "POST",
      }),
    feishuStop: (agentId: string) =>
      request<{ status: string }>(
        `/agents/${enc(agentId)}/channels/feishu/bot-creator/stop`,
        { method: "POST" },
      ),
    yuanbaoStart: (agentId: string, options?: Record<string, unknown>) =>
      request<{ status: string; pid: number }>(
        `/agents/${enc(agentId)}/channels/yuanbao/bot-creator/start`,
        { method: "POST", json: options ?? {} },
      ),
    yuanbaoPoll: (agentId: string) =>
      request<{
        status: string;
        events?: Array<{ step?: string; message?: string; level?: string }>;
        scan_code?: string;
        scan_url?: string;
        app_key?: string;
        app_secret?: string;
      }>(`/agents/${enc(agentId)}/channels/yuanbao/bot-creator/poll`, {
        method: "POST",
      }),
    yuanbaoStop: (agentId: string) =>
      request<{ status: string }>(
        `/agents/${enc(agentId)}/channels/yuanbao/bot-creator/stop`,
        { method: "POST" },
      ),
  },
};

/** Builtin channel kinds, mirrored from the gateway enum. */
export const BUILTIN_CHANNEL_KINDS = [
  "feishu",
  "dingtalk",
  "wecom",
  "weixin",
  "qq",
  "telegram",
  "discord",
  "yuanbao",
  "xiaoyi",
  "mqtt",
] as const;
