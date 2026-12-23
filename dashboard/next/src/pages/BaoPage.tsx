import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { TFunction } from "i18next";
import { Pencil, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useNavigate, useSearchParams } from "react-router-dom";

import {
  baoApi,
  type BaoPlan,
  type BaoProject,
  type BaoRouteDecision,
} from "@/api/bao";
import { ApiError } from "@/api/client";
import { Mascot, mascotStatusInk } from "@/components/mascot";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import { useMediaQuery } from "@/pages/home/useMediaQuery";
import { Button, Checkbox, Select, Spinner, Switch, Tag, Textarea } from "@/ui";
import { BaoPlanCard } from "./bao/BaoPlanCard";
import { useBao } from "./bao/BaoContext";
import { findProject } from "./bao/baoModel";
import type { BaoTaskRecord } from "./bao/baoTaskStore";
import { useBaoChat, useBaoOverview } from "./bao/useBaoData";
import "./bao/bao.css";

const NEW_SESSION = "__new__";

interface ManualTarget {
  projectKey: string | null;
  agentId: string | null;
  threadId: string;
}

const EMPTY_TARGET: ManualTarget = {
  projectKey: null,
  agentId: null,
  threadId: NEW_SESSION,
};

function projectLabel(project: BaoProject, fallback: string): string {
  return project.name || fallback;
}

function formatTime(seconds: number, locale: string): string {
  try {
    return new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(
      new Date(seconds * 1000),
    );
  } catch {
    return "";
  }
}

function agentOptionLabel(agent: BaoProject["agents"][number], t: TFunction): string {
  if (agent.direct_dispatchable === false) {
    return `${agent.name} · ${t("bao.dispatch.teamMemberShort")}`;
  }
  return agent.model_ready ? agent.name : `${agent.name} · ${t("bao.projects.noModel")}`;
}

function agentOptionDisabled(agent: BaoProject["agents"][number]): boolean {
  return !agent.model_ready || agent.direct_dispatchable === false;
}

/**
 * Bao is a page, not a chat with a worker: each turn is a dispatch the Router
 * decided, with the decision, reason, live follow-up and aggregated result.
 */
