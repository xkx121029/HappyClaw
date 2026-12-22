import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowRight,
  BookOpen,
  CalendarClock,
  MessageSquare,
  Sparkles,
  Users,
} from "lucide-react";
import { threadsApi } from "@/api/agents";
import type { Thread } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { StatTile } from "@/components/StatTile";
import { Avatar, Button, Empty, Skeleton, Tag } from "@/ui";
import { formatRelative } from "@/lib/format";
import { useActiveAgent, useAgents } from "@/stores/agents";
import { PluginSurfaceSlot } from "@/plugins/surfaces";

function greetingKey(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "home.greetingMorning";
  if (hour < 18) return "home.greetingAfternoon";
  return "home.greetingEvening";
}

export default function HomePage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { agents, activeId, loading } = useAgents();
  const activeAgent = useActiveAgent();
  const [threads, setThreads] = useState<Thread[]>([]);
  const [threadsLoading, setThreadsLoading] = useState(false);

  useEffect(() => {
    if (!activeId) {
      setThreads([]);
      return;
    }
    let alive = true;
    setThreadsLoading(true);
    threadsApi
      .list(activeId, 12)
      .then((list) => {
        if (alive) setThreads(list);
      })
      .catch(() => {
        if (alive) setThreads([]);
      })
      .finally(() => {
        if (alive) setThreadsLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [activeId]);

  const running = agents.filter((agent) => agent.state === "running");
  const unread = agents.reduce((sum, agent) => sum + (agent.unread_count ?? 0), 0);
  const awaiting = useMemo(() => threads.filter((thread) => thread.awaiting_user), [threads]);

  const quickActions = [
    {
      key: "chat",
      icon: MessageSquare,
      title: t("home.newChat"),
      desc: t("home.newChatDesc"),
      to: activeId ? `/chat/${activeId}` : "/chat",
    },
    {
      key: "experts",
      icon: Users,
      title: t("home.experts"),
      desc: t("home.expertsDesc"),
      to: "/experts",
    },
    {
      key: "tasks",
      icon: CalendarClock,
      title: t("home.tasks"),
      desc: t("home.tasksDesc"),
      to: "/tasks",
    },
    {
      key: "resources",
      icon: BookOpen,
      title: t("home.resources"),
      desc: t("home.resourcesDesc"),
      to: "/skills",
    },
  ];

  return (
    <div className="hc-page">
      <PageHeader
        title={`${t(greetingKey())}${activeAgent ? `，${activeAgent.name}` : ""}`}
        description={t("home.subtitle")}
        actions={
          <Button
            variant="primary"
            icon={<Sparkles size={15} />}
            onClick={() => navigate(activeId ? `/chat/${activeId}` : "/chat")}
          >
            {t("home.newChat")}
          </Button>
        }
      />

      <div className="hc-grid hc-grid--4" style={{ marginBottom: "var(--hc-sp-lg)" }}>
        <StatTile
          label={t("home.statExperts")}
          value={loading ? "—" : agents.length}
          icon={<Users size={16} />}
          tone="brand"
        />
        <StatTile
          label={t("home.statRunning")}
          value={running.length}
          icon={<Sparkles size={16} />}
          tone="success"
        />
        <StatTile
          label={t("home.statSessions")}
          value={threadsLoading ? "—" : threads.length}
          icon={<MessageSquare size={16} />}
        />
        <StatTile
          label={t("home.statUnread")}
          value={unread}
          icon={<CalendarClock size={16} />}
          tone={unread > 0 ? "warning" : undefined}
        />
      </div>

      <div className="hc-grid hc-grid--4" style={{ marginBottom: "var(--hc-sp-lg)" }}>
        {quickActions.map((action) => {
          const Icon = action.icon;
          return (
            <Link
              key={action.key}
              to={action.to}
              className="hc-card hc-card--pad hc-card--hover"
              style={{ display: "flex", flexDirection: "column", gap: 8, color: "inherit" }}
            >
              <span
                className="hc-empty__icon"
                style={{ width: 32, height: 32, borderRadius: "var(--hc-r-md)" }}
              >
                <Icon size={16} />
              </span>
              <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{action.title}</div>
              <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
                {action.desc}
              </div>
            </Link>
          );
        })}
      </div>

      <div className="hc-grid hc-grid--2">
        <SectionCard
          title={t("home.recent")}
          actions={
            <Button size="sm" variant="ghost" onClick={() => navigate("/chat")}>
              {t("home.viewAll")}
            </Button>
          }
          padded={false}
        >
          {threadsLoading ? (
            <div className="hc-stack" style={{ padding: 16 }}>
              <Skeleton height={16} />
              <Skeleton height={16} />
              <Skeleton height={16} />
            </div>
          ) : threads.length === 0 ? (
            <Empty
              icon={<MessageSquare size={18} />}
              title={t("home.recentEmpty")}
              action={
                <Button size="sm" variant="soft" onClick={() => navigate("/chat")}>
                  {t("home.newChat")}
                </Button>
              }
            />
          ) : (
            <div className="hc-list">
              {threads.slice(0, 6).map((thread) => (
                <button
                  key={thread.thread_id}
                  type="button"
                  className="hc-list-row hc-list-row--interactive"
                  style={{ width: "100%", textAlign: "left" }}
                  onClick={() =>
                    navigate(`/chat/${activeId}/${thread.thread_id}`)
                  }
                >
                  <Avatar name={thread.title || t("common.session")} size="sm" />
                  <div className="hc-grow" style={{ minWidth: 0 }}>
                    <div className="hc-truncate" style={{ fontSize: "var(--hc-fs-sm)" }}>
                      {thread.title || t("chat.newChat")}
                    </div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {formatRelative(thread.last_active || thread.created_at)}
                    </div>
                  </div>
                  {thread.awaiting_user ? <Tag tone="warning">{t("home.inbox")}</Tag> : null}
                  {thread.unread_count ? <Tag tone="brand">{thread.unread_count}</Tag> : null}
                  <ArrowRight size={14} style={{ color: "var(--hc-text-4)" }} />
                </button>
              ))}
            </div>
          )}
        </SectionCard>

        <div className="hc-stack" style={{ gap: "var(--hc-sp-sm)" }}>
          <SectionCard title={t("home.activity")} padded={false}>
            {running.length === 0 ? (
              <Empty icon={<Sparkles size={18} />} title={t("home.activityEmpty")} />
            ) : (
              <div className="hc-list">
                {running.map((agent) => (
                  <div key={agent.agent_id} className="hc-list-row">
                    <Avatar name={agent.name} src={agent.icon_url} size="sm" />
                    <div className="hc-grow hc-truncate">{agent.name}</div>
                    <Tag tone="success">{t("common.running")}</Tag>
                  </div>
                ))}
              </div>
            )}
          </SectionCard>

          <SectionCard title={t("home.inbox")} padded={false}>
            {awaiting.length === 0 ? (
              <Empty icon={<CalendarClock size={18} />} title={t("home.inboxEmpty")} />
            ) : (
              <div className="hc-list">
                {awaiting.map((thread) => (
                  <button
                    key={thread.thread_id}
                    type="button"
                    className="hc-list-row hc-list-row--interactive"
                    style={{ width: "100%", textAlign: "left" }}
                    onClick={() => navigate(`/chat/${activeId}/${thread.thread_id}`)}
                  >
                    <div className="hc-grow hc-truncate">
                      {thread.title || t("chat.newChat")}
                    </div>
                    <Tag tone="warning">{t("common.pending")}</Tag>
                  </button>
                ))}
              </div>
            )}
          </SectionCard>
        </div>
      </div>
      <PluginSurfaceSlot slot="home.sidebar" context={{ agentId: activeId }} />
    </div>
  );
}
