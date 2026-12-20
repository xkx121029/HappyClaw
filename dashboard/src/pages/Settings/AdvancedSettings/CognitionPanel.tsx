import { useCallback, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { App, Button, Checkbox, Empty, Input, Select, Table, Tag } from "antd";
import {
  Brain,
  GitBranch,
  ListChecks,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import cx from "classnames";
import {
  BenchmarkReport,
  BenchmarkTrend,
  CognitionEpisode,
  CognitionStatus,
  DecisionPlan,
  KnowledgeAtom,
  PlanProgress,
  PlanRequest,
  StoredPlanRow,
  cognitionApi,
} from "../../../api/modules/cognition";
import { TabPanelHeader } from "./TabPanelHeader";
import styles from "./CognitionPanel.module.less";

type SectionKey = "overview" | "knowledge" | "memory" | "plan";
type StepStatus = "pending" | "done" | "failed";

function percent(value: number): string {
  return `${Math.round(value * 100)}%`;
}

function formatTime(ts: number): string {
  if (!ts) return "-";
  return new Date(ts * 1000).toLocaleString();
}

export default function CognitionPanel() {
  const { t } = useTranslation();
  const { message } = App.useApp();
  const [section, setSection] = useState<SectionKey>("overview");
  const [status, setStatus] = useState<CognitionStatus | null>(null);
  const [reports, setReports] = useState<BenchmarkReport[]>([]);
  const [trend, setTrend] = useState<BenchmarkTrend | null>(null);
  const [atoms, setAtoms] = useState<KnowledgeAtom[]>([]);
  const [episodes, setEpisodes] = useState<CognitionEpisode[]>([]);
  const [loading, setLoading] = useState(false);
  const [benchmarking, setBenchmarking] = useState(false);
  const [consolidating, setConsolidating] = useState(false);

  const [planTask, setPlanTask] = useState("");
  const [planGoal, setPlanGoal] = useState("");
  const [planFacts, setPlanFacts] = useState("");
  const [planRules, setPlanRules] = useState("");
  const [planCausal, setPlanCausal] = useState(false);
  const [planReuse, setPlanReuse] = useState(true);
  const [planPersist, setPlanPersist] = useState(false);
  const [planId, setPlanId] = useState<string | null>(null);
  const [plan, setPlan] = useState<DecisionPlan | null>(null);
  const [planning, setPlanning] = useState(false);
  const [stepStatus, setStepStatus] = useState<Record<string, StepStatus>>({});
  const [progress, setProgress] = useState<PlanProgress | null>(null);
  const [replanning, setReplanning] = useState(false);
  const [replanNote, setReplanNote] = useState<string | null>(null);
  const [storedPlans, setStoredPlans] = useState<StoredPlanRow[]>([]);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const [nextStatus, nextReports, nextAtoms, nextEpisodes, nextTrend, nextPlans] =
        await Promise.all([
          cognitionApi.getStatus(),
          cognitionApi.getBenchmarks(10),
          cognitionApi.getKnowledge(50),
          cognitionApi.getMemory(50),
          cognitionApi.getBenchmarkTrend(),
          cognitionApi.getPlans(20),
        ]);
      setStatus(nextStatus);
      setReports(nextReports.reports);
      setAtoms(nextAtoms.atoms);
      setEpisodes(nextEpisodes.episodes);
      setTrend(nextTrend.trend);
      setStoredPlans(nextPlans.plans);
    } catch {
      message.error(t("advancedSettings.cognition.loadFailed"));
    } finally {
      setLoading(false);
    }
  }, [message, t]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const runBenchmark = useCallback(async () => {
    setBenchmarking(true);
    try {
      const report = await cognitionApi.runBenchmark();
      setReports((current) => [report, ...current].slice(0, 10));
      const nextTrend = await cognitionApi.getBenchmarkTrend();
      setTrend(nextTrend.trend);
      message.success(
        t("advancedSettings.cognition.benchmarkDone", {
          score: percent(report.overall),
        }),
      );
    } catch {
      message.error(t("advancedSettings.cognition.loadFailed"));
    } finally {
      setBenchmarking(false);
    }
  }, [message, t]);

  const runConsolidate = useCallback(async () => {
    setConsolidating(true);
    try {
      const result = await cognitionApi.consolidate();
      const added = Array.isArray(result.delta?.added)
        ? result.delta.added.length
        : 0;
      message.success(
        t("advancedSettings.cognition.consolidateDone", { count: added }),
      );
      await refresh();
    } catch {
      message.error(t("advancedSettings.cognition.loadFailed"));
    } finally {
      setConsolidating(false);
    }
  }, [message, refresh, t]);

  const runPlan = useCallback(async () => {
    const task = planTask.trim();
    if (!task) return;
    let rules: PlanRequest["rules"];
    if (planRules.trim()) {
      try {
        const parsed = JSON.parse(planRules);
        if (!Array.isArray(parsed)) throw new Error("rules must be an array");
        rules = parsed;
      } catch {
        message.error(t("advancedSettings.cognition.rulesInvalid"));
        return;
      }
    }
    setPlanning(true);
    try {
      const result = await cognitionApi.plan({
        task,
        goal: planGoal.trim() || undefined,
        facts: planFacts
          .split("\n")
          .map((line) => line.trim())
          .filter(Boolean),
        rules,
        use_causal: planCausal,
        use_plans: planReuse,
        persist: planPersist,
      });
      setPlan(result);
      setPlanId(result.plan_id ?? null);
      setStepStatus({});
      setProgress(null);
      setReplanNote(null);
      if (result.plan_id) {
        const nextPlans = await cognitionApi.getPlans(20);
        setStoredPlans(nextPlans.plans);
      }
    } catch {
      message.error(t("advancedSettings.cognition.planFailed"));
    } finally {
      setPlanning(false);
    }
  }, [message, planCausal, planPersist, planReuse, planFacts, planGoal, planRules, planTask, t]);

  const runTrack = useCallback(
    async (next: Record<string, StepStatus>) => {
      if (!plan) return;
      const outcomes = Object.entries(next)
        .filter(([, value]) => value !== "pending")
        .map(([stepId, value]) => ({
          step_id: stepId,
          status: value as "done" | "failed",
        }));
      try {
        const result = await cognitionApi.trackPlan({
          task: plan.task,
          steps: plan.steps,
          outcomes,
          plan_id: planId ?? undefined,
        });
        // A persisted plan answers with its progress wrapped together with the
        // plan; an inline plan answers with the progress itself.
        setProgress("progress" in result ? result.progress : result);
      } catch {
        message.error(t("advancedSettings.cognition.planFailed"));
      }
    },
    [message, plan, planId, t],
  );

  const setStep = useCallback(
    (stepId: string, value: StepStatus) => {
      const next = { ...stepStatus, [stepId]: value };
      setStepStatus(next);
      void runTrack(next);
    },
    [runTrack, stepStatus],
  );

  const runReplan = useCallback(async () => {
    if (!plan) return;
    const outcomes = Object.entries(stepStatus)
      .filter(([, value]) => value !== "pending")
      .map(([stepId, value]) => ({
        step_id: stepId,
        status: value as "done" | "failed",
      }));
    setReplanning(true);
    try {
      const result = await cognitionApi.replan({
        task: plan.task,
        steps: plan.steps,
        outcomes,
        plan_id: planId ?? undefined,
      });
      setPlan(result.plan);
      setPlanId(result.plan_id ?? planId);
      setStepStatus({});
      setProgress(result.repaired_progress ?? result.progress);
      setReplanNote(result.reason);
    } catch {
      message.error(t("advancedSettings.cognition.planFailed"));
    } finally {
      setReplanning(false);
    }
  }, [message, plan, planId, stepStatus, t]);

  const resumePlan = useCallback((row: StoredPlanRow) => {
    // Restore the plan and the step states it already reached, so the next
    // click continues the task instead of restarting it.
    setPlan(row.plan);
    setPlanId(row.id);
    setPlanTask(row.plan.task);
    const statuses: Record<string, StepStatus> = {};
    for (const stepId of row.progress?.done ?? []) statuses[stepId] = "done";
    for (const stepId of row.progress?.failed ?? []) statuses[stepId] = "failed";
    setStepStatus(statuses);
    setProgress(row.progress);
    setReplanNote(null);
  }, []);

  const healthy = useMemo(
    () => (status?.capabilities ?? []).filter((item) => item.healthy).length,
    [status],
  );
  const latest = reports[0];
  const feedback = status?.feedback ?? [];

  const dimensionLabel = (dimension: string): string => {
    if (dimension === "reasoning") {
      return t("advancedSettings.cognition.dimensions.reasoning");
    }
    if (dimension === "generalization") {
      return t("advancedSettings.cognition.dimensions.generalization");
    }
    if (dimension === "improvement") {
      return t("advancedSettings.cognition.dimensions.improvement");
    }
    return dimension;
  };

  const sections: { key: SectionKey; labelKey: string; icon: ReactNode }[] = [
    {
      key: "overview",
      labelKey: "advancedSettings.cognition.tabs.overview",
      icon: <Sparkles size={14} />,
    },
    {
      key: "knowledge",
      labelKey: "advancedSettings.cognition.tabs.knowledge",
      icon: <GitBranch size={14} />,
    },
    {
      key: "memory",
      labelKey: "advancedSettings.cognition.tabs.memory",
      icon: <Brain size={14} />,
    },
    {
      key: "plan",
      labelKey: "advancedSettings.cognition.tabs.plan",
      icon: <ListChecks size={14} />,
    },
  ];

  return (
    <div className={styles.container}>
      <TabPanelHeader
        icon={<Brain size={22} />}
        title={t("advancedSettings.cognition.title")}
        description={t("advancedSettings.cognition.description")}
        actions={
          <Button
            size="small"
            icon={<RefreshCw size={14} />}
            loading={loading}
            onClick={() => void refresh()}
          >
            {t("advancedSettings.cognition.refresh")}
          </Button>
        }
      />

      <div className={styles.sectionBar} role="tablist">
        {sections.map((item) => (
          <button
            key={item.key}
            type="button"
            role="tab"
            aria-selected={section === item.key}
            className={cx(
              styles.sectionTab,
              section === item.key && styles.sectionTabActive,
            )}
            onClick={() => setSection(item.key)}
          >
            {item.icon}
            <span>{t(item.labelKey)}</span>
          </button>
        ))}
      </div>

      {section === "overview" ? (
        <div className={styles.sectionBody}>
          <div className={styles.statGrid}>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.capabilities")}
              </span>
              <span className={styles.statValue}>
                {healthy}/{status?.capabilities.length ?? 0}
              </span>
            </div>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.memoryEpisodes")}
              </span>
              <span className={styles.statValue}>
                {status?.memory.episodes ?? 0}
              </span>
            </div>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.activeAtoms")}
              </span>
              <span className={styles.statValue}>
                {status?.knowledge.active ?? 0}
              </span>
            </div>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.latestScore")}
              </span>
              <span className={styles.statValue}>
                {latest ? percent(latest.overall) : "-"}
              </span>
            </div>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.pendingDocs")}
              </span>
              <span className={styles.statValue}>
                {status?.autolearn.pending ?? 0}
              </span>
            </div>
            <div className={styles.statCard}>
              <span className={styles.statLabel}>
                {t("advancedSettings.cognition.causalObservations")}
              </span>
              <span className={styles.statValue}>
                {status?.causal.observations ?? 0}
              </span>
            </div>
          </div>

          <div className={styles.toolbar}>
            <Button
              size="small"
              loading={consolidating}
              onClick={() => void runConsolidate()}
            >
              {t("advancedSettings.cognition.consolidate")}
            </Button>
            <Button
              type="primary"
              size="small"
              loading={benchmarking}
              onClick={() => void runBenchmark()}
            >
              {t("advancedSettings.cognition.runBenchmark")}
            </Button>
          </div>

          {trend ? (
            <div className={styles.planMeta}>
              <Tag color={trend.regressed ? "red" : "green"}>
                {t("advancedSettings.cognition.trendOverall")}:{" "}
                {trend.overall_delta >= 0 ? "+" : ""}
                {percent(trend.overall_delta)}
              </Tag>
              {trend.dimensions.map((item) => (
                <Tag
                  key={item.dimension}
                  color={
                    item.regressed ? "red" : item.delta > 0 ? "green" : "default"
                  }
                >
                  {dimensionLabel(item.dimension)}:{" "}
                  {item.delta >= 0 ? "+" : ""}
                  {percent(item.delta)}
                </Tag>
              ))}
              {trend.regressed ? (
                <Tag color="red">
                  {t("advancedSettings.cognition.trendRegressed")}:{" "}
                  {trend.regressions.map(dimensionLabel).join(", ")}
                </Tag>
              ) : null}
            </div>
          ) : null}

          {reports.length === 0 ? (
            <Empty description={t("advancedSettings.cognition.noBenchmark")} />
          ) : (
            <Table
              size="small"
              rowKey="created_at"
              pagination={false}
              dataSource={reports}
              columns={[
                {
                  title: t("advancedSettings.cognition.createdAt"),
                  dataIndex: "created_at",
                  render: (value: number) => formatTime(value),
                },
                {
                  title: t("advancedSettings.cognition.dimensions.reasoning"),
                  dataIndex: ["reasoning", "score"],
                  render: (value: number) => percent(value),
                },
                {
                  title: t(
                    "advancedSettings.cognition.dimensions.generalization",
                  ),
                  dataIndex: ["generalization", "score"],
                  render: (value: number) => percent(value),
                },
                {
                  title: t("advancedSettings.cognition.dimensions.improvement"),
                  dataIndex: ["improvement", "score"],
                  render: (value: number) => percent(value),
                },
                {
                  title: t("advancedSettings.cognition.overall"),
                  dataIndex: "overall",
                  render: (value: number) => (
                    <Tag color="blue">{percent(value)}</Tag>
                  ),
                },
              ]}
            />
          )}
        </div>
      ) : null}

      {section === "knowledge" ? (
        <div className={styles.sectionBody}>
          {atoms.length === 0 ? (
            <Empty
              description={t("advancedSettings.cognition.knowledgeEmpty")}
            />
          ) : (
            <Table
              size="small"
              rowKey="id"
              pagination={{ pageSize: 10, hideOnSinglePage: true }}
              dataSource={atoms}
              columns={[
                {
                  title: t("advancedSettings.cognition.atomStatement"),
                  dataIndex: "statement",
                },
                {
                  title: t("advancedSettings.cognition.atomKind"),
                  dataIndex: "kind",
                  width: 120,
                  render: (value: string) => <Tag>{value}</Tag>,
                },
                {
                  title: t("advancedSettings.cognition.atomSupport"),
                  dataIndex: "support",
                  width: 90,
                },
                {
                  title: t("advancedSettings.cognition.atomConfidence"),
                  dataIndex: "confidence",
                  width: 100,
                  render: (value: number) => percent(value),
                },
                {
                  title: t("advancedSettings.cognition.atomVersion"),
                  dataIndex: "version",
                  width: 80,
                },
                {
                  title: t("advancedSettings.cognition.atomStatus"),
                  dataIndex: "status",
                  width: 110,
                  render: (value: string) => (
                    <Tag color={value === "active" ? "green" : "default"}>
                      {value}
                    </Tag>
                  ),
                },
              ]}
            />
          )}
        </div>
      ) : null}

      {section === "memory" ? (
        <div className={styles.sectionBody}>
          <div className={styles.subTitle}>
            {t("advancedSettings.cognition.lessonReliability")}
            {status?.retired_lessons ? (
              <Tag color="red" style={{ marginLeft: 8 }}>
                {t("advancedSettings.cognition.lessonRetired")}:{" "}
                {status.retired_lessons}
              </Tag>
            ) : null}
          </div>
          {feedback.length === 0 ? (
            <Empty
              description={t("advancedSettings.cognition.feedbackEmpty")}
            />
          ) : (
            <Table
              size="small"
              rowKey="lesson"
              pagination={false}
              dataSource={feedback}
              columns={[
                {
                  title: t("advancedSettings.cognition.episodeLessons"),
                  dataIndex: "lesson",
                },
                {
                  title: t("advancedSettings.cognition.lessonApplied"),
                  dataIndex: "applied",
                  width: 90,
                },
                {
                  title: t("advancedSettings.cognition.lessonReliability"),
                  dataIndex: "reliability",
                  width: 110,
                  render: (value: number) => percent(value),
                },
                {
                  title: t("advancedSettings.cognition.lessonStatus"),
                  dataIndex: "retired",
                  width: 90,
                  render: (retired: boolean) =>
                    retired ? (
                      <Tag color="red">
                        {t("advancedSettings.cognition.lessonRetired")}
                      </Tag>
                    ) : (
                      <Tag color="green">
                        {t("advancedSettings.cognition.lessonActive")}
                      </Tag>
                    ),
                },
              ]}
            />
          )}

          <div className={styles.subTitle}>
            {t("advancedSettings.cognition.memoryEpisodes")}
          </div>
          {episodes.length === 0 ? (
            <Empty description={t("advancedSettings.cognition.memoryEmpty")} />
          ) : (
            <Table
              size="small"
              rowKey="id"
              pagination={{ pageSize: 10, hideOnSinglePage: true }}
              dataSource={episodes}
              columns={[
                {
                  title: t("advancedSettings.cognition.episodeTask"),
                  dataIndex: "task",
                },
                {
                  title: t("advancedSettings.cognition.episodeOutcome"),
                  dataIndex: "outcome",
                },
                {
                  title: t("advancedSettings.cognition.episodeLessons"),
                  dataIndex: "lessons",
                  render: (value: string[]) =>
                    value.length ? value.join("；") : "-",
                },
                {
                  title: t("advancedSettings.cognition.episodeSuccess"),
                  dataIndex: "success",
                  width: 90,
                  render: (value: boolean) => (
                    <Tag color={value ? "green" : "red"}>
                      {value ? "ok" : "fail"}
                    </Tag>
                  ),
                },
              ]}
            />
          )}
        </div>
      ) : null}

      {section === "plan" ? (
        <div className={styles.sectionBody}>
          {storedPlans.length ? (
            <div className={styles.planMeta}>
              <span>{t("advancedSettings.cognition.planStored")}</span>
              {storedPlans.map((row) => (
                <Tag
                  key={row.id}
                  color={row.complete ? "default" : "blue"}
                  title={row.plan.task}
                  className={styles.planStoredTag}
                  onClick={() => resumePlan(row)}
                >
                  {row.plan.task}
                  {row.complete
                    ? ""
                    : `（${t("advancedSettings.cognition.planNext")}: ${
                        row.progress?.next_step ?? "-"
                      }）`}
                </Tag>
              ))}
            </div>
          ) : null}
          <div className={styles.planForm}>
            <label className={styles.fieldLabel} htmlFor="cognition-plan-task">
              {t("advancedSettings.cognition.planTask")}
            </label>
            <Input.TextArea
              id="cognition-plan-task"
              rows={2}
              value={planTask}
              onChange={(event) => setPlanTask(event.target.value)}
              placeholder={t("advancedSettings.cognition.planTaskPlaceholder")}
            />
            <label className={styles.fieldLabel} htmlFor="cognition-plan-goal">
              {t("advancedSettings.cognition.planGoal")}
            </label>
            <Input
              id="cognition-plan-goal"
              value={planGoal}
              onChange={(event) => setPlanGoal(event.target.value)}
            />
            <label className={styles.fieldLabel} htmlFor="cognition-plan-facts">
              {t("advancedSettings.cognition.planFacts")}
            </label>
            <Input.TextArea
              id="cognition-plan-facts"
              rows={3}
              value={planFacts}
              onChange={(event) => setPlanFacts(event.target.value)}
            />
            <label className={styles.fieldLabel} htmlFor="cognition-plan-rules">
              {t("advancedSettings.cognition.planRules")}
            </label>
            <Input.TextArea
              id="cognition-plan-rules"
              rows={4}
              value={planRules}
              onChange={(event) => setPlanRules(event.target.value)}
              placeholder='[{"id":"r1","premises":["A"],"conclusion":"B"}]'
            />
            <Checkbox
              checked={planCausal}
              onChange={(event) => setPlanCausal(event.target.checked)}
            >
              {t("advancedSettings.cognition.planUseCausal")}
            </Checkbox>
            <Checkbox
              checked={planReuse}
              onChange={(event) => setPlanReuse(event.target.checked)}
            >
              {t("advancedSettings.cognition.planUsePlans")}
            </Checkbox>
            <Checkbox
              checked={planPersist}
              onChange={(event) => setPlanPersist(event.target.checked)}
            >
              {t("advancedSettings.cognition.planPersist")}
            </Checkbox>
            <Button
              type="primary"
              size="small"
              loading={planning}
              disabled={!planTask.trim()}
              onClick={() => void runPlan()}
            >
              {t("advancedSettings.cognition.planRun")}
            </Button>
          </div>

          {plan === null ? (
            <Empty description={t("advancedSettings.cognition.planEmpty")} />
          ) : (
            <div className={styles.planResult}>
              <div className={styles.planMeta}>
                <span>
                  {t("advancedSettings.cognition.planConfidence")}:{" "}
                  {percent(plan.confidence)}
                </span>
                {plan.memory && plan.memory.samples > 0 ? (
                  <Tag color={plan.memory.success_rate < 0.5 ? "red" : "green"}>
                    {t("advancedSettings.cognition.planTransfer", {
                      samples: plan.memory.samples,
                      rate: percent(plan.memory.success_rate),
                    })}
                  </Tag>
                ) : null}
                {planId ? (
                  <Tag color="blue" title={planId}>
                    {t("advancedSettings.cognition.planId")}: {planId.slice(-6)}
                  </Tag>
                ) : null}
                {plan.warnings.map((warning) => (
                  <Tag key={warning} color="orange">
                    {warning}
                  </Tag>
                ))}
                {replanNote ? <Tag color="purple">{replanNote}</Tag> : null}
              </div>
              {plan.gaps.length ? (
                <div className={styles.planMeta}>
                  <span>{t("advancedSettings.cognition.planGaps")}</span>
                  {plan.gaps.map((gap) => (
                    <Tag
                      key={`${gap.rule_id}-${gap.missing.join("|")}`}
                      color="gold"
                      title={gap.explanation}
                    >
                      {gap.missing.join("、")}
                    </Tag>
                  ))}
                </div>
              ) : null}
              {progress ? (
                <div className={styles.planMeta}>
                  <Tag color={progress.complete ? "green" : "blue"}>
                    {t("advancedSettings.cognition.planDone")}:{" "}
                    {progress.done.length}/{plan.steps.length}
                  </Tag>
                  {progress.next_step ? (
                    <Tag color="geekblue">
                      {t("advancedSettings.cognition.planNext")}:{" "}
                      {progress.next_step}
                    </Tag>
                  ) : null}
                  {progress.blocked.length ? (
                    <Tag color="orange">
                      {t("advancedSettings.cognition.planBlocked")}:{" "}
                      {progress.blocked.join(", ")}
                    </Tag>
                  ) : null}
                  {progress.failed.length ? (
                    <Tag color="red">
                      {t("advancedSettings.cognition.planFailedSteps")}:{" "}
                      {progress.failed.join(", ")}
                    </Tag>
                  ) : null}
                  {progress.failed.length ? (
                    <Button
                      size="small"
                      loading={replanning}
                      onClick={() => void runReplan()}
                    >
                      {t("advancedSettings.cognition.planReplan")}
                    </Button>
                  ) : null}
                </div>
              ) : null}
              <ol className={styles.stepList}>
                {plan.steps.map((step) => (
                  <li key={step.id} className={styles.stepItem}>
                    <div className={styles.stepHead}>
                      <Tag color="blue">{step.id}</Tag>
                      <span>{step.action}</span>
                      <span className={styles.stepConfidence}>
                        {percent(step.confidence)}
                      </span>
                      <Select
                        size="small"
                        className={styles.stepStatus}
                        value={stepStatus[step.id] ?? "pending"}
                        onChange={(value: StepStatus) =>
                          setStep(step.id, value)
                        }
                        options={[
                          {
                            value: "pending",
                            label: t("advancedSettings.cognition.stepPending"),
                          },
                          {
                            value: "done",
                            label: t("advancedSettings.cognition.stepDone"),
                          },
                          {
                            value: "failed",
                            label: t("advancedSettings.cognition.stepFailed"),
                          },
                        ]}
                      />
                    </div>
                    <div className={styles.stepRationale}>{step.rationale}</div>
                    <div className={styles.stepMeta}>
                      {step.depends_on.length ? (
                        <span>
                          {t("advancedSettings.cognition.stepDepends")}:{" "}
                          {step.depends_on.join(", ")}
                        </span>
                      ) : null}
                      {step.evidence.length ? (
                        <span>
                          {t("advancedSettings.cognition.stepEvidence")}:{" "}
                          {step.evidence.join(", ")}
                        </span>
                      ) : null}
                    </div>
                  </li>
                ))}
              </ol>
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
}