export default function BaoPage() {
  const { t, i18n } = useTranslation();
  const isMobile = useMediaQuery("(max-width: 767px)");
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { overview, loading, error, reload } = useBaoOverview(true);
  const { messages, send: sendChat } = useBaoChat(true);
  const {
    tasks,
    refreshTasks,
    name,
    appearance: baoLook,
    openNaming,
    muted,
    setMuted,
  } = useBao();

  // The URL is the only scope authority: /bao is global, /bao?project=… is one
  // project's Bao. There is deliberately no in-page scope switch.
  const projectParam = searchParams.get("project") || null;
  const scope: "global" | "project" = projectParam ? "project" : "global";
  const projectKey = projectParam;
  const column = useResizableWidth({
    key: "hc.bao.columnWidth",
    initial: 960,
    min: 520,
    max: 1600,
  });

  const [text, setText] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [sendError, setSendError] = useState<string | null>(null);
  const [plan, setPlan] = useState<BaoPlan | null>(null);
  const [planText, setPlanText] = useState("");
  const [planning, setPlanning] = useState(false);
  const [executingPlan, setExecutingPlan] = useState(false);
  const [planError, setPlanError] = useState<string | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [manual, setManual] = useState<ManualTarget>(EMPTY_TARGET);
  const [ask, setAsk] = useState<{
    text: string;
    decision: BaoRouteDecision;
  } | null>(null);
  const composerRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    const focus = () => composerRef.current?.focus();
    window.addEventListener("happyclaw:bao:focus-composer", focus);
    return () => window.removeEventListener("happyclaw:bao:focus-composer", focus);
  }, []);

  const activeProject = findProject(overview, projectKey);
  const projectMissing = scope === "project" && !!overview && !loading && !activeProject;
  const scopedProjects = useMemo(() => {
    if (!overview) return [];
    if (scope === "project") return activeProject ? [activeProject] : [];
    return overview.projects;
  }, [activeProject, overview, scope]);

  const projectOptions = useMemo(
    () =>
      scopedProjects.map((project) => ({
        value: project.key,
        label: projectLabel(project, t("bao.projects.defaultName")),
      })),
    [scopedProjects, t],
  );

  const manualProject = findProject(overview, manual.projectKey) ?? null;
  const manualAgents = manualProject?.agents ?? [];
  const manualSessions =
    manualProject?.sessions.filter((session) => session.agent_id === manual.agentId) ?? [];

  const pickProject = (key: string | null) => {
    setManual({ projectKey: key, agentId: null, threadId: NEW_SESSION });
  };

  const pickAgent = (agentId: string | null) => {
    setManual((prev) => ({ ...prev, agentId, threadId: NEW_SESSION }));
  };

  const send = async (valueOverride?: string, targetOverride?: ManualTarget | null) => {
    const value = (valueOverride ?? text).trim();
    if (!value || submitting) return;
    if (scope === "project" && !activeProject) {
      setSendError(t("bao.scope.unknownProject", { project: projectKey ?? "" }));
      return;
    }
    const target =
      targetOverride === undefined ? (manualOpen ? manual : null) : targetOverride;
    if (target && !target.agentId) {
      setSendError(t("bao.dispatch.noAgent"));
      return;
    }
    setSubmitting(true);
    setSendError(null);
    try {
      const response = await sendChat({
        text: value,
        scope,
        project_key: scope === "project" ? projectKey : null,
        ...(target?.agentId
          ? {
              agent_id: target.agentId,
              thread_id: target.threadId === NEW_SESSION ? null : target.threadId,
            }
          : {}),
      });

      if (response.needs_target) {
        const decision: BaoRouteDecision = response.decision ?? {
          decided: false,
          needs_target: true,
          reason: {
            code: response.reply_code === "team_member" ? "team_member" : "ambiguous_project",
            params: response.reply_params,
          },
          candidates: response.candidates,
        };
        setAsk({ text: value, decision });
        const firstProject =
          scope === "project"
            ? activeProject
            : findProject(overview, decision.candidates?.projects[0]?.key ?? null) ??
              scopedProjects[0] ??
              null;
        const firstAgent =
          decision.candidates?.agents.find(
            (agent) =>
              agent.project_key === firstProject?.key && agent.direct_dispatchable !== false,
          )?.agent_id ??
          firstProject?.agents.find((agent) => agent.direct_dispatchable !== false)?.agent_id ??
          null;
        setManual({
          projectKey: firstProject?.key ?? null,
          agentId: firstAgent,
          threadId: NEW_SESSION,
        });
        setText("");
        setManualOpen(false);
        return;
      }

      setText("");
      setAsk(null);
      if (target) {
        setManual(EMPTY_TARGET);
        setManualOpen(false);
      }
      await refreshTasks();
      void reload(true);
    } catch (err) {
      setSendError(dispatchErrorMessage(err, t));
    } finally {
      setSubmitting(false);
    }
  };

  const requestPlan = async () => {
    const value = text.trim();
    if (!value || planning) return;
    if (scope === "project" && !activeProject) {
      setPlanError(t("bao.scope.unknownProject", { project: projectKey ?? "" }));
      return;
    }
    setPlanning(true);
    setPlan(null);
    setAsk(null);
    setPlanError(null);
    try {
      const data = await baoApi.plan({
        text: value,
        scope,
        project_key: scope === "project" ? projectKey : null,
      });
      setPlan(data.plan);
      setPlanText(value);
    } catch (err) {
      setPlanError(dispatchErrorMessage(err, t));
    } finally {
      setPlanning(false);
    }
  };

  const executePlan = async () => {
    if (!plan || executingPlan) return;
    const value = planText.trim();
    if (!value) {
      setPlanError(t("bao.plan.emptyText"));
      return;
    }
    setExecutingPlan(true);
    setPlanError(null);
    try {
      if (plan.mode === "team" && plan.members.length >= 2) {
        await baoApi.createTeamFromPlan({
          text: value,
          scope,
          project_key: scope === "project" ? projectKey : null,
          name:
            plan.domains.length > 0 ? `${plan.domains.slice(0, 2).join("·")}${t("bao.plan.teamSuffix")}` : undefined,
          members: plan.members,
          status: "ephemeral",
          plan,
        });
      } else if (plan.members[0]) {
        await baoApi.createRun({
          text: value,
          scope,
          project_key: scope === "project" ? projectKey : null,
          agent_id: plan.members[0].agent_id,
          plan,
        });
      } else if (plan.generated) {
        await baoApi.createRun({
          text: value,
          scope,
          project_key: scope === "project" ? projectKey : null,
          generated: plan.generated,
          plan,
        });
      } else {
        setPlanError(t("bao.plan.noTarget"));
        return;
      }
      setPlan(null);
      setPlanText("");
      setText("");
      await refreshTasks();
      void reload(true);
    } catch (err) {
      setPlanError(dispatchErrorMessage(err, t));
    } finally {
      setExecutingPlan(false);
    }
  };

  const onComposerKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      void send();
    }
  };

  const feed = useMemo(() => [...tasks].sort((a, b) => a.dispatchedAt - b.dispatchedAt), [tasks]);
  const taskById = useMemo(() => new Map(tasks.map((task) => [task.id, task])), [tasks]);

  const referencedTaskIds = useMemo(() => {
    const ids = new Set<string>();
    for (const message of messages) {
      if (message.role === "bao" && message.task_id) ids.add(message.task_id);
    }
    return ids;
  }, [messages]);

  const orphanTasks = useMemo(
    () => feed.filter((task) => !referencedTaskIds.has(task.id)),
    [feed, referencedTaskIds],
  );

  const hasLiveTask = tasks.some(
    (task) => task.status === "running" || task.status === "awaiting",
  );

  const projectScopeLabel = activeProject
    ? projectLabel(activeProject, t("bao.projects.defaultName"))
    : projectKey ?? t("bao.projects.defaultName");

  const columnStyle = { maxWidth: `${column.width}px` };
  const resizeHandles = (
    <>
      <div
        className="hc-bao-resize hc-bao-resize--left"
        {...column.handleProps(-1)}
        aria-label={t("bao.resize.left")}
      />
      <div
        className="hc-bao-resize hc-bao-resize--right"
        {...column.handleProps(1)}
        aria-label={t("bao.resize.right")}
      />
    </>
  );

  return (
    <div className="hc-bao-page">
      <header className="hc-bao-header">
        <div className="hc-bao-headerTop" style={{ ...columnStyle, position: "relative" }}>
          {resizeHandles}
          <h1 className="hc-bao-title">
            <Mascot
              size={26}
              {...baoLook}
              color={mascotStatusInk(baoLook, hasLiveTask ? "working" : null)}
              state={hasLiveTask ? "working" : "idle"}
              className="hc-bao-titleGlyph"
              surface="var(--hc-bg-app)"
            />
            {name}
          </h1>
          <Button
            size="sm"
            variant="ghost"
            className="hc-bao-renameName"
            onClick={openNaming}
            aria-label={t("bao.identity.rename")}
            title={t("bao.identity.rename")}
            icon={<Pencil size={13} />}
          />
          <Tag tone="info" className="hc-bao-routerBadge">
            {t("bao.page.routerBadge")}
          </Tag>
          <div className="hc-bao-headerTools">
            <span className="hc-bao-muteLabel">{t("bao.settings.mute")}</span>
            <Switch checked={muted} onChange={(next) => void setMuted(next)} label={t("bao.settings.mute")} />
            <Tag tone={scope === "project" ? "brand" : "info"}>
              {t(scope === "project" ? "bao.scope.project" : "bao.scope.global")}
            </Tag>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void reload()}
              loading={loading}
              icon={isMobile ? <RefreshCw size={16} strokeWidth={1.8} /> : undefined}
            >
              {isMobile ? undefined : t("bao.refresh")}
            </Button>
          </div>
        </div>
        <p className="hc-bao-subtitle" style={columnStyle}>
          {scope === "project"
            ? t("bao.page.scopeProject", { project: projectScopeLabel })
            : t("bao.scope.hint.global")}
        </p>
      </header>

      <main className="hc-bao-transcript" aria-live="polite">
        <div className="hc-bao-transcriptInner" style={{ ...columnStyle, position: "relative" }}>
          {resizeHandles}
          {!projectMissing && messages.length === 0 && feed.length === 0 ? (
            <section className="hc-bao-welcome">
              <h2 className="hc-bao-welcomeTitle">{t("bao.page.emptyTitle")}</h2>
              <p>{t("bao.page.boundary")}</p>
              <ul className="hc-bao-welcomeList">
                <li>{t("bao.page.capability.sessions")}</li>
                <li>{t("bao.page.capability.newSession")}</li>
                <li>{t("bao.page.capability.followUp")}</li>
              </ul>
              <p className="hc-bao-welcomeHint">{t("bao.tasks.retryHint")}</p>
            </section>
          ) : null}

          {projectMissing ? (
            <section className="hc-bao-welcome">
              <p className="hc-bao-errorText">
                {t("bao.scope.unknownProject", { project: projectKey ?? "" })}
              </p>
              <Button size="sm" onClick={() => navigate("/bao")}>
                {t("bao.entry.open")}
              </Button>
            </section>
          ) : null}

          {error && !overview ? (
            <section className="hc-bao-welcome">
              <p className="hc-bao-errorText">{t("bao.error", { message: error.message })}</p>
              <Button size="sm" onClick={() => void reload()}>
                {t("bao.retry")}
              </Button>
            </section>
          ) : null}

          {!overview && loading ? (
            <div className="hc-bao-loadingBlock">
              <Spinner /> <span>{t("bao.loading")}</span>
            </div>
          ) : null}

          {messages.map((message) => (
            <MessageTurn
              key={message.id}
              message={message}
              task={message.task_id ? taskById.get(message.task_id) : undefined}
              locale={i18n.language}
              onOpen={(task) => navigate(`/chat/${task.agentId}/${task.threadId}`)}
              onFollowUp={() => void refreshTasks()}
            />
          ))}

          {orphanTasks.map((task) => (
            <article key={task.id} className="hc-bao-turn">
              <div className="hc-bao-userBubble">{task.text}</div>
              <TaskCard
                task={task}
                locale={i18n.language}
                onOpen={() => navigate(`/chat/${task.agentId}/${task.threadId}`)}
                onFollowUp={() => void refreshTasks()}
              />
            </article>
          ))}

          {ask ? (
            <section className="hc-bao-askCard">
              <div className="hc-bao-askTitle">{t("bao.route.ask.title")}</div>
              <p className="hc-bao-reason">{askReasonText(ask.decision, t)}</p>
              {ask.decision.model_attempt?.tried ? (
                <p className="hc-bao-reason">
                  {t("bao.route.model.attempted", {
                    reason: modelAttemptText(ask.decision.model_attempt.code, t),
                  })}
                </p>
              ) : null}
              <div className="hc-bao-askActions">
                {scope === "project" ? (
                  <Tag>{projectScopeLabel}</Tag>
                ) : (
                  <Select
                    value={manual.projectKey ?? undefined}
                    placeholder={t("bao.composer.project")}
                    options={projectOptions}
                    onChange={(event) => pickProject(event.target.value)}
                  />
                )}
                <Select
                  value={manual.agentId ?? undefined}
                  placeholder={t("bao.composer.agent")}
                  options={manualAgents.map((agent) => ({
                    value: agent.agent_id,
                    label: agentOptionLabel(agent, t),
                    disabled: agentOptionDisabled(agent),
                  }))}
                  onChange={(event) => pickAgent(event.target.value)}
                />
                <Select
                  value={manual.threadId}
                  options={[
                    { value: NEW_SESSION, label: t("bao.composer.newSession") },
                    ...manualSessions.map((session) => ({
                      value: session.thread_id,
                      label: session.title || t("bao.sessions.untitled"),
                    })),
                  ]}
                  onChange={(event) =>
                    setManual((prev) => ({ ...prev, threadId: event.target.value }))
                  }
                />
                <Button
                  variant="primary"
                  onClick={() => {
                    const pending = ask;
                    setAsk(null);
                    void send(pending.text, manual);
                  }}
                  disabled={!manual.agentId || !manualProject}
                >
                  {t("bao.route.ask.confirm")}
                </Button>
                <Button onClick={() => setAsk(null)}>{t("bao.route.ask.cancel")}</Button>
              </div>
              {ask.decision.reason.code === "no_agent" ? (
                <Button size="sm" variant="ghost" onClick={() => navigate("/experts")}>
                  {t("bao.projects.emptyAction")}
                </Button>
              ) : null}
            </section>
          ) : null}

          {plan ? (
            <BaoPlanCard
              plan={plan}
              executing={executingPlan}
              onExecute={() => void executePlan()}
              onCancel={() => {
                setPlan(null);
                setPlanText("");
              }}
            />
          ) : null}

          {overview?.runs?.length ? (
            <section className="hc-bao-askCard">
              <div className="hc-bao-askTitle">{t("bao.runs.title")}</div>
              <ul className="hc-bao-welcomeList">
                {overview.runs.slice(0, 5).map((run) => (
                  <li key={run.run_id}>
                    <Tag
                      tone={
                        run.status === "failed"
                          ? "danger"
                          : run.status === "done"
                            ? "success"
                            : "info"
                      }
                    >
                      {run.status}
                    </Tag>
                    {run.requirement.slice(0, 48)}
                  </li>
                ))}
              </ul>
            </section>
          ) : null}
        </div>
      </main>

      <footer className="hc-bao-composer">
        <div className="hc-bao-composerInner" style={{ ...columnStyle, position: "relative" }}>
          {resizeHandles}
          <Textarea
            ref={composerRef}
            value={text}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={onComposerKeyDown}
            placeholder={
              isMobile ? t("bao.composer.placeholderMobile") : t("bao.composer.placeholder")
            }
            aria-label={t("bao.composer.placeholder")}
            rows={isMobile ? 2 : 4}
          />
          <div className="hc-bao-composerBar">
            <Checkbox
              checked={manualOpen}
              onChange={(checked) => {
                setManualOpen(checked);
                if (checked && !manual.projectKey) {
                  const key = projectKey ?? scopedProjects[0]?.key ?? null;
                  const project = findProject(overview, key);
                  setManual({
                    projectKey: key,
                    agentId:
                      project?.agents.find((agent) => agent.direct_dispatchable !== false)?.agent_id ??
                      null,
                    threadId: NEW_SESSION,
                  });
                }
              }}
              label={t("bao.composer.specify")}
            />
            {manualOpen ? (
              <>
                {scope === "project" ? (
                  <Tag>{projectScopeLabel}</Tag>
                ) : (
                  <Select
                    size="sm"
                    value={manual.projectKey ?? undefined}
                    placeholder={t("bao.composer.project")}
                    options={projectOptions}
                    onChange={(event) => pickProject(event.target.value)}
                  />
                )}
                <Select
                  size="sm"
                  value={manual.agentId ?? undefined}
                  placeholder={t("bao.composer.agent")}
                  options={manualAgents.map((agent) => ({
                    value: agent.agent_id,
                    label: agentOptionLabel(agent, t),
                    disabled: agentOptionDisabled(agent),
                  }))}
                  onChange={(event) => pickAgent(event.target.value)}
                />
                <Select
                  size="sm"
                  value={manual.threadId}
                  options={[
                    { value: NEW_SESSION, label: t("bao.composer.newSession") },
                    ...manualSessions.map((session) => ({
                      value: session.thread_id,
                      label: session.title || t("bao.sessions.untitled"),
                    })),
                  ]}
                  onChange={(event) =>
                    setManual((prev) => ({ ...prev, threadId: event.target.value }))
                  }
                />
              </>
            ) : null}
            <span className="hc-bao-composerHint">{t("bao.composer.hint")}</span>
            <span className="hc-bao-composerSpacer" />
            <Button
              loading={planning}
              disabled={!text.trim() || projectMissing}
              onClick={() => void requestPlan()}
            >
              {t("bao.plan.request")}
            </Button>
            <Button
              variant="primary"
              loading={submitting}
              disabled={!text.trim() || projectMissing}
              onClick={() => void send()}
            >
              {submitting ? t("bao.composer.sending") : t("bao.composer.send")}
            </Button>
          </div>
          {sendError || planError ? (
            <div className="hc-bao-errorRow">
              <Mascot
                size={18}
                {...baoLook}
                color={mascotStatusInk(baoLook, "error")}
                state="sad"
                surface="var(--hc-bg-app)"
              />
              <p className="hc-bao-errorText">{sendError ?? planError}</p>
            </div>
          ) : null}
        </div>
      </footer>
    </div>
  );
}

