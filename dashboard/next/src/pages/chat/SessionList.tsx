import { useTranslation } from "react-i18next";
import { MessageSquare, Pencil, Plus, Trash2 } from "lucide-react";
import type { Thread } from "@/api/types";
import { Button, Empty, IconButton, Skeleton } from "@/ui";
import { formatRelative } from "@/lib/format";

function isToday(timestamp: number): boolean {
  const date = new Date(timestamp < 1e12 ? timestamp * 1000 : timestamp);
  const now = new Date();
  return (
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate()
  );
}

export function SessionList({
  threads,
  activeThreadId,
  loading,
  onSelect,
  onNew,
  onRename,
  onDelete,
}: {
  threads: Thread[];
  activeThreadId: string | null;
  loading: boolean;
  onSelect: (threadId: string) => void;
  onNew: () => void;
  onRename: (thread: Thread) => void;
  onDelete: (thread: Thread) => void;
}) {
  const { t } = useTranslation();
  const today = threads.filter((thread) => isToday(thread.last_active));
  const earlier = threads.filter((thread) => !isToday(thread.last_active));

  const renderGroup = (label: string, rows: Thread[]) => {
    if (rows.length === 0) return null;
    return (
      <div style={{ marginBottom: 8 }}>
        <div className="hc-sidebar__group-label" style={{ padding: "4px 8px" }}>
          {label}
        </div>
        {rows.map((thread) => (
          <div
            key={thread.thread_id}
            className="hc-session"
            aria-current={thread.thread_id === activeThreadId}
            onClick={() => onSelect(thread.thread_id)}
            role="button"
            tabIndex={0}
            onKeyDown={(event) => {
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                onSelect(thread.thread_id);
              }
            }}
          >
            <MessageSquare size={14} style={{ flex: "none", color: "var(--hc-text-4)" }} />
            <span className="hc-session__title">{thread.title || t("chat.newChat")}</span>
            <span className="hc-session__actions">
              <IconButton
                label={t("chat.rename")}
                size="sm"
                icon={<Pencil size={12} />}
                onClick={(event) => {
                  event.stopPropagation();
                  onRename(thread);
                }}
              />
              <IconButton
                label={t("chat.deleteSession")}
                size="sm"
                icon={<Trash2 size={12} />}
                onClick={(event) => {
                  event.stopPropagation();
                  onDelete(thread);
                }}
              />
            </span>
          </div>
        ))}
      </div>
    );
  };

  return (
    <aside className="hc-chat__aside">
      <div className="hc-chat__aside-head">
        <Button
          variant="soft"
          size="sm"
          block
          icon={<Plus size={14} />}
          onClick={onNew}
        >
          {t("chat.newChat")}
        </Button>
      </div>
      <div className="hc-chat__aside-list">
        {loading ? (
          <div className="hc-stack" style={{ padding: 8 }}>
            <Skeleton height={16} />
            <Skeleton height={16} />
            <Skeleton height={16} />
          </div>
        ) : threads.length === 0 ? (
          <Empty icon={<MessageSquare size={18} />} title={t("chat.sessionsEmpty")} />
        ) : (
          <>
            {renderGroup(t("chat.today"), today)}
            {renderGroup(t("chat.earlier"), earlier)}
          </>
        )}
      </div>
      <div style={{ padding: 8, borderTop: "1px solid var(--hc-border-1)" }}>
        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
          {threads.length > 0
            ? `${threads.length} ${t("chat.sessions")}${
                threads[0]?.last_active ? ` · ${formatRelative(threads[0].last_active)}` : ""
              }`
            : t("chat.sessionsEmpty")}
        </div>
      </div>
    </aside>
  );
}
