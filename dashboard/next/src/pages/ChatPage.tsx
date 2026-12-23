import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ArrowDown, MessageSquare, Menu, Plus, Search, ShieldQuestion, Sparkles } from "lucide-react";
import { chatApi, threadsApi } from "@/api/agents";
import type { ChatAttachment, Thread } from "@/api/types";
import {
  Avatar,
  Button,
  ConfirmDialog,
  Drawer,
  Empty,
  IconButton,
  Input,
  Modal,
  Spinner,
  Tag,
  toast,
} from "@/ui";
import { formatRelative } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";
import { setActiveAgent, useAgents } from "@/stores/agents";
import { Composer } from "./chat/Composer";
import { MessageBubble } from "./chat/MessageBubble";
import { SessionList } from "./chat/SessionList";
import { useChatSession } from "./chat/useChatSession";
import { useChatMessageQueue } from "./chat/useChatMessageQueue";
import { usePluginToolUis } from "@/plugins/toolRenderers";
import { PluginSurfaceSlot } from "@/plugins/surfaces";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import "./chat/chat.css";

interface PendingSend {
  agentId: string;
  text: string;
  attachments: ChatAttachment[];
}

let pendingSend: PendingSend | null = null;

export default function ChatPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const [searchParams] = useSearchParams();
  const params = useParams<{ agentId?: string; threadId?: string }>();
  const { agents, activeId } = useAgents();
  const timeZone = useServerTimezone();

  const quickParam = searchParams.get("quick") === "1";
  const agentId = params.agentId ?? activeId;
  const threadId = params.threadId ?? null;
  const agent = agents.find((row) => row.agent_id === agentId) ?? null;

  const [threads, setThreads] = useState<Thread[]>([]);
  const [threadsLoading, setThreadsLoading] = useState(false);
  const [renameTarget, setRenameTarget] = useState<Thread | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [deleteTarget, setDeleteTarget] = useState<Thread | null>(null);
  const [sessionsOpen, setSessionsOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [atBottom, setAtBottom] = useState(true);
  const rail = useResizableWidth({
    key: "hc.chat.railWidth",
    initial: 268,
    min: 200,
    max: 460,
  });

  const session = useChatSession(agentId ?? null, threadId);
  const queue = useChatMessageQueue({
    agentId,
    threadId,
    streaming: session.streaming,
    onFlush: (item) => session.send(item.text, item.attachments),
  });
  usePluginToolUis({ agentId: agentId ?? null, threadId });

  useEffect(() => {
    if (params.agentId && params.agentId !== activeId) setActiveAgent(params.agentId);
  }, [params.agentId, activeId]);

  const loadThreads = useCallback(
    async (id: string) => {
      setThreadsLoading(true);
      try {
        setThreads(await threadsApi.list(id, 60));
      } catch {
        setThreads([]);
      } finally {
        setThreadsLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    if (!agentId) {
      setThreads([]);
      return;
    }
    void loadThreads(agentId);
  }, [agentId, loadThreads]);

  // Deliver a message that was typed before the thread existed.
  useEffect(() => {
    if (!pendingSend || !threadId || !agentId) return;
    if (pendingSend.agentId !== agentId) return;
    const payload = pendingSend;
    let attempts = 0;
    const timer = window.setInterval(() => {
      attempts += 1;
      if (session.send(payload.text, payload.attachments)) {
        pendingSend = null;
        window.clearInterval(timer);
        void loadThreads(agentId);
      } else if (attempts > 20) {
        window.clearInterval(timer);
        pendingSend = null;
        toast.error(t("errors.network"));
      }
    }, 250);
    return () => window.clearInterval(timer);
  }, [threadId, agentId, session, loadThreads, t]);

  useEffect(() => {
    const node = scrollRef.current;
    if (!node || !stickToBottom.current) return;
    node.scrollTop = node.scrollHeight;
  }, [session.messages]);

  const onScroll = () => {
    const node = scrollRef.current;
    if (!node) return;
    const bottom = node.scrollHeight - node.scrollTop - node.clientHeight < 80;
    stickToBottom.current = bottom;
    setAtBottom(bottom);
  };

  const createThread = useCallback(
    async (quick = false): Promise<string | null> => {
      if (!agentId) return null;
      try {
        const created = quick
          ? await threadsApi.createQuick(agentId)
          : await threadsApi.create(agentId);
        await loadThreads(agentId);
        return created.thread_id;
      } catch (error) {
        toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
        return null;
      }
    },
    [agentId, loadThreads, t],
  );

  const threadPath = useCallback(
    (id: string, quick: boolean) =>
      `/chat/${agentId}/${id}${quick ? "?quick=1" : ""}`,
    [agentId],
  );

  const handleNew = useCallback(async () => {
    const created = await createThread(quickParam);
    if (created) navigate(threadPath(created, quickParam));
  }, [createThread, navigate, quickParam, threadPath]);

  // ``/chat?quick=1`` is the sidebar entry for a no-workspace conversation:
  // create one, then replace the URL with the concrete thread (flag kept so a
  // reload stays in quick mode).
  const quickEntryRef = useRef<string | null>(null);
  useEffect(() => {
    if (!quickParam || threadId) {
      quickEntryRef.current = null;
      return;
    }
    if (!agentId) {
      toast.error(t("chat.quickUnavailable"));
      return;
    }
    const stamp = `${location.pathname}${location.search}`;
    if (quickEntryRef.current === stamp) return;
    quickEntryRef.current = stamp;
    void (async () => {
      const created = await createThread(true);
      if (created) navigate(threadPath(created, true), { replace: true });
    })();
  }, [quickParam, threadId, agentId, location.pathname, location.search, createThread, navigate, threadPath, t]);

  const filteredMessages = useMemo(() => {
    const query = searchQuery.trim().toLowerCase();
    if (!query) return session.messages;
    return session.messages.filter((message) =>
      [message.content, message.reasoning, ...(message.attachments ?? []).map((a) => a.filename ?? "")]
        .filter(Boolean)
        .join(" ")
        .toLowerCase()
        .includes(query),
    );
  }, [searchQuery, session.messages]);

  const handleSend = useCallback(
    async (text: string, attachments: ChatAttachment[]) => {
      if (!agentId) return;
      if (!threadId) {
        const created = await createThread(quickParam);
        if (!created) return;
        pendingSend = { agentId, text, attachments };
        navigate(threadPath(created, quickParam));
        return;
      }
      if (session.streaming) {
        if (queue.enqueue({ text, attachments }) === "ok") toast.info(t("chat.queued"));
        else toast.warning(t("chat.queueFull"));
        return;
      }
      if (!session.send(text, attachments)) {
        toast.error(t("errors.network"));
      }
    },
    [agentId, threadId, createThread, navigate, quickParam, threadPath, session, queue, t],
  );

  const handleRename = async () => {
    if (!renameTarget || !agentId) return;
    setBusy(true);
    try {
      await threadsApi.patch(agentId, renameTarget.thread_id, { title: renameValue.trim() });
      setRenameTarget(null);
      await loadThreads(agentId);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async () => {
    if (!deleteTarget || !agentId) return;
    setBusy(true);
    try {
      await threadsApi.remove(agentId, deleteTarget.thread_id, false);
      setDeleteTarget(null);
      await loadThreads(agentId);
      if (deleteTarget.thread_id === threadId) navigate(`/chat/${agentId}`);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const resolveHitl = async (decision: "approve" | "reject" | "respond", message?: string) => {
    if (!agentId || !threadId || !session.hitl) return;
    try {
      await chatApi.resumeHitl(agentId, {
        thread_id: threadId,
        pending_id: session.hitl.pending_id,
        decisions: [decision === "respond" ? { type: "respond", message } : { type: decision }],
      });
      session.clearHitl();
      session.reload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    }
  };

  const currentThread = useMemo(
    () => threads.find((row) => row.thread_id === threadId) ?? null,
    [threads, threadId],
  );

  const isQuick =
    quickParam ||
    Boolean(currentThread?.quick_chat) ||
    currentThread?.workspace_kind === "quick";

  const openThread = (id: string) => {
    const target = threads.find((row) => row.thread_id === id);
    const quick =
      Boolean(target?.quick_chat) || target?.workspace_kind === "quick";
    navigate(threadPath(id, quick));
  };

  if (!agentId) {
    return (
      <div className="hc-chat__empty">
        <Empty
          icon={<Sparkles size={20} />}
          title={t("chat.noAgent")}
          description={t("chat.noAgentDesc")}
          action={
            <Button variant="primary" onClick={() => navigate("/experts")}>
              {t("shell.goExperts")}
            </Button>
          }
        />
      </div>
    );
  }

  const notReady = agent && agent.state !== "running";

  return (
    <div
      className="hc-chat"
      style={{ ["--hc-chat-rail" as string]: `${rail.width}px` }}
      data-resizing={rail.dragging}
    >
      <div
        className="hc-resize hc-chat__resize"
        {...rail.handleProps(1)}
        aria-label={t("shell.resize")}
      />
      <SessionList
        threads={threads}
        activeThreadId={threadId}
        loading={threadsLoading}
        onSelect={openThread}
        onNew={() => void handleNew()}
        onRename={(thread) => {
          setRenameTarget(thread);
          setRenameValue(thread.title || "");
        }}
        onDelete={(thread) => setDeleteTarget(thread)}
      />

      {/* Phones hide the rail; the drawer keeps session switching reachable. */}
      <Drawer
        open={sessionsOpen}
        onClose={() => setSessionsOpen(false)}
        title={t("chat.sessions")}
        side="left"
      >
        <SessionList
          threads={threads}
          activeThreadId={threadId}
          loading={threadsLoading}
          onSelect={(id) => {
            setSessionsOpen(false);
            openThread(id);
          }}
          onNew={() => {
            setSessionsOpen(false);
            void handleNew();
          }}
          onRename={(thread) => {
            setSessionsOpen(false);
            setRenameTarget(thread);
            setRenameValue(thread.title || "");
          }}
          onDelete={(thread) => {
            setSessionsOpen(false);
            setDeleteTarget(thread);
          }}
        />
      </Drawer>

      <div className="hc-chat__main">
        <div className="hc-chat__head">
          <span className="hc-chat__head-menu">
            <IconButton
              label={t("chat.sessions")}
              icon={<Menu size={16} />}
              onClick={() => setSessionsOpen(true)}
            />
          </span>
          <Avatar name={agent?.name ?? t("common.expert")} src={agent?.icon_url} size="sm" round />
          <div className="hc-grow" style={{ minWidth: 0 }}>
            <div className="hc-row" style={{ minWidth: 0, gap: 6 }}>
              <div className="hc-truncate" style={{ fontWeight: "var(--hc-fw-medium)" }}>
                {currentThread?.title || agent?.name || t("chat.title")}
              </div>
              {isQuick ? <Tag tone="brand">{t("chat.quickChat")}</Tag> : null}
            </div>
            <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
              {agent?.state === "running" ? t("common.running") : t("common.stopped")}
              {currentThread?.last_active
                ? ` · ${formatRelative(currentThread.last_active)}`
                : ""}
            </div>
          </div>
          <IconButton
            size="sm"
            label={t("chat.searchMessages")}
            icon={<Search size={14} />}
            onClick={() => setSearchOpen((open) => !open)}
          />
          <Button
            size="sm"
            variant="ghost"
            icon={<Plus size={14} />}
            onClick={() => void handleNew()}
          >
            {t("chat.newChat")}
          </Button>
        </div>

        {searchOpen ? (
          <div className="hc-chat__search">
            <Input
              size="sm"
              value={searchQuery}
              icon={<Search size={13} />}
              placeholder={t("chat.searchPlaceholder")}
              onChange={(event) => setSearchQuery(event.target.value)}
            />
            <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
              {t("chat.searchMatches", { count: filteredMessages.length })}
            </span>
          </div>
        ) : null}

        <div className="hc-chat__scroll" ref={scrollRef} onScroll={onScroll}>
          <PluginSurfaceSlot
            slot="chat.messages.top"
            context={{ agentId: agentId ?? null, threadId }}
          />
          {session.loading ? (
            <div style={{ display: "flex", justifyContent: "center", padding: 24 }}>
              <Spinner large />
            </div>
          ) : session.messages.length === 0 ? (
            <div className="hc-chat__empty">
              <Empty
                icon={<MessageSquare size={20} />}
                title={t("chat.emptyTitle")}
                description={
                notReady
                  ? t("chat.notReadyDesc")
                  : isQuick
                    ? t("chat.quickChatDesc")
                    : t("chat.emptyDesc")
              }
              />
            </div>
          ) : (
            <div className="hc-chat__stream">
              {searchQuery.trim() && filteredMessages.length === 0 ? (
                <div className="hc-chat__empty">
                  <Empty icon={<Search size={18} />} title={t("chat.searchNoResults")} />
                </div>
              ) : null}
              {filteredMessages.map((message) => (
                <MessageBubble
                  key={message.id}
                  message={message}
                  agentName={agent?.name ?? t("chat.assistant")}
                  agentIcon={agent?.icon_url}
                  timeZone={timeZone}
                  agentId={agentId}
                  threadId={currentThread?.thread_id ?? threadId ?? null}
                />
              ))}
            </div>
          )}
        </div>

        {!atBottom ? (
          <button
            type="button"
            className="hc-chat__jump"
            aria-label={t("chat.scrollToBottom")}
            title={t("chat.scrollToBottom")}
            onClick={() => {
              const node = scrollRef.current;
              if (!node) return;
              node.scrollTop = node.scrollHeight;
              stickToBottom.current = true;
              setAtBottom(true);
            }}
          >
            <ArrowDown size={16} />
          </button>
        ) : null}

        {session.hitl ? (
          <div style={{ padding: "0 var(--hc-sp-md) var(--hc-sp-xs)" }}>
            <div className="hc-card hc-card--pad" style={{ borderColor: "var(--hc-warning)" }}>
              <div className="hc-row" style={{ marginBottom: 6 }}>
                <ShieldQuestion size={16} style={{ color: "var(--hc-warning)" }} />
                <strong style={{ fontSize: "var(--hc-fs-sm)" }}>
                  {session.hitl.question ? t("chat.questionTitle") : t("chat.approvalTitle")}
                </strong>
              </div>
              <div style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-2)" }}>
                {session.hitl.question ||
                  session.hitl.action_requests
                    ?.map((request) => request.description || request.name)
                    .join("；") ||
                  t("chat.approvalDesc")}
              </div>
              <div className="hc-row" style={{ marginTop: 10, flexWrap: "wrap" }}>
                {session.hitl.options?.length ? (
                  session.hitl.options.map((option) => (
                    <Button
                      key={option}
                      size="sm"
                      variant="secondary"
                      onClick={() => void resolveHitl("respond", option)}
                    >
                      {option}
                    </Button>
                  ))
                ) : (
                  <>
                    <Button
                      size="sm"
                      variant="primary"
                      onClick={() => void resolveHitl("approve")}
                    >
                      {t("chat.approve")}
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={() => void resolveHitl("reject")}
                    >
                      {t("chat.reject")}
                    </Button>
                  </>
                )}
              </div>
            </div>
          </div>
        ) : null}

        {session.error ? (
          <div style={{ padding: "0 var(--hc-sp-md) 6px" }}>
            <Tag tone="danger">{session.error}</Tag>
          </div>
        ) : null}

        {queue.items.length > 0 ? (
          <div className="hc-chat__queue" aria-label={t("chat.queued")}>
            {queue.items.map((item) => (
              <span className="hc-chat__queue-item" key={item.id}>
                <span className="hc-truncate">{item.text || t("chat.attachment")}</span>
                <IconButton
                  size="sm"
                  label={t("chat.queueRemove")}
                  icon={<span aria-hidden="true">×</span>}
                  onClick={() => queue.remove(item.id)}
                />
              </span>
            ))}
          </div>
        ) : null}

        <Composer
          agentId={agentId}
          disabled={Boolean(notReady)}
          streaming={session.streaming}
          quick={isQuick}
          onSend={(text, attachments) => void handleSend(text, attachments)}
          onStop={session.cancel}
        />
      </div>

      <Modal
        open={Boolean(renameTarget)}
        onClose={() => setRenameTarget(null)}
        title={t("chat.rename")}
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setRenameTarget(null)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void handleRename()}>
              {t("common.save")}
            </Button>
          </>
        }
      >
        <Input
          value={renameValue}
          onChange={(event) => setRenameValue(event.target.value)}
          placeholder={t("chat.newChat")}
          aria-label={t("chat.rename")}
        />
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("chat.deleteSession")}
        description={t("chat.deleteConfirm")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void handleDelete()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