interface MessageTurnProps {
  message: BaoChatMessageView;
  task?: BaoTaskRecord;
  locale: string;
  onOpen: (task: BaoTaskRecord) => void;
  onFollowUp: () => void;
}

type BaoChatMessageView = {
  id: string;
  role: "user" | "bao";
  text: string;
  task_id: string | null;
};

function MessageTurn({ message, task, locale, onOpen, onFollowUp }: MessageTurnProps) {
  const { appearance: baoLook } = useBao();
  if (message.role === "user") {
    return (
      <div className="hc-bao-turn">
        <div className="hc-bao-userBubble">{message.text}</div>
      </div>
    );
  }
  return (
    <div className="hc-bao-turn">
      <div className="hc-bao-baoBubbleRow">
        <Mascot
          size={22}
          {...baoLook}
          state={task?.status === "failed" ? "sad" : "idle"}
          className="hc-bao-baoBubbleGlyph"
          surface="var(--hc-bg-app)"
        />
        <div className="hc-bao-baoBubble">{message.text}</div>
      </div>
      {task ? (
        <TaskCard
          task={task}
          locale={locale}
          onOpen={() => onOpen(task)}
          onFollowUp={onFollowUp}
        />
      ) : null}
    </div>
  );
}

interface TaskCardProps {
  task: BaoTaskRecord;
  locale: string;
  onOpen: () => void;
  onFollowUp: () => void;
}

