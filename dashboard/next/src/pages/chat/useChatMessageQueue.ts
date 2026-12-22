import { useCallback, useEffect, useRef, useState } from "react";
import type { ChatAttachment } from "@/api/types";

export const CHAT_QUEUE_MAX_ITEMS = 10;

export interface QueuedChatItem {
  id: string;
  text: string;
  attachments?: ChatAttachment[];
  createdAt: number;
}

export function threadQueueKey(
  agentId: string | null | undefined,
  threadId: string | null | undefined,
): string {
  return `${agentId ?? ""}:${threadId ?? ""}`;
}

let nextId = 1;
function makeId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `q-${Date.now()}-${nextId++}`;
}

interface EnqueueResult {
  queues: Record<string, QueuedChatItem[]>;
  status: "ok" | "empty" | "full";
}

/** Pure reducer so queue limits and FIFO order are unit-testable. */
export function enqueueItem(
  queues: Record<string, QueuedChatItem[]>,
  key: string,
  input: { text: string; attachments?: ChatAttachment[] },
): EnqueueResult {
  const text = input.text.trim();
  if (!text && !(input.attachments?.length ?? 0)) return { queues, status: "empty" };
  const current = queues[key] ?? [];
  if (current.length >= CHAT_QUEUE_MAX_ITEMS) return { queues, status: "full" };
  const item: QueuedChatItem = {
    id: makeId(),
    text,
    attachments: input.attachments?.length ? input.attachments.map((row) => ({ ...row })) : undefined,
    createdAt: Date.now(),
  };
  return { queues: { ...queues, [key]: [...current, item] }, status: "ok" };
}

/**
 * Per-thread FIFO queue for messages typed while a turn streams.
 * Flushes one item per stream-end edge so the backend never receives two
 * concurrent `user_turn` messages for the same thread.
 */
export function useChatMessageQueue({
  agentId,
  threadId,
  streaming,
  onFlush,
}: {
  agentId: string | null | undefined;
  threadId: string | null | undefined;
  streaming: boolean;
  onFlush: (item: QueuedChatItem) => boolean | void;
}) {
  const key = threadQueueKey(agentId, threadId);
  const [queues, setQueues] = useState<Record<string, QueuedChatItem[]>>({});
  const queuesRef = useRef(queues);
  queuesRef.current = queues;
  const onFlushRef = useRef(onFlush);
  onFlushRef.current = onFlush;
  const previous = useRef({ key, streaming });

  const write = useCallback((next: Record<string, QueuedChatItem[]>) => {
    queuesRef.current = next;
    setQueues(next);
  }, []);

  const enqueue = useCallback(
    (input: { text: string; attachments?: ChatAttachment[] }) => {
      const result = enqueueItem(queuesRef.current, key, input);
      if (result.status === "ok") write(result.queues);
      return result.status;
    },
    [key, write],
  );

  const remove = useCallback(
    (id: string) => {
      const current = queuesRef.current[key] ?? [];
      const next = current.filter((item) => item.id !== id);
      if (next.length === current.length) return;
      const updated = { ...queuesRef.current };
      if (next.length) updated[key] = next;
      else delete updated[key];
      write(updated);
    },
    [key, write],
  );

  const flush = useCallback(() => {
    const current = queuesRef.current[key] ?? [];
    const first = current[0];
    if (!first || streaming) return;
    const sent = onFlushRef.current(first);
    if (sent === false) return;
    const rest = current.slice(1);
    const updated = { ...queuesRef.current };
    if (rest.length) updated[key] = rest;
    else delete updated[key];
    write(updated);
  }, [key, streaming, write]);

  useEffect(() => {
    const prev = previous.current;
    const justFinished = prev.key === key && prev.streaming && !streaming;
    previous.current = { key, streaming };
    if (justFinished) flush();
  }, [key, streaming, flush]);

  return { items: queues[key] ?? [], enqueue, remove, flush };
}
