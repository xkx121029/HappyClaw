import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";

import { baoApi } from "@/api/bao";
import type { BaoChatMessage, BaoOverview } from "@/api/bao";
import type { BaoTask } from "@/api/types";
import { Mascot } from "@/components/mascot";
import { useBao } from "@/pages/bao/BaoContext";
import "../bao/mobileBao.css";

type Tone = "ok" | "warn" | "danger" | "accent" | "default";

const TASK_TONE: Record<string, Tone> = {
  done: "ok",
  completed: "ok",
  running: "accent",
  dispatched: "accent",
  awaiting: "warn",
  pending: "warn",
  failed: "danger",
  error: "danger",
};

function formatTime(epochSeconds: number): string {
  if (!epochSeconds) return "";
  const date = new Date(epochSeconds * 1000);
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

export default function MobileBaoPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { name, settings } = useBao();
  const [overview, setOverview] = useState<BaoOverview | null>(null);
  const [tasks, setTasks] = useState<BaoTask[]>([]);
  const [messages, setMessages] = useState<BaoChatMessage[]>([]);
  const [draft, setDraft] = useState("");
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [sending, setSending] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  const taskLabels = useMemo<Record<string, string>>(
    () => ({
      done: t("mobile.bao.taskDone"),
      completed: t("mobile.bao.taskDone"),
      running: t("mobile.bao.taskRunning"),
      dispatched: t("mobile.bao.taskDispatched"),
      awaiting: t("mobile.bao.taskAwaiting"),
      pending: t("mobile.bao.taskPending"),
      failed: t("mobile.bao.taskFailed"),
      error: t("mobile.bao.taskFailed"),
      cancelled: t("mobile.bao.taskCancelled"),
    }),
    [t],
  );

  const loadAll = useCallback(async () => {
    setFailed(false);
    try {
      const [nextOverview, nextTasks, history] = await Promise.all([
        baoApi.overview(10),
        baoApi.tasks({ limit: 8, ack: false }),
        baoApi.chatHistory(80),
      ]);
      setOverview(nextOverview);
      setTasks(nextTasks.tasks);
      setMessages(history.messages ?? []);
    } catch {
      setFailed(true);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    const element = scrollRef.current;
    if (element) element.scrollTo({ top: element.scrollHeight, behavior: "smooth" });
  }, [messages, sending]);

  const send = async () => {
    const text = draft.trim();
    if (!text || sending) return;
    setDraft("");
    setSending(true);
    try {
      const response = await baoApi.chat({ text, scope: "global" });
      setMessages(response.messages ?? []);
      if (response.dispatch) {
        setOverview(await baoApi.overview(10).catch(() => overview));
      }
      if (response.task) {
        const nextTasks = await baoApi.tasks({ limit: 8, ack: false }).catch(() => null);
        if (nextTasks) setTasks(nextTasks.tasks);
      }
    } catch {
      setDraft(text);
    } finally {
      setSending(false);
    }
  };

  const totals = overview?.totals;
  const running = totals?.running_agents ?? 0;
  const awaiting = totals?.awaiting_user ?? 0;
  const statusText = settings?.proactive_muted
    ? t("mobile.bao.muted")
    : awaiting > 0
      ? t("mobile.bao.awaitingTasks", { n: awaiting })
      : running > 0
        ? t("mobile.bao.runningAgents", { n: running })
        : t("mobile.bao.standby");

  return (
    <div className="m-chat">
      <header className="m-chat-head">
        <span style={{ width: 8 }} />
        <div className="m-chat-head-main">
          <div className="m-chat-head-name">{name}</div>
          <div className="m-chat-head-sub">{statusText}</div>
        </div>
        <button type="button" className="m-iconbtn" aria-label={t("common.refresh")} onClick={() => void loadAll()}>
          <span aria-hidden>↻</span>
        </button>
      </header>

      <div className="m-chat-scroll" ref={scrollRef}>
        <div className="m-bao-hero">
          <div className="m-bao-halo">
            <Mascot size={112} label={name} />
          </div>
          <div className="m-bao-name">{name}</div>
          <div className="m-bao-status">{statusText}</div>
        </div>

        {loading ? (
          <div className="m-hint">{t("bao.loading")}</div>
        ) : failed && !overview ? (
          <div className="m-empty">
            <div className="m-empty-title">{t("mobile.bao.unreachableTitle")}</div>
            <div className="m-empty-desc">{t("mobile.bao.unreachableDesc")}</div>
            <button type="button" className="m-btn m-btn--primary" onClick={() => void loadAll()}>
              {t("common.retry")}
            </button>
          </div>
        ) : (
          <>
            <div className="m-stats m-mt16">
              <div className="m-stat">
                <div className="m-stat-value">{totals?.projects ?? 0}</div>
                <div className="m-stat-label">{t("mobile.bao.projects")}</div>
              </div>
              <div className="m-stat">
                <div className="m-stat-value">{running}</div>
                <div className="m-stat-label">{t("mobile.bao.inProgress")}</div>
              </div>
              <div className="m-stat">
                <div className="m-stat-value">{awaiting}</div>
                <div className="m-stat-label">{t("mobile.bao.awaiting")}</div>
              </div>
            </div>

            {tasks.length > 0 ? (
              <div className="m-section">
                <div className="m-section-head">
                  <div className="m-section-title">{t("mobile.bao.recentTasks")}</div>
                  <span className="m-section-more">{t("mobile.bao.taskCount", { n: tasks.length })}</span>
                </div>
                <div className="m-task-strip">
                  {tasks.map((task) => (
                    <button
                      type="button"
                      key={task.id}
                      className="m-task-mini"
                      onClick={() => navigate(`/mobile/sessions`)}
                    >
                      <div className="m-task-mini-title">{task.task_text}</div>
                      <div className="m-task-mini-meta">
                        <span className={`m-chip m-chip--${TASK_TONE[task.status] ?? "default"}`}>
                          {taskLabels[task.status] ?? task.status}
                        </span>
                        <span className="m-truncate">{task.agent_name}</span>
                      </div>
                    </button>
                  ))}
                </div>
              </div>
            ) : null}

            <div className="m-section">
              <div className="m-section-head">
                <div className="m-section-title">{t("mobile.bao.chatWith", { name })}</div>
              </div>
              {messages.length === 0 ? (
                <div className="m-empty">
                  <div className="m-empty-title">{t("mobile.bao.noChatTitle")}</div>
                  <div className="m-empty-desc">{t("mobile.bao.noChatDesc")}</div>
                </div>
              ) : (
                <div className="m-bao-chat">
                  {messages.map((message) => (
                    <div
                      key={message.id}
                      className={message.role === "user" ? "m-bao-msg m-bao-msg--user" : "m-bao-msg m-bao-msg--bao"}
                    >
                      {message.text}
                      <div className="m-hint" style={{ marginTop: 4, opacity: 0.7 }}>
                        {formatTime(message.created_at)}
                      </div>
                    </div>
                  ))}
                  {sending ? <div className="m-chat-status">{t("mobile.bao.thinking", { name })}</div> : null}
                </div>
              )}
            </div>
          </>
        )}
      </div>

      <div className="m-chat-composer">
        <textarea
          className="m-input"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          placeholder={t("mobile.bao.composerPlaceholder", { name })}
          disabled={sending}
          rows={2}
        />
        <button type="button" className="m-btn m-btn--primary" disabled={sending || !draft.trim()} onClick={() => void send()}>
          {sending ? t("mobile.bao.waitingReply") : t("bao.send")}
        </button>
      </div>
    </div>
  );
}
