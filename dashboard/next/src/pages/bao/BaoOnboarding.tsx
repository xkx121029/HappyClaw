import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";

import { agentsApi } from "@/api/agents";
import { getApiUrl } from "@/api/client";
import { modelsApi } from "@/api/models";
import type { Agent } from "@/api/types";
import { Mascot } from "@/components/mascot";
import { refreshAgents, useAgents } from "@/stores/agents";
import { Button, Modal, toast } from "@/ui";
import { useBao } from "./BaoContext";

interface BaoOnboardingProps {
  open: boolean;
  name: string;
  onNavigate: () => void;
  onSkip: () => void;
  onDone: () => void;
}

type CheckState = "unknown" | "ok" | "todo";

interface GuideStatus {
  backend: CheckState;
  models: unknown[] | null;
  agent: Agent | null;
  workspaceDir: string;
  agentRunning: boolean;
  checking: boolean;
  enabling: boolean;
  reload: () => Promise<void>;
  enableAgent: () => Promise<void>;
}

function pickExpert(agents: Agent[]): Agent | null {
  return agents.find((item) => item.kind !== "team" && item.kind !== "bao") ?? agents[0] ?? null;
}

function workspaceOf(agent: Agent | null): string {
  if (!agent) return "";
  const config = agent.config ?? {};
  const direct = typeof config.workspace_dir === "string" ? config.workspace_dir : "";
  if (direct) return direct;
  const backend = config.backend as { root_dir?: unknown } | undefined;
  return typeof backend?.root_dir === "string" ? backend.root_dir : "";
}

/** Live first-run status read from the running instance, not from a draft. */
function useGuideStatus(open: boolean): GuideStatus {
  const { t } = useTranslation();
  const { agents } = useAgents();
  const [backend, setBackend] = useState<CheckState>("unknown");
  const [models, setModels] = useState<unknown[] | null>(null);
  const [checking, setChecking] = useState(false);
  const [enabling, setEnabling] = useState(false);

  const reload = useCallback(async () => {
    setChecking(true);
    try {
      const response = await fetch(getApiUrl("/health"), {
        headers: { Accept: "application/json" },
      });
      setBackend(response.ok ? "ok" : "todo");
    } catch {
      setBackend("todo");
    }
    try {
      setModels(await modelsApi.resolved());
    } catch {
      setModels(null);
    }
    setChecking(false);
  }, []);

  useEffect(() => {
    if (!open) return;
    void reload();
    void refreshAgents({ silent: true });
  }, [open, reload]);

  useEffect(() => {
    if (!open) return;
    const onFocus = () => void reload();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [open, reload]);

  const agent = useMemo(() => pickExpert(agents), [agents]);

  const enableAgent = useCallback(async () => {
    if (!agent) return;
    setEnabling(true);
    try {
      await agentsApi.start(agent.agent_id);
      toast.success(t("chat.enableExpertStarted", { name: agent.name }));
      await refreshAgents({ silent: true });
      await reload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("chat.enableExpertFailed"));
    } finally {
      setEnabling(false);
    }
  }, [agent, reload, t]);

  return {
    backend,
    models,
    agent,
    workspaceDir: workspaceOf(agent),
    agentRunning: Boolean(agent && agent.state === "running"),
    checking,
    enabling,
    reload,
    enableAgent,
  };
}

interface Step {
  key: string;
  title: string;
  state: "curious" | "listening" | "celebrate";
}

/**
 * First-deploy guide: model → expert & workspace → Bao's name → health check →
 * done. Every step reads the live instance, links to the page that fixes the
 * gap, and can be skipped.
 */