function TaskCard({ task, locale, onOpen, onFollowUp }: TaskCardProps) {
  const { t } = useTranslation();
  const { appearance: baoLook } = useBao();
  const pending = task.status === "running" || task.status === "awaiting";
  const steps = taskSteps(task);
  const glyphState =
    task.status === "failed"
      ? "sad"
      : task.status === "done"
        ? "happy"
        : task.status === "awaiting"
          ? "listening"
          : "working";
  const glyphColor = mascotStatusInk(baoLook, pending ? "working" : null);
  return (
    <div className="hc-bao-baoCard">
      <div className="hc-bao-decisionRow">
        <Mascot
          size={20}
          {...baoLook}
          color={glyphColor}
          state={glyphState}
          className="hc-bao-decisionGlyph"
          surface="var(--hc-bg-app)"
        />
        <span>{t("bao.route.to")}</span>
        <span className="hc-bao-targetChip">{task.projectName}</span>
        <span className="hc-bao-arrow">/</span>
        <span className="hc-bao-targetChip">{task.agentName}</span>
        <span className="hc-bao-arrow">/</span>
        <span className="hc-bao-targetChip">
          {task.created ? t("bao.turn.created") : task.sessionTitle || t("bao.sessions.untitled")}
        </span>
      </div>
      <div className="hc-bao-reason">
        {t("bao.route.from")}：{reasonText(task.routeReason, t)}
      </div>
      <div className="hc-bao-statusRow">
        {steps.map((step) => (
          <span
            key={step.key}
            className={`hc-bao-step ${
              step.state === "done"
                ? "hc-bao-stepDone"
                : step.state === "active"
                  ? "hc-bao-stepActive"
                  : ""
            }`}
          >
            <span className="hc-bao-stepDot" aria-hidden />
            {t(`bao.turn.${step.key}`)}
          </span>
        ))}
        <span className="hc-bao-arrow">·</span>
        <span>{t(`bao.tasks.status.${task.status}`)}</span>
        {(task.followupCount ?? 0) > 0 ? (
          <>
            <span className="hc-bao-arrow">·</span>
            <span>{t("bao.turn.followupCount", { count: task.followupCount })}</span>
          </>
        ) : null}
      </div>
      {task.status === "done" ? (
        <div className="hc-bao-result">
          {t("bao.turn.result")}：{task.resultText || t("bao.tasks.noResult")}
        </div>
      ) : null}
      {task.status === "failed" ? (
        <div className="hc-bao-result hc-bao-resultError">
          {t("bao.turn.error")}：{task.errorText || t("bao.tasks.errorUnknown")}
        </div>
      ) : null}
      <div className="hc-bao-cardActions">
        <span>
          {t("bao.turn.dispatchedAt", { time: formatTime(task.dispatchedAt, locale) })}
        </span>
        {pending ? (
          <>
            <span>·</span>
            <span>{t("bao.turn.following")}</span>
            <Button size="sm" variant="ghost" onClick={onFollowUp}>
              {t("bao.tasks.refreshNow")}
            </Button>
          </>
        ) : (
          <>
            <span>·</span>
            <span>{t("bao.turn.followed")}</span>
          </>
        )}
        <span className="hc-bao-composerSpacer" />
        <Button size="sm" variant="ghost" onClick={onOpen}>
          {t("bao.turn.jump")}
        </Button>
      </div>
    </div>
  );
}

