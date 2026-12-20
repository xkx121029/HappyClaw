import { useCallback, useEffect, useRef, useState } from "react";
import { openSocket, type SocketHandle } from "@/api/client";
import { threadsApi } from "@/api/agents";
import type { ChatAttachment, ChatMessage, HitlPending, ThreadHistory } from "@/api/types";

function newId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return crypto.randomUUID();
  }
  return `m-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

/** Flatten the server's content blocks into displayable text. */
export function contentToText(content: unknown): string {
  if (typeof content === "string") return content;
  if (Array.isArray(content)) {
    return content
      .map((block) => {
        if (typeof block === "string") return block;
        if (block && typeof block === "object") {
          const row = block as Record<string, unknown>;
          if (typeof row.text === "string") return row.text;
          if (row.type === "image") {
            const source = row.source as { url?: string } | undefined;
            if (source?.url) return `\n![](${source.url})\n`;
          }
        }
        return "";
      })
      .join("");
  }
  return "";
}

function historyToMessages(history: ThreadHistory): ChatMessage[] {
  return history.messages
    .filter((row) => row.role === "user" || row.role === "assistant")
    .map((row) => ({
      id: row.id || newId(),
      role: row.role as "user" | "assistant",
      content: contentToText(row.content),
      timestamp: row.timestamp,
      status: row.status === "error" ? "error" : "done",
      errorCode: row.error_code,
      speakerAgentId: row.agent_id,
    }));
}

interface Chunk {
  type?: string;
  content?: string;
  message?: string;
  error_code?: string;
  id?: string;
  index?: number;
  name?: string;
  args?: string;
  display_name?: string;
  messages?: unknown;
  request?: HitlPending;
  url?: string;
  preview_url?: string;
  data?: string;
  mime_type?: string;
  kind?: string;
  filename?: string;
  duration_ms?: number;
  active?: boolean;
  thread_id?: string;
  hitl_paused?: boolean;
}

export interface ChatSession {
  messages: ChatMessage[];
  loading: boolean;
  streaming: boolean;
  error: string | null;
  hitl: HitlPending | null;
  send: (text: string, attachments?: ChatAttachment[]) => boolean;
  cancel: () => void;
  reload: () => void;
  clearHitl: () => void;
}

export function useChatSession(
  agentId: string | null,
  threadId: string | null,
): ChatSession {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [loading, setLoading] = useState(false);
  const [streaming, setStreaming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [hitl, setHitl] = useState<HitlPending | null>(null);
  const socketRef = useRef<SocketHandle | null>(null);
  const threadRef = useRef<string | null>(threadId);
  const streamingRef = useRef(false);

  threadRef.current = threadId;

  const patchLastAssistant = useCallback(
    (patch: (message: ChatMessage) => ChatMessage) => {
      setMessages((prev) => {
        for (let i = prev.length - 1; i >= 0; i -= 1) {
          const message = prev[i];
          if (message && message.role === "assistant") {
            const next = [...prev];
            next[i] = patch(message);
            return next;
          }
        }
        return [
          ...prev,
          patch({
            id: newId(),
            role: "assistant",
            content: "",
            status: "streaming",
            timestamp: Date.now(),
          }),
        ];
      });
    },
    [],
  );

  const handleChunk = useCallback(
    (raw: unknown) => {
      const chunk = raw as Chunk;
      switch (chunk.type) {
        case "token":
          patchLastAssistant((message) => ({
            ...message,
            content: message.content + (chunk.content ?? ""),
            status: "streaming",
          }));
          break;
        case "reasoning":
          patchLastAssistant((message) => ({
            ...message,
            reasoning: (message.reasoning ?? "") + (chunk.content ?? ""),
          }));
          break;
        case "tool_call_chunk":
          patchLastAssistant((message) => {
            const calls = [...(message.toolCalls ?? [])];
            const key = chunk.id || `idx-${chunk.index ?? calls.length}`;
            const index = calls.findIndex((call) => call.id === key);
            if (index >= 0) {
              const existing = calls[index]!;
              calls[index] = {
                ...existing,
                name: chunk.name || existing.name,
                args: (existing.args ?? "") + (chunk.args ?? ""),
              };
            } else {
              calls.push({
                id: key,
                name: chunk.display_name || chunk.name || "tool",
                args: chunk.args ?? "",
                status: "running",
              });
            }
            return { ...message, toolCalls: calls };
          });
          break;
        case "tool_result":
          patchLastAssistant((message) => ({
            ...message,
            toolCalls: (message.toolCalls ?? []).map((call) =>
              call.status === "running" ? { ...call, status: "done" } : call,
            ),
          }));
          break;
        case "attachment": {
          const url = chunk.preview_url || chunk.url || "";
          const dataUrl =
            !url && chunk.data ? `data:${chunk.mime_type ?? "application/octet-stream"};base64,${chunk.data}` : "";
          const finalUrl = url || dataUrl;
          if (!finalUrl) break;
          patchLastAssistant((message) => ({
            ...message,
            attachments: [
              ...(message.attachments ?? []),
              {
                url: finalUrl,
                kind: chunk.kind === "image" ? "image" : "file",
                filename: chunk.filename,
                mediaType: chunk.mime_type,
              },
            ],
          }));
          break;
        }
        case "done":
          if (chunk.hitl_paused) {
            streamingRef.current = false;
            setStreaming(false);
            break;
          }
          patchLastAssistant((message) => ({
            ...message,
            status: "done",
            durationMs: chunk.duration_ms,
          }));
          streamingRef.current = false;
          setStreaming(false);
          break;
        case "error":
          streamingRef.current = false;
          setStreaming(false);
          setMessages((prev) => [
            ...prev,
            {
              id: newId(),
              role: "assistant",
              content: chunk.message || "出错了",
              status: "error",
              errorCode: chunk.error_code,
              timestamp: Date.now(),
            },
          ]);
          break;
        case "hitl_required":
          setHitl(chunk.request ?? null);
          break;
        case "turn_status":
          if (chunk.thread_id === threadRef.current) {
            streamingRef.current = Boolean(chunk.active);
            setStreaming(Boolean(chunk.active));
          }
          break;
        default:
          break;
      }
    },
    [patchLastAssistant],
  );

  const connect = useCallback(
    (agent: string, thread: string | null) => {
      socketRef.current?.close();
      const socket = openSocket(
        `/agents/${encodeURIComponent(agent)}/chat/ws`,
        {},
        {
          onOpen: () => {
            if (thread) socket.send({ type: "subscribe", thread_id: thread });
          },
          onMessage: handleChunk,
        },
      );
      socketRef.current = socket;
    },
    [handleChunk],
  );

  const loadHistory = useCallback(
    async (agent: string, thread: string) => {
      setLoading(true);
      setError(null);
      try {
        const history = await threadsApi.history(agent, thread, { limit: 40 });
        setMessages(historyToMessages(history));
        setHitl(history.hitl_pending ?? null);
        streamingRef.current = Boolean(history.turn_active);
        setStreaming(Boolean(history.turn_active));
      } catch (err) {
        setError(err instanceof Error ? err.message : "加载历史消息失败。");
        setMessages([]);
      } finally {
        setLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    if (!agentId) {
      setMessages([]);
      return;
    }
    connect(agentId, threadId);
    if (threadId) void loadHistory(agentId, threadId);
    else {
      setMessages([]);
      setHitl(null);
    }
    return () => {
      socketRef.current?.close();
      socketRef.current = null;
    };
  }, [agentId, threadId, connect, loadHistory]);

  const send = useCallback(
    (text: string, attachments?: ChatAttachment[]) => {
      const trimmed = text.trim();
      if (!trimmed && !attachments?.length) return false;
      const socket = socketRef.current;
      if (!socket || socket.readyState !== WebSocket.OPEN) {
        setError("连接尚未就绪，请稍后重试。");
        return false;
      }
      const userMessage: ChatMessage = {
        id: newId(),
        role: "user",
        content: trimmed,
        attachments,
        timestamp: Date.now(),
        status: "done",
      };
      setMessages((prev) => [
        ...prev,
        userMessage,
        {
          id: newId(),
          role: "assistant",
          content: "",
          status: "streaming",
          timestamp: Date.now(),
        },
      ]);
      streamingRef.current = true;
      setStreaming(true);
      setError(null);
      socket.send({
        type: "user_turn",
        text: trimmed,
        ...(threadId ? { thread_id: threadId } : {}),
        messages: [{ role: "user", content: trimmed }],
      });
      return true;
    },
    [threadId],
  );

  const cancel = useCallback(() => {
    socketRef.current?.send({ type: "cancel", thread_id: threadId });
    streamingRef.current = false;
    setStreaming(false);
    setMessages((prev) =>
      prev.map((message) =>
        message.status === "streaming" ? { ...message, status: "done" } : message,
      ),
    );
  }, [threadId]);

  const reload = useCallback(() => {
    if (agentId && threadId) void loadHistory(agentId, threadId);
  }, [agentId, threadId, loadHistory]);

  return {
    messages,
    loading,
    streaming,
    error,
    hitl,
    send,
    cancel,
    reload,
    clearHitl: () => setHitl(null),
  };
}
