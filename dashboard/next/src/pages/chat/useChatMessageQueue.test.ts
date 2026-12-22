import { describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import {
  CHAT_QUEUE_MAX_ITEMS,
  enqueueItem,
  threadQueueKey,
  useChatMessageQueue,
  type QueuedChatItem,
} from "./useChatMessageQueue";

describe("chat message queue", () => {
  it("builds per-thread keys and enforces the cap", () => {
    expect(threadQueueKey("a", "t1")).toBe("a:t1");
    expect(threadQueueKey(null, null)).toBe(":");
    let queues: Record<string, ReturnType<typeof enqueueItem>["queues"][string]> = {};
    for (let i = 0; i < CHAT_QUEUE_MAX_ITEMS + 1; i += 1) {
      const result = enqueueItem(queues, "a:t1", { text: `msg ${i}` });
      queues = result.queues;
      expect(result.status).toBe(i < CHAT_QUEUE_MAX_ITEMS ? "ok" : "full");
    }
    expect(queues["a:t1"]).toHaveLength(CHAT_QUEUE_MAX_ITEMS);
    expect(enqueueItem(queues, "a:t1", { text: "   " }).status).toBe("empty");
  });

  it("flushes one item on each stream-end edge", () => {
    const onFlush = vi.fn((_item: QueuedChatItem) => true);
    const { result, rerender } = renderHook(
      ({ streaming }) => useChatMessageQueue({ agentId: "a", threadId: "t1", streaming, onFlush }),
      { initialProps: { streaming: true } },
    );

    act(() => {
      expect(result.current.enqueue({ text: "one" })).toBe("ok");
      expect(result.current.enqueue({ text: "two" })).toBe("ok");
    });
    expect(result.current.items).toHaveLength(2);
    expect(onFlush).not.toHaveBeenCalled();

    rerender({ streaming: false });
    expect(onFlush).toHaveBeenCalledTimes(1);
    expect(onFlush.mock.calls[0]?.[0].text).toBe("one");
    expect(result.current.items).toHaveLength(1);
  });

  it("keeps the item when the flush handler fails", () => {
    const onFlush = vi.fn((_item: QueuedChatItem) => false);
    const { result, rerender } = renderHook(
      ({ streaming }) => useChatMessageQueue({ agentId: "a", threadId: "t1", streaming, onFlush }),
      { initialProps: { streaming: true } },
    );
    act(() => { result.current.enqueue({ text: "retry me" }); });
    rerender({ streaming: false });
    expect(result.current.items).toHaveLength(1);
  });
});