function taskSteps(task: BaoTaskRecord): Array<{
  key: string;
  state: "done" | "active" | "pending";
}> {
  if (task.status === "failed") {
    return [
      { key: "stepDispatched", state: "done" },
      { key: "stepFailed", state: "active" },
    ];
  }
  if (task.status === "done") {
    return [
      { key: "stepDispatched", state: "done" },
      { key: "stepRunning", state: "done" },
      { key: "stepDone", state: "done" },
    ];
  }
  if (task.status === "awaiting") {
    return [
      { key: "stepDispatched", state: "done" },
      { key: "stepRunning", state: "done" },
      { key: "stepAwaiting", state: "active" },
    ];
  }
  return [
    { key: "stepDispatched", state: "done" },
    { key: "stepRunning", state: "active" },
  ];
}

const REASON_KEYS: Record<string, string> = {
  session_title: "bao.route.reason.sessionTitle",
  agent_name: "bao.route.reason.agentName",
  agent_name_new_thread: "bao.route.reason.agentNameNewThread",
  project_name_active_session: "bao.route.reason.projectActiveSession",
  project_name_recent_session: "bao.route.reason.projectRecentSession",
  scope_active_session: "bao.route.reason.scopeActiveSession",
  scope_recent_session: "bao.route.reason.scopeRecentSession",
  new_thread: "bao.route.reason.newThread",
  manual_target: "bao.route.reason.manual",
  model_route: "bao.route.reason.modelRoute",
  also: "bao.route.reason.also",
  retry: "bao.route.reason.retry",
  team_member: "bao.route.reason.teamMember",
};

