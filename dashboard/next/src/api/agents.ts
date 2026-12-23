import { request, requestStream, requestUpload } from "./client";
import type {
  Agent,
  AgentCreateBody,
  ChatAttachment,
  HitlPending,
  PendingHitlItem,
  Thread,
  ThreadHistory,
} from "./types";

const enc = encodeURIComponent;

export const agentsApi = {
  list: () => request<Agent[]>("/agents"),
  get: (agentId: string) => request<Agent>(`/agents/${enc(agentId)}`),
  create: (body: AgentCreateBody) =>
    request<Agent>("/agents", { method: "POST", json: body }),
  update: (agentId: string, body: Record<string, unknown>) =>
    request<Agent>(`/agents/${enc(agentId)}`, { method: "PATCH", json: body }),
  remove: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}`, { method: "DELETE" }),
  start: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}/start`, { method: "POST" }),
  stop: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}/stop`, { method: "POST" }),
  reload: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}/reload`, { method: "POST" }),
  markRead: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}/read`, { method: "POST" }),
  status: (agentId: string) =>
    request<{ state: string; last_error?: string | null }>(
      `/agents/${enc(agentId)}/status`,
    ),
  uploadAvatar: (agentId: string, file: File) => {
    const form = new FormData();
    form.append("file", file);
    return requestUpload<{ icon_url: string }>(`/agents/${enc(agentId)}/avatar`, form);
  },
  deleteAvatar: (agentId: string) =>
    request<void>(`/agents/${enc(agentId)}/avatar`, { method: "DELETE" }),
};

export const threadsApi = {
  list: (agentId: string, limit = 60) =>
    request<Thread[]>(`/agents/${enc(agentId)}/threads?limit=${limit}`),
  create: (agentId: string, options?: { projectId?: string | null }) => {
    const search = new URLSearchParams();
    if (options?.projectId) search.set("project_id", options.projectId);
    const qs = search.toString();
    return request<{ thread_id: string; session_key: string }>(
      `/agents/${enc(agentId)}/threads${qs ? `?${qs}` : ""}`,
      { method: "POST" },
    );
  },
  createQuick: (agentId: string) =>
    request<{ thread_id: string; session_key: string; quick: boolean }>(
      `/agents/${enc(agentId)}/quick-chats`,
      { method: "POST" },
    ),
  history: (
    agentId: string,
    threadId: string,
    params: { limit?: number; offset?: number; cursor?: string | null } = {},
  ) => {
    const search = new URLSearchParams();
    search.set("limit", String(params.limit ?? 30));
    search.set("offset", String(params.offset ?? 0));
    if (params.cursor) search.set("cursor", params.cursor);
    return request<ThreadHistory>(
      `/agents/${enc(agentId)}/threads/${enc(threadId)}/history?${search.toString()}`,
    );
  },
  patch: (agentId: string, threadId: string, body: Record<string, unknown>) =>
    request<{ thread_id: string; title: string | null }>(
      `/agents/${enc(agentId)}/threads/${enc(threadId)}`,
      { method: "PATCH", json: body },
    ),
  remove: (agentId: string, threadId: string, compact = false) =>
    request<{ compacted?: boolean; scheduled?: boolean }>(
      `/agents/${enc(agentId)}/threads/${enc(threadId)}?compact=${compact}`,
      { method: "DELETE" },
    ),
  fork: (agentId: string, threadId: string, body: Record<string, unknown>) =>
    request<{ thread_id: string; title: string | null }>(
      `/agents/${enc(agentId)}/threads/${enc(threadId)}/fork`,
      { method: "POST", json: body },
    ),
  markRead: (agentId: string, threadId: string) =>
    request<void>(`/agents/${enc(agentId)}/threads/${enc(threadId)}/read`, {
      method: "POST",
    }),
  contextUsage: (agentId: string, threadId: string) =>
    request<{
      max_tokens: number;
      used_tokens: number;
      segments: Array<{ key: string; tokens: number }>;
    }>(`/agents/${enc(agentId)}/threads/${enc(threadId)}/context-usage`),
};

export const chatApi = {
  welcome: async (agentId: string): Promise<string> => {
    const raw = await request<{
      welcome_message?: string | { zh?: string; en?: string };
    }>(`/agents/${enc(agentId)}/chat/welcome`);
    const message = raw.welcome_message;
    if (typeof message === "string") return message;
    return message?.zh || message?.en || "";
  },
  hitlPending: async (agentId: string): Promise<HitlPending | null> => {
    const raw = await request<{ ok?: boolean; items?: HitlPending[] }>(
      `/agents/${enc(agentId)}/chat/hitl/pending`,
    );
    return raw.items?.[0] ?? null;
  },
  /** Full pending HITL list for the Home inbox (questions + approvals). */
  hitlPendingList: async (agentId: string): Promise<PendingHitlItem[]> => {
    const raw = await request<{ ok?: boolean; items?: PendingHitlItem[] }>(
      `/agents/${enc(agentId)}/chat/hitl/pending`,
    );
    return raw.items ?? [];
  },
  /** Answer a paused question through the same resume endpoint the chat uses. */
  answerHitl: async (body: {
    agentId: string;
    threadId: string;
    pendingId: string;
    message: string;
  }): Promise<void> => {
    const { body: stream } = await requestStream(
      `/agents/${enc(body.agentId)}/chat/hitl/resume`,
      {
        method: "POST",
        json: {
          thread_id: body.threadId,
          pending_id: body.pendingId,
          decisions: [{ type: "respond", message: body.message }],
        },
      },
    );
    // Drain the SSE so the server finishes the resume before the card settles.
    const text = await new Response(stream).text();
    for (const line of text.split("\n")) {
      if (!line.startsWith("data:")) continue;
      const raw = line.slice(5).trim();
      if (!raw) continue;
      try {
        const frame = JSON.parse(raw) as { type?: string; message?: string };
        if (frame.type === "error" && frame.message) throw new Error(frame.message);
      } catch (error) {
        if (error instanceof SyntaxError) continue;
        throw error;
      }
    }
  },
  /** Raw tool settings for one agent (plugin membership for feed categories). */
  toolSettings: async (
    agentId: string,
  ): Promise<
    Array<{ name: string; source?: string; plugin_name?: string | null }>
  > => {
    const raw = await request<{
      tools?: Array<{ name: string; source?: string; plugin_name?: string | null }>;
    }>(`/agents/${enc(agentId)}/tool-settings`);
    return raw.tools ?? [];
  },
  resumeHitl: (agentId: string, body: Record<string, unknown>) =>
    requestStream(`/agents/${enc(agentId)}/chat/hitl/resume`, {
      method: "POST",
      json: body,
    }),
  upload: (agentId: string, file: File, onProgress?: (percent: number) => void) => {
    const form = new FormData();
    form.append("file", file);
    return requestUpload<ChatAttachment>(`/agents/${enc(agentId)}/upload`, form, {
      onProgress,
    });
  },
};
