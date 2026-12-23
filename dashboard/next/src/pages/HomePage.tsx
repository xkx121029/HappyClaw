import { useEffect, useMemo, useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  BookOpen,
  CalendarClock,
  FileText,
  Hand,
  MessageSquare,
  MessageSquareText,
  Puzzle,
  Radar,
  RefreshCw,
  Smartphone,
  Users,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { PageHeader } from "@/components/PageHeader";
import { Button, Switch } from "@/ui";
import { useActiveAgent, useAgents } from "@/stores/agents";
import { PluginSurfaceSlot } from "@/plugins/surfaces";
import ActivityCore from "./home/ActivityCore";
import { ConversationPeek } from "./home/ConversationPeek";
import { InboxPanel } from "./home/InboxPanel";
import { SessionQuickMenu } from "./home/SessionQuickMenu";
import { useHomeActivity } from "./home/useHomeActivity";
import { useHomeInbox } from "./home/useHomeInbox";
import { useMediaQuery } from "./home/useMediaQuery";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import type { InboxItem } from "./home/homeInboxModel";
import type {
  HomeEvent,
  HomeEventKind,
  HomeSession,
  RingSegment,
} from "./home/homeActivityModel";
import "./home/home.css";

/** Live activity is a side block; the inbox owns the main column. */
const SIDE_FEED_LIMIT = 16;
/** Local preference: keep the decorative background layer or not. */
const CORE_STORAGE_KEY = "happyclaw.home.core";
const TONE_WINDOW_MS = 6_000;

const KIND_ICONS: Record<HomeEventKind, LucideIcon> = {
  turn: MessageSquareText,
  tool: Wrench,
  file: FileText,
  device: Smartphone,
  plugin: Puzzle,
  error: AlertTriangle,
  hitl: Hand,
};

function greetingKey(): string {
  const hour = new Date().getHours();
  if (hour < 12) return "home.greetingMorning";
  if (hour < 18) return "home.greetingAfternoon";
  return "home.greetingEvening";
}

function formatDuration(ms: number | undefined): string {
  if (!ms || ms < 0) return "";
  if (ms < 1000) return `${Math.round(ms)}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  return `${Math.round(ms / 60_000)}m`;
}

function useRelativeTime() {
  const { t } = useTranslation();
  return (at: number, now: number): string => {
    if (!at) return "";
    const seconds = Math.max(1, Math.round((now - at) / 1000));
    if (seconds < 60) return t("home.time.seconds", { count: seconds });
    const minutes = Math.round(seconds / 60);
    if (minutes < 60) return t("home.time.minutes", { count: minutes });
    const hours = Math.round(minutes / 60);
    if (hours < 24) return t("home.time.hours", { count: hours });
    return t("home.time.days", { count: Math.round(hours / 24) });
  };
}

function sessionStatusKey(session: HomeSession): "running" | "awaiting" | "idle" {
  if (session.awaitingUser) return "awaiting";
  if (session.turnActive) return "running";
  return "idle";
}

function EventRow({
  event,
  now,
  relativeTime,
}: {
  event: HomeEvent;
  now: number;
  relativeTime: (at: number, now: number) => string;
}) {
  const { t } = useTranslation();
  const Icon = KIND_ICONS[event.kind] ?? Wrench;
  const duration = formatDuration(event.durationMs);
  return (
    <li className="hc-home-event" data-kind={event.kind}>
      <span className="hc-home-event__icon" data-kind={event.kind}>
        <Icon size={15} strokeWidth={1.8} />
      </span>
      <div className="hc-home-event__body">
        <div className="hc-home-event__top">
          <span className="hc-home-event__kind">
            {t(`home.events.${event.kind}`)}
          </span>
          {event.toolName && (
            <code className="hc-home-event__tool">{event.toolName}</code>
          )}
          <span className="hc-home-event__status" data-status={event.status}>
            {t(`home.status.${event.status}`)}
            {duration ? ` · ${duration}` : ""}
          </span>
        </div>
        {event.detail && (
          <p className="hc-home-event__detail" title={event.detail}>
            {event.detail}
          </p>
        )}
        <div className="hc-home-event__meta">
          <span>{event.agentName}</span>
          <span className="hc-home-meta-divider">·</span>
          <span className="hc-home-event__thread">{event.threadTitle}</span>
          <span className="hc-home-meta-divider">·</span>
          <span>{relativeTime(event.at, now)}</span>
        </div>
      </div>
    </li>
  );
}

export default function HomePage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const isMobile = useMediaQuery("(max-width: 767px)");
  const side = useResizableWidth({
    key: "hc.home.sideWidth",
    initial: 330,
    min: 260,
    max: 520,
  });
  const {
    activity,
    sessions,
    ringSessions,
    events,
    offline,
    watchedThreads,
    ratePerMinute,
    ticks,
    links,
    sendMessage,
    cancelTurn,
    refresh,
  } = useHomeActivity();
  const inbox = useHomeInbox();
  const relativeTime = useRelativeTime();
  const now = Date.now();
  const [peekOpen, setPeekOpen] = useState(false);
  const [peekTarget, setPeekTarget] = useState<HomeSession | null>(null);
  const [menu, setMenu] = useState<{
    segment: RingSegment;
    x: number;
    y: number;
  } | null>(null);
  const [coreEnabled, setCoreEnabled] = useState(() => {
    try {
      return window.localStorage.getItem(CORE_STORAGE_KEY) !== "off";
    } catch {
      return true;
    }
  });

  const toggleCore = (next: boolean) => {
    setCoreEnabled(next);
    try {
      window.localStorage.setItem(CORE_STORAGE_KEY, next ? "on" : "off");
    } catch {
      // Storage may be unavailable in private mode; the toggle still works.
    }
  };

  const activeSessions = useMemo(
    () => sessions.filter((session) => session.turnActive || session.awaitingUser),
    [sessions],
  );
  const coreLabels = useMemo(
    () => ({
      running: t("home.sessions.running"),
      awaiting: t("home.sessions.awaiting"),
      idle: t("home.sessions.idle"),
      overflow: (count: number) => t("home.core.overflow", { count }),
      actions: {
        think: t("home.core.action.think"),
        text: t("home.core.action.text"),
        done: t("home.core.action.done"),
        error: t("home.core.action.error"),
      },
      link: {
        relay: t("home.core.link.relay"),
        summary: t("home.core.link.summary"),
        handoff: t("home.core.link.handoff"),
      },
    }),
    [t],
  );
  const visibleEvents = events.slice(0, SIDE_FEED_LIMIT);
  const hasActivity = visibleEvents.length > 0 || activeSessions.length > 0;
  /**
   * The most recent conversation, used for the landing page's primary action.
   * "Continue" guesses their intent from real activity.
   */
  const latestSession = sessions[0] ?? null;
  const continueTarget = latestSession
    ? `/chat/${latestSession.agentId}/${latestSession.threadId}`
    : null;
  const openInboxThread = (item: InboxItem) => {
    if (!item.agentId || !item.threadId) return;
    navigate(`/chat/${item.agentId}/${item.threadId}`);
  };

  /** Platform + project scope of the ring, from the real agent aggregation. */
  const ringScope = useMemo(() => {
    const seen = new Set<string>();
    let threads = 0;
    for (const segment of ringSessions) {
      seen.add(segment.agentId);
      threads += Math.max(1, segment.threadIds.length);
    }
    return { agents: seen.size, threads };
  }, [ringSessions]);

  // The popover follows the newest event's thread, even if the session poll
  // has already rotated it out of the visible list.
  const focusSession = useMemo<HomeSession | null>(() => {
    const latest = events[0];
    if (latest) {
      const known = sessions.find(
        (session) =>
          session.agentId === latest.agentId &&
          session.threadId === latest.threadId,
      );
      if (known) return known;
      return {
        agentId: latest.agentId,
        agentName: latest.agentName,
        threadId: latest.threadId,
        title: latest.threadTitle,
        lastActive: latest.at,
        turnActive: latest.status === "running",
        awaitingUser: false,
      };
    }
    return sessions[0] ?? null;
  }, [events, sessions]);

  // The newest conversation that still owns an arc rotates to the slot.
  const frontThreadId = useMemo(() => {
    const keys = new Set<string>();
    for (const segment of ringSessions) {
      for (const threadId of segment.threadIds) keys.add(threadId);
    }
    for (let i = ticks.length - 1; i >= 0; i -= 1) {
      if (keys.has(ticks[i].threadId)) return ticks[i].threadId;
    }
    return focusSession?.threadId ?? null;
  }, [ringSessions, ticks, focusSession]);

  const openPeekFor = (segment: RingSegment) => {
    if (!segment.threadId) return;
    setPeekTarget({
      agentId: segment.agentId,
      agentName: segment.agentName,
      threadId: segment.threadId,
      title: segment.title,
      lastActive: 0,
      turnActive: segment.turnActive,
      awaitingUser: segment.awaitingUser,
    });
    setPeekOpen(true);
  };

  const lastTick = ticks[ticks.length - 1];
  const liveTone =
    lastTick && now - lastTick.at < TONE_WINDOW_MS ? lastTick.tone : "idle";

  useEffect(() => {
    if (!peekOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setPeekOpen(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [peekOpen]);

  const stats = [
    {
      key: "pending",
      label: t("home.stats.pending"),
      value: inbox.counts.total,
      danger: inbox.counts.total > 0,
    },
    {
      key: "pairing",
      label: t("home.stats.pairing"),
      value: inbox.counts.pairing,
      danger: false,
    },
    {
      key: "questions",
      label: t("home.stats.questions"),
      value: inbox.counts.question + inbox.counts.approval,
      danger: false,
    },
    {
      key: "tasks",
      label: t("home.stats.tasks"),
      value: inbox.counts.task,
      danger: inbox.counts.failed > 0,
    },
    {
      key: "activeTurns",
      label: t("home.stats.activeTurns"),
      value: activity?.active_turns ?? 0,
      danger: false,
    },
    {
      key: "rate",
      label: t("home.stats.rate"),
      value: ratePerMinute,
      danger: false,
    },
  ];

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

  const refreshAll = () => {
    refresh();
    inbox.refresh();
  };

  return (
    <>
      <div className="hc-page hc-home">
        <PageHeader
          title={`${t(greetingKey())}${activeAgent ? `，${activeAgent.name}` : ""}`}
          description={t("home.subtitle")}
          actions={
            <div className="hc-home__toolbar">
              {/* The ring is decorative chrome that only exists on wide screens;
                  its toggle would be a dead control on a phone. */}
              {!isMobile && (
                <label className="hc-home__core-toggle">
                  <Switch
                    checked={coreEnabled}
                    onChange={toggleCore}
                    label={t("home.core.toggle")}
                  />
                  <span>{t("home.core.toggle")}</span>
                </label>
              )}
              <Button
                size="sm"
                variant="secondary"
                icon={<RefreshCw size={14} strokeWidth={1.8} />}
                onClick={refreshAll}
                aria-label={isMobile ? t("home.refresh") : undefined}
              >
                {!isMobile && t("home.refresh")}
              </Button>
              <Button
                variant="primary"
                icon={<MessageSquareText size={15} strokeWidth={1.8} />}
                onClick={() => navigate(continueTarget ?? "/chat")}
              >
                {continueTarget ? t("home.continueSession") : t("home.startChat")}
              </Button>
            </div>
          }
        />

        <div className="hc-home__page">
          {(offline || inbox.offline) && (
            <div className="hc-home__offline" role="status">
              <AlertTriangle size={14} strokeWidth={1.8} />
              <span>{t("home.offline")}</span>
            </div>
          )}

          <div className="hc-home__core-legend">
            <span className="hc-home__live-badge">
              {t("home.core.segments", { count: ringSessions.length })}
            </span>
            {ringScope.threads > 0 && (
              <span className="hc-home__legend-scope">
                {t("home.core.scope", ringScope)}
              </span>
            )}
            <span className="hc-home__legend-hint">{t("home.core.hint")}</span>
          </div>

          <div className="hc-home__stats">
            {stats.map((stat) => (
              <div
                key={stat.key}
                className="hc-home__stat"
                data-danger={stat.danger}
              >
                <span className="hc-home__stat-value">{stat.value}</span>
                <span className="hc-home__stat-label">{stat.label}</span>
              </div>
            ))}
          </div>

          <div className="hc-home__quick">
            {quickActions.map((action) => {
              const Icon = action.icon;
              return (
                <Link
                  key={action.key}
                  to={action.to}
                  className="hc-card hc-card--pad hc-card--hover hc-home__quick-card"
                >
                  <span className="hc-home__quick-icon">
                    <Icon size={16} />
                  </span>
                  <span className="hc-home__quick-title">{action.title}</span>
                  <span className="hc-home__quick-desc">{action.desc}</span>
                </Link>
              );
            })}
          </div>

          <div
            className="hc-home__terminal"
            style={{ ["--hc-home-side-w" as string]: `${side.width}px` }}
          >
            <InboxPanel
              items={inbox.items}
              counts={inbox.counts}
              loading={inbox.loading}
              error={inbox.error}
              now={now}
              relativeTime={relativeTime}
              onRefresh={inbox.refresh}
              onApprove={inbox.approvePairing}
              onReject={inbox.rejectPairing}
              onAnswer={inbox.answerQuestion}
              onAck={inbox.ackTask}
              onFollowUp={inbox.followUpTask}
              onOpenThread={openInboxThread}
            />

            <aside className="hc-home__side">
              <div
                className="hc-resize hc-resize--left hc-home__resize"
                {...side.handleProps(-1)}
                aria-label={t("shell.resize")}
              />
              <div className="hc-home__box">
                <div className="hc-home__section-head">
                  <h2 className="hc-home__section-title">{t("home.feed.title")}</h2>
                  <span className="hc-home__live-badge" data-live={hasActivity}>
                    <span className="hc-home__live-dot" data-live={hasActivity} />
                    {hasActivity ? t("home.feed.live") : t("home.feed.idle")}
                  </span>
                </div>
                {visibleEvents.length === 0 ? (
                  <p className="hc-home__empty-text">{t("home.feed.emptyHint")}</p>
                ) : (
                  <ol className="hc-home__feed" data-compact="true">
                    {visibleEvents.map((event) => (
                      <EventRow
                        key={event.id}
                        event={event}
                        now={now}
                        relativeTime={relativeTime}
                      />
                    ))}
                  </ol>
                )}
              </div>

              <div className="hc-home__box">
                <div className="hc-home__section-head">
                  <h2 className="hc-home__section-title">{t("home.sessions.title")}</h2>
                </div>
                {sessions.length === 0 ? (
                  <p className="hc-home__empty-text">{t("home.sessions.empty")}</p>
                ) : (
                  <ul className="hc-home__sessions">
                    {sessions.map((session) => {
                      const status = sessionStatusKey(session);
                      return (
                        <li key={`${session.agentId}:${session.threadId}`}>
                          <button
                            type="button"
                            className="hc-home-session"
                            onClick={() =>
                              navigate(
                                `/chat/${session.agentId}/${session.threadId}`,
                              )
                            }
                          >
                            <span
                              className="hc-home-session__dot"
                              data-status={status}
                            />
                            <span className="hc-home-session__body">
                              <span
                                className="hc-home-session__title"
                                title={session.title}
                              >
                                {session.title}
                              </span>
                              <span className="hc-home-session__meta">
                                <span>{session.agentName}</span>
                                <span className="hc-home-meta-divider">·</span>
                                <span>{t(`home.sessions.${status}`)}</span>
                                {session.lastActive > 0 && (
                                  <>
                                    <span className="hc-home-meta-divider">·</span>
                                    <span>
                                      {t("home.sessions.lastActive", {
                                        time: relativeTime(session.lastActive, now),
                                      })}
                                    </span>
                                  </>
                                )}
                              </span>
                            </span>
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>

              <PluginSurfaceSlot slot="home.sidebar" context={{ agentId: activeId }} />
            </aside>
          </div>

          <p className="hc-home__watching">
            {t("home.core.watching", { count: watchedThreads })}
          </p>
        </div>

        <button
          type="button"
          className="hc-home-trigger"
          data-tone={liveTone}
          data-open={peekOpen}
          aria-label={t("home.core.open")}
          aria-expanded={peekOpen}
          onClick={() => {
            setPeekTarget(null);
            setPeekOpen((value) => !value);
          }}
        >
          <span className="hc-home-trigger__ring" aria-hidden="true" />
          <Radar size={15} strokeWidth={1.9} />
          <span>{t("home.core.openShort")}</span>
        </button>

        <ConversationPeek
          open={peekOpen}
          session={peekTarget ?? focusSession}
          onClose={() => setPeekOpen(false)}
        />

        <SessionQuickMenu
          segment={menu?.segment ?? null}
          anchor={menu ? { x: menu.x, y: menu.y } : null}
          onClose={() => setMenu(null)}
          onSend={sendMessage}
          onStop={cancelTurn}
          onOpenPeek={openPeekFor}
          onLocate={(segment) => {
            if (!segment.threadId) return;
            navigate(`/chat/${segment.agentId}/${segment.threadId}`);
          }}
        />
      </div>

      {/* The ring canvas is a full-viewport fixed layer; mount it only on wide
          screens with the effect enabled so phones never pay for a canvas that
          CSS would hide anyway. */}
      <ActivityCore
        sessions={ringSessions}
        ticks={ticks}
        links={links}
        ratePerMinute={ratePerMinute}
        frontThreadId={frontThreadId}
        labels={coreLabels}
        enabled={coreEnabled && !isMobile}
        onSegmentContextMenu={(segment, x, y) => setMenu({ segment, x, y })}
      />
    </>
  );
}