export default function BaoOnboarding({
  open,
  name,
  onNavigate,
  onSkip,
  onDone,
}: BaoOnboardingProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { appearance, openNaming } = useBao();
  const status = useGuideStatus(open);
  const [step, setStep] = useState(0);

  const steps: Step[] = useMemo(
    () => [
      { key: "model", title: t("bao.guide.stepModel"), state: "curious" },
      { key: "expert", title: t("bao.guide.stepExpert"), state: "listening" },
      {
        key: "identity",
        title: t("bao.guide.stepIdentity", { name }),
        state: "listening",
      },
      { key: "health", title: t("bao.guide.stepHealth"), state: "curious" },
      { key: "done", title: t("bao.guide.stepDone"), state: "celebrate" },
    ],
    [name, t],
  );

  useEffect(() => {
    if (open) setStep(0);
  }, [open]);

  const current = steps[step];
  const last = step === steps.length - 1;
  const modelCount = status.models?.length ?? 0;
  const hasModels = modelCount > 0;
  const expertReady = Boolean(status.agent && status.agentRunning);
  const workspaceReady = Boolean(status.workspaceDir);

  const openSettings = (path: string) => {
    onNavigate();
    navigate(path);
  };

  const finish = () => {
    onDone();
    navigate("/chat");
  };

  const renderModelStep = () => (
    <div className="hc-bao-guide-stack">
      <p className="hc-bao-guide-copy">{t("bao.guide.modelIntro")}</p>
      <StatusLine
        state={hasModels ? "ok" : status.models === null ? "unknown" : "todo"}
        label={
          status.models === null
            ? t("bao.guide.modelLoading")
            : hasModels
              ? t("bao.guide.modelReady", { count: modelCount })
              : t("bao.guide.modelMissing")
        }
      />
      <div className="hc-bao-guide-actions">
        <Button
          variant={hasModels ? "secondary" : "primary"}
          onClick={() => openSettings("/admin/models?tab=chat")}
        >
          {hasModels ? t("bao.guide.openModels") : t("modelConfig.configureButton")}
        </Button>
      </div>
    </div>
  );

  const renderExpertStep = () => (
    <div className="hc-bao-guide-stack">
      <p className="hc-bao-guide-copy">{t("bao.guide.expertIntro")}</p>
      {status.agent ? (
        <StatusLine
          state={expertReady ? "ok" : "todo"}
          label={
            expertReady
              ? t("bao.guide.expertReady", { name: status.agent.name })
              : t("bao.guide.expertStopped", { name: status.agent.name })
          }
        />
      ) : (
        <StatusLine state="unknown" label={t("bao.guide.expertLoading")} />
      )}
      <div className="hc-bao-guide-workspace">
        <span>{t("bao.guide.workspaceLabel")}</span>
        <span title={status.workspaceDir}>
          {status.workspaceDir || t("bao.guide.workspaceUnknown")}
        </span>
      </div>
      <div className="hc-bao-guide-actions">
        {status.agent && !expertReady && hasModels ? (
          <Button variant="primary" loading={status.enabling} onClick={() => void status.enableAgent()}>
            {t("chat.enableExpert")}
          </Button>
        ) : null}
        {status.agent && !expertReady && !hasModels ? (
          <Button variant="primary" onClick={() => openSettings("/admin/models?tab=chat")}>
            {t("bao.guide.enableNeedsModel")}
          </Button>
        ) : null}
        <Button onClick={() => openSettings("/experts")}>{t("bao.guide.openExperts")}</Button>
      </div>
    </div>
  );

  const renderIdentityStep = () => (
    <div className="hc-bao-guide-stack">
      <p className="hc-bao-guide-copy">{t("bao.guide.identityIntro")}</p>
      <StatusLine state="ok" label={t("bao.guide.identityCurrent", { name })} />
      <div className="hc-bao-guide-actions">
        <Button
          onClick={() => {
            onNavigate();
            openNaming();
          }}
        >
          {t("bao.identity.rename")}
        </Button>
      </div>
    </div>
  );

  const checks = [
    {
      key: "backend",
      state: status.backend,
      label: t("bao.guide.checkBackend"),
      value:
        status.backend === "ok"
          ? t("bao.guide.ok")
          : status.backend === "todo"
            ? t("bao.guide.todo")
            : t("bao.guide.checking"),
    },
    {
      key: "model",
      state: hasModels ? "ok" : status.models === null ? "unknown" : "todo",
      label: t("bao.guide.checkModel"),
      value:
        status.models === null
          ? t("bao.guide.checking")
          : hasModels
            ? t("bao.guide.modelCount", { count: modelCount })
            : t("bao.guide.todo"),
    },
    {
      key: "expert",
      state: status.agent ? (expertReady ? "ok" : "todo") : "unknown",
      label: t("bao.guide.checkExpert"),
      value: status.agent
        ? expertReady
          ? t("bao.guide.expertRunning")
          : t("bao.guide.todo")
        : t("bao.guide.checking"),
    },
    {
      key: "workspace",
      state: workspaceReady ? "ok" : "unknown",
      label: t("bao.guide.checkWorkspace"),
      value: workspaceReady ? t("bao.guide.ok") : t("bao.guide.checking"),
    },
  ] as const;

  const todoCount = checks.filter((item) => item.state === "todo").length;

  const renderChecks = () => (
    <div className="hc-bao-guide-stack">
      {checks.map((item) => (
        <StatusLine key={item.key} state={item.state} label={item.label} value={item.value} />
      ))}
    </div>
  );

  const renderHealthStep = () => (
    <div className="hc-bao-guide-stack">
      <p className="hc-bao-guide-copy">{t("bao.guide.healthIntro")}</p>
      {renderChecks()}
      <div className="hc-bao-guide-actions">
        <Button loading={status.checking} onClick={() => void status.reload()}>
          {t("bao.guide.recheck")}
        </Button>
        {!hasModels ? (
          <Button variant="primary" onClick={() => openSettings("/admin/models?tab=chat")}>
            {t("modelConfig.configureButton")}
          </Button>
        ) : null}
        {status.agent && !expertReady && hasModels ? (
          <Button variant="primary" loading={status.enabling} onClick={() => void status.enableAgent()}>
            {t("chat.enableExpert")}
          </Button>
        ) : null}
      </div>
    </div>
  );

  const renderDoneStep = () => (
    <div className="hc-bao-guide-stack">
      <p className="hc-bao-guide-copy">
        {todoCount === 0
          ? t("bao.guide.doneAllReady")
          : t("bao.guide.donePartial", { count: todoCount })}
      </p>
      {renderChecks()}
    </div>
  );

  return (
    <Modal
      open={open}
      onClose={onSkip}
      size="md"
      title={t("bao.guide.title", { name })}
      closeOnOverlay={false}
      footer={null}
    >
      <div className="hc-bao-guide">
        <div className="hc-bao-guide-head">
          <Mascot size={76} {...appearance} state={current.state} surface="var(--hc-bg-raised)" />
          <div className="hc-bao-guide-headText">
            <div className="hc-bao-guide-stepTitle">{current.title}</div>
            <span className="hc-bao-guide-progress">
              {t("bao.guide.progress", { current: step + 1, total: steps.length })}
            </span>
          </div>
        </div>
        <div className="hc-bao-guide-body">
          {current.key === "model" && renderModelStep()}
          {current.key === "expert" && renderExpertStep()}
          {current.key === "identity" && renderIdentityStep()}
          {current.key === "health" && renderHealthStep()}
          {current.key === "done" && renderDoneStep()}
        </div>
        <div className="hc-bao-guide-actions hc-bao-guide-footer">
          <Button size="sm" variant="ghost" onClick={onSkip}>
            {t("bao.guide.skip")}
          </Button>
          <span className="hc-bao-spacer" />
          <Button size="sm" disabled={step === 0} onClick={() => setStep((value) => Math.max(0, value - 1))}>
            {t("bao.onboarding.back")}
          </Button>
          {last ? (
            <Button size="sm" variant="primary" onClick={finish}>
              {t("bao.guide.startChat")}
            </Button>
          ) : (
            <Button size="sm" variant="primary" onClick={() => setStep((value) => value + 1)}>
              {t("bao.onboarding.next")}
            </Button>
          )}
        </div>
      </div>
    </Modal>
  );
}

function dotColor(state: CheckState): string {
  if (state === "ok") return "var(--hc-success)";
  if (state === "todo") return "var(--hc-warning)";
  return "var(--hc-text-4)";
}

function StatusLine({
  state,
  label,
  value,
}: {
  state: CheckState;
  label: string;
  value?: string;
}) {
  return (
    <div className="hc-bao-guide-status">
      <span aria-hidden className="hc-bao-guide-dot" style={{ background: dotColor(state) }} />
      <span className="hc-bao-guide-statusLabel">{label}</span>
      {value ? <span className="hc-bao-guide-statusValue">{value}</span> : null}
    </div>
  );
}