const MODEL_ATTEMPT_KEYS: Record<string, string> = {
  model_failed: "bao.route.model.failed",
  model_unsure: "bao.route.model.unsure",
  model_unavailable: "bao.route.model.unavailable",
  no_candidates: "bao.route.model.noCandidates",
};

function modelAttemptText(code: string, t: TFunction): string {
  return t(MODEL_ATTEMPT_KEYS[code] ?? "bao.route.model.failed");
}

function reasonText(
  reason: { code: string; params: Record<string, string | number> } | undefined,
  t: TFunction,
): string {
  if (!reason) return t("bao.route.reason.generic");
  return t(REASON_KEYS[reason.code] ?? "bao.route.reason.generic", reason.params);
}

function askReasonText(decision: BaoRouteDecision, t: TFunction): string {
  switch (decision.reason.code) {
    case "team_member":
      return t("bao.route.ask.teamMember", {
        agent: decision.reason.params.agent ?? "",
        team: decision.reason.params.team ?? "",
      });
    case "no_agent":
      return t("bao.route.ask.noAgent");
    case "no_project":
      return t("bao.route.ask.noProject");
    default:
      return t("bao.route.ask.ambiguousProject");
  }
}

function dispatchErrorMessage(err: unknown, t: TFunction): string {
  if (err instanceof ApiError) {
    if (err.code === "THREAD_TURN_ACTIVE") return t("bao.dispatch.busy");
    if (err.code === "AGENT_NO_MODEL") return t("bao.dispatch.noModel");
    if (err.code === "AGENT_NOT_RUNNING") return t("bao.dispatch.notRunning");
    if (err.code === "TEAM_MEMBER_NOT_DIRECT") return t("bao.dispatch.teamMember");
    if (err.status >= 500) return t("bao.dispatch.serverError");
  }
  return t("bao.dispatch.failed", {
    message: err instanceof Error ? err.message : String(err),
  });
}
