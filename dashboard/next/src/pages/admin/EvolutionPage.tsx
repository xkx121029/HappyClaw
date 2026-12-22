import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  AlertTriangle,
  ChevronRight,
  CircleSlash,
  Code2,
  Lightbulb,
  Play,
  RefreshCw,
  RotateCcw,
  Sparkles,
} from "lucide-react";
import { ApiError } from "@/api/client";
import {
  evolutionApi,
  type EvolutionCodeFileEntry,
  type EvolutionCodeJob,
  type EvolutionIssue,
  type EvolutionPolicy,
  type EvolutionProposal,
  type EvolutionRunResult,
  type EvolutionSignal,
  type EvolutionStatus,
  type EvolutionVersion,
} from "@/api/advanced";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  ConfirmDialog,
  Empty,
  Field,
  Input,
  Modal,
  Select,
  Skeleton,
  Switch,
  Table,
  Tag,
  Textarea,
  toast,
  type Tone,
} from "@/ui";
import { formatRelative } from "@/lib/format";

type SectionKey = "overview" | "signals" | "proposals" | "issues" | "code" | "versions";

const LEVELS = ["L0", "L1", "L2", "L3", "L4"] as const;

function statusTone(status?: string): Tone {
  switch ((status ?? "").toLowerCase()) {
    case "applied":
    case "pass":
    case "done":
    case "confirmed":
    case "approved":
      return "success";
    case "warn":
    case "claimed":
    case "ready":
    case "running":
      return "warning";
    case "fail":
    case "rejected":
    case "failed":
    case "reverted":
    case "dismissed":
      return "danger";
    default:
      return "neutral";
  }
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof Error ? error.message : fallback;
}

export default function EvolutionPage() {
  const { t } = useTranslation();
  const [section, setSection] = useState<SectionKey>("overview");
  const [agentId, setAgentId] = useState("main");
  const [busy, setBusy] = useState(false);

  const [status, setStatus] = useState<EvolutionStatus | null>(null);
  const [policy, setPolicy] = useState<EvolutionPolicy | null>(null);
  const [signals, setSignals] = useState<EvolutionSignal[]>([]);
  const [proposals, setProposals] = useState<EvolutionProposal[]>([]);
  const [issues, setIssues] = useState<EvolutionIssue[]>([]);
  const [jobs, setJobs] = useState<EvolutionCodeJob[]>([]);
  const [versions, setVersions] = useState<EvolutionVersion[]>([]);
  const [currentVersion, setCurrentVersion] = useState<string | undefined>(undefined);
  const [loading, setLoading] = useState(true);

  const [detail, setDetail] = useState<EvolutionProposal | null>(null);
  const [detailBusy, setDetailBusy] = useState(false);
  const [forceApply, setForceApply] = useState<EvolutionProposal | null>(null);
  const [forceIssues, setForceIssues] = useState<string[]>([]);
  const [rejectTarget, setRejectTarget] = useState<EvolutionProposal | null>(null);
  const [rejectReason, setRejectReason] = useState("");
  const [rollbackTarget, setRollbackTarget] = useState<string | null>(null);
  const [lastRun, setLastRun] = useState<EvolutionRunResult | null>(null);

  const [createOpen, setCreateOpen] = useState(false);
  const [draft, setDraft] = useState({
    agent_id: "main",
    kind: "soul",
    target_path: "SOUL.md",
    title: "",
    rationale: "",
    content: "",
  });

  const [jobOpen, setJobOpen] = useState(false);
  const [jobGoal, setJobGoal] = useState("");
  const [jobDetail, setJobDetail] = useState<EvolutionCodeJob | null>(null);
  const [jobFiles, setJobFiles] = useState<EvolutionCodeFileEntry[]>([]);
  const [jobFilePath, setJobFilePath] = useState("");
  const [jobFileContent, setJobFileContent] = useState("");
  const [jobDiff, setJobDiff] = useState("");

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [s, p, sg, pr, is, cj, vs] = await Promise.all([
        evolutionApi.status().catch(() => null),
        evolutionApi.policy().catch(() => null),
        evolutionApi.signals(agentId).catch(() => []),
        evolutionApi.proposals({ agentId, limit: 100 }).catch(() => []),
        evolutionApi.issues({ agentId, limit: 100 }).catch(() => []),
        evolutionApi.codeJobs().catch(() => []),
        evolutionApi.versions().catch(() => ({ current: undefined, versions: [] })),
      ]);
      setStatus(s);
      setPolicy(p);
      setSignals(sg);
      setProposals(pr);
      setIssues(is);
      setJobs(cj);
      setVersions(vs.versions);
      setCurrentVersion(vs.current);
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const withBusy = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  const runOnce = () =>
    withBusy(async () => {
      try {
        const result = await evolutionApi.runOnce(agentId);
        setLastRun(result);
        toast.success(t("evolution.runDone"));
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const updatePolicy = (patch: Partial<EvolutionPolicy>) =>
    withBusy(async () => {
      try {
        setPolicy(await evolutionApi.putPolicy(patch));
        toast.success(t("common.success"));
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const openDetail = async (id: string) => {
    setDetailBusy(true);
    try {
      setDetail(await evolutionApi.getProposal(id));
    } catch (error) {
      toast.error(messageOf(error, t("errors.loadFailed")));
    } finally {
      setDetailBusy(false);
    }
  };

  const applyProposal = (id: string, force = false) =>
    withBusy(async () => {
      try {
        await evolutionApi.apply(id, force);
        setForceApply(null);
        setDetail(null);
        toast.success(t("evolution.applied"));
        await loadAll();
      } catch (error) {
        if (error instanceof ApiError && error.code === "EVOLUTION_GATE_FAILED") {
          const details = error.details as { issues?: Array<{ level: string; message: string }> } | undefined;
          const warns = (details?.issues ?? []).filter((i) => i.level === "warn").map((i) => i.message);
          if (warns.length > 0) {
            setForceApply({ id } as EvolutionProposal);
            setForceIssues(warns);
            return;
          }
        }
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const revertProposal = (id: string) =>
    withBusy(async () => {
      try {
        await evolutionApi.revert(id);
        setDetail(null);
        toast.success(t("evolution.reverted"));
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const rejectProposal = () => {
    if (!rejectTarget) return;
    void withBusy(async () => {
      try {
        await evolutionApi.reject(rejectTarget.id ?? rejectTarget.proposal_id ?? "", rejectReason);
        setRejectTarget(null);
        setRejectReason("");
        setDetail(null);
        toast.success(t("common.success"));
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });
  };

  const createProposal = () =>
    withBusy(async () => {
      try {
        const created = await evolutionApi.createProposal({
          agent_id: draft.agent_id,
          kind: draft.kind,
          target_path: draft.target_path,
          title: draft.title,
          rationale: draft.rationale,
          content: draft.content,
        });
        setCreateOpen(false);
        toast.success(t("evolution.proposalCreated"));
        await loadAll();
        await openDetail(created.id ?? "");
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const claimIssue = (id: string) =>
    withBusy(async () => {
      try {
        await evolutionApi.claimIssue(id);
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const dismissIssue = (id: string) =>
    withBusy(async () => {
      try {
        await evolutionApi.dismissIssue(id);
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const rollback = () => {
    if (!rollbackTarget) return;
    void withBusy(async () => {
      try {
        await evolutionApi.rollbackVersion(rollbackTarget);
        setRollbackTarget(null);
        toast.success(t("evolution.rolledBack"));
        await loadAll();
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });
  };

  const createJob = () =>
    withBusy(async () => {
      try {
        const job = await evolutionApi.createCodeJob(agentId, jobGoal);
        setJobOpen(false);
        setJobGoal("");
        await loadAll();
        await openJob(job.id);
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const openJob = async (id: string) => {
    setDetailBusy(true);
    try {
      const [job, files, diff] = await Promise.all([
        evolutionApi.getCodeJob(id),
        evolutionApi.codeFiles(id),
        evolutionApi.codeJobDiff(id).catch(() => ({ job_id: id, diff: "" })),
      ]);
      setJobDetail(job);
      setJobFiles(files);
      setJobDiff(diff.diff ?? "");
    } catch (error) {
      toast.error(messageOf(error, t("errors.loadFailed")));
    } finally {
      setDetailBusy(false);
    }
  };

  const readJobFile = async (path: string) => {
    try {
      const res = await evolutionApi.readCodeFile(jobDetail!.id, path);
      setJobFilePath(path);
      setJobFileContent(res.content ?? "");
    } catch (error) {
      toast.error(messageOf(error, t("errors.loadFailed")));
    }
  };

  const saveJobFile = () =>
    withBusy(async () => {
      if (!jobDetail) return;
      try {
        await evolutionApi.writeCodeFile(jobDetail.id, jobFilePath, jobFileContent);
        await openJob(jobDetail.id);
        toast.success(t("common.success"));
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const jobAction = (action: "checks" | "approve" | "discard" | "merge" | "build" | "promote") =>
    withBusy(async () => {
      if (!jobDetail) return;
      try {
        switch (action) {
          case "checks":
            await evolutionApi.runCodeChecks(jobDetail.id, ["pytest"]);
            break;
          case "approve":
            await evolutionApi.approveCodeJob(jobDetail.id);
            break;
          case "discard":
            await evolutionApi.discardCodeJob(jobDetail.id);
            break;
          case "merge":
            await evolutionApi.mergeCodeJob(jobDetail.id);
            break;
          case "build":
            await evolutionApi.buildCodeJob(jobDetail.id);
            break;
          case "promote":
            await evolutionApi.promoteCodeJob(jobDetail.id);
            break;
        }
        await openJob(jobDetail.id);
        await loadAll();
        toast.success(t("common.success"));
      } catch (error) {
        toast.error(messageOf(error, t("errors.saveFailed")));
      }
    });

  const applySignal = (signal: EvolutionSignal) => {
    setDraft({
      agent_id: agentId,
      kind: "soul",
      target_path: "SOUL.md",
      title: signal.message.slice(0, 80),
      rationale: signal.message,
      content: "",
    });
    setCreateOpen(true);
  };

  const navItems: Array<{ key: SectionKey; label: string; icon: typeof Activity }> = [
    { key: "overview", label: t("evolution.overview"), icon: Activity },
    { key: "signals", label: t("evolution.signals"), icon: Lightbulb },
    { key: "proposals", label: t("admin.proposals"), icon: Sparkles },
    { key: "issues", label: t("evolution.issues"), icon: CircleSlash },
    { key: "code", label: t("evolution.codeLab"), icon: Code2 },
    { key: "versions", label: t("evolution.versions"), icon: RotateCcw },
  ];

  return (
    <div className="hc-page">
      <PageHeader
        title={t("evolution.title")}
        description={t("evolution.subtitle")}
        actions={
          <div className="hc-row">
            <Select
              size="sm"
              value={agentId}
              onChange={(e) => setAgentId(e.target.value)}
              options={[{ value: "main", label: "main" }]}
              aria-label={t("evolution.agent")}
            />
            <Button size="sm" variant="secondary" icon={<RefreshCw size={12} />} onClick={() => void loadAll()}>
              {t("common.refresh")}
            </Button>
          </div>
        }
      />

      <nav className="hc-row" style={{ gap: 4, flexWrap: "wrap", marginBottom: "var(--hc-sp-md)" }}>
        {navItems.map((item) => (
          <Button
            key={item.key}
            size="sm"
            variant={section === item.key ? "primary" : "ghost"}
            icon={<item.icon size={13} />}
            onClick={() => setSection(item.key)}
          >
            {item.label}
          </Button>
        ))}
      </nav>

      {section === "overview" ? (
        <div className="hc-stack">
          <SectionCard title={t("evolution.status")} description={t("evolution.statusDesc")}>
            {loading && !status ? (
              <Skeleton height={120} />
            ) : (
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.status")}</span>
                  <Tag tone={status?.enabled ? "success" : "neutral"}>
                    {status?.enabled ? t("common.enabled") : t("common.disabled")}
                  </Tag>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("evolution.trustEffective")}</span>
                  <span className="hc-row" style={{ gap: 6 }}>
                    <Tag tone="brand">{policy?.effective_level ?? "—"}</Tag>
                    {policy?.downgrade_reason ? (
                      <span style={{ color: "var(--hc-text-3)", fontSize: "var(--hc-fs-2xs)" }}>
                        {policy.downgrade_reason}
                      </span>
                    ) : null}
                  </span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("evolution.currentVersion")}</span>
                  <span>{currentVersion ?? status?.current_version ?? "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("admin.proposals")}</span>
                  <span>{status?.counts?.proposals ?? proposals.length}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("evolution.currentVersion")}</span>
                  <span>{status?.last_run_at ? formatRelative(Number(status.last_run_at)) : "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("evolution.codeLab")}</span>
                  <Tag tone={status?.code_lab?.enabled ? "success" : "neutral"}>
                    {status?.code_lab?.enabled ? t("common.enabled") : t("common.disabled")}
                  </Tag>
                </div>
                <Button
                  size="sm"
                  variant="secondary"
                  icon={<Play size={12} />}
                  disabled={busy}
                  onClick={runOnce}
                >
                  {t("admin.runOnce")}
                </Button>
                {lastRun ? (
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
                    {t("evolution.lastRun")}: {JSON.stringify(lastRun)}
                  </div>
                ) : null}
              </div>
            )}
          </SectionCard>

          <SectionCard title={t("evolution.policy")} description={t("evolution.policyDesc")}>
            {!policy ? (
              <Skeleton height={80} />
            ) : (
              <div className="hc-stack">
                <Field label={t("evolution.trustLevel")}>
                  <Select
                    value={policy.trust_level}
                    options={LEVELS.map((level) => ({ value: level, label: t(`evolution.trust${level}`) }))}
                    onChange={(e) => void updatePolicy({ trust_level: e.target.value })}
                    disabled={busy}
                  />
                </Field>
                <div className="hc-row" style={{ gap: "var(--hc-sp-lg)", flexWrap: "wrap" }}>
                  <Switch
                    label={t("evolution.autoApply")}
                    checked={Boolean(policy.auto_apply)}
                    onChange={(v) => void updatePolicy({ auto_apply: v })}
                    disabled={busy}
                  />
                  <Switch
                    label={t("evolution.evalOnApply")}
                    checked={Boolean(policy.eval_on_apply)}
                    onChange={(v) => void updatePolicy({ eval_on_apply: v })}
                    disabled={busy}
                  />
                  <Switch
                    label={t("evolution.buildEnabled")}
                    checked={Boolean(policy.build_enabled)}
                    onChange={(v) => void updatePolicy({ build_enabled: v })}
                    disabled={busy}
                  />
                  <Switch
                    label={t("evolution.paused")}
                    checked={Boolean(policy.paused)}
                    onChange={(v) => void updatePolicy({ paused: v })}
                    disabled={busy}
                  />
                </div>
                {policy.effective_level !== policy.trust_level ? (
                  <div className="hc-row" style={{ gap: 6, color: "var(--hc-text-3)" }}>
                    <AlertTriangle size={14} />
                    <span style={{ fontSize: "var(--hc-fs-2xs)" }}>
                      {t("evolution.downgraded")}: {policy.effective_level}
                      {policy.downgrade_reason ? ` (${policy.downgrade_reason})` : ""}
                    </span>
                  </div>
                ) : null}
              </div>
            )}
          </SectionCard>
        </div>
      ) : null}

      {section === "signals" ? (
        <SectionCard title={t("evolution.signals")} description={t("evolution.signalsDesc")}>
          {signals.length === 0 ? (
            <Empty title={t("common.empty")} />
          ) : (
            <div className="hc-list">
              {signals.map((signal, i) => (
                <div className="hc-list-row" key={`${signal.source}-${i}`}>
                  <div className="hc-grow" style={{ minWidth: 0 }}>
                    <div className="hc-row" style={{ gap: 8 }}>
                      <Tag tone="info">{signal.source}</Tag>
                      <span className="hc-truncate">{signal.message}</span>
                    </div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {signal.count} · {formatRelative(signal.latest_at)}
                    </div>
                  </div>
                  <Button size="sm" variant="ghost" onClick={() => applySignal(signal)}>
                    {t("evolution.useAsReason")}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </SectionCard>
      ) : null}

      {section === "proposals" ? (
        <SectionCard
          title={t("admin.proposals")}
          padded={false}
          actions={
            <Button size="sm" icon={<Sparkles size={12} />} onClick={() => setCreateOpen(true)}>
              {t("evolution.createProposal")}
            </Button>
          }
        >
          {proposals.length === 0 ? (
            <div style={{ padding: "var(--hc-sp-md)" }}>
              <Empty title={t("common.empty")} />
            </div>
          ) : (
            <Table
              columns={[
                { key: "title", header: t("common.name"), render: (row: EvolutionProposal) => row.title ?? row.id },
                { key: "target", header: t("admin.target"), render: (row) => row.target_path ?? "—" },
                {
                  key: "gate",
                  header: t("evolution.gate"),
                  render: (row) => <Tag tone={statusTone(row.gate?.status)}>{row.gate?.status ?? "—"}</Tag>,
                },
                {
                  key: "status",
                  header: t("common.status"),
                  render: (row) => <Tag tone={statusTone(row.status)}>{row.status ?? "—"}</Tag>,
                },
                {
                  key: "actions",
                  header: t("common.actions"),
                  align: "right",
                  render: (row) => (
                    <div className="hc-row" style={{ justifyContent: "flex-end" }}>
                      <Button size="sm" variant="ghost" onClick={() => void openDetail(row.id ?? row.proposal_id ?? "")}>
                        {t("common.open")}
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy || row.status === "applied"}
                        onClick={() => void applyProposal(row.id ?? row.proposal_id ?? "")}
                      >
                        {t("admin.apply")}
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy || row.status === "rejected"}
                        onClick={() => setRejectTarget(row)}
                      >
                        {t("admin.reject")}
                      </Button>
                    </div>
                  ),
                },
              ]}
              rows={proposals}
              rowKey={(row: EvolutionProposal) => row.id ?? row.proposal_id ?? ""}
            />
          )}
        </SectionCard>
      ) : null}

      {section === "issues" ? (
        <SectionCard title={t("evolution.issues")} description={t("evolution.issuesDesc")}>
          {issues.length === 0 ? (
            <Empty title={t("common.empty")} />
          ) : (
            <Table
              columns={[
                { key: "title", header: t("common.name"), render: (row: EvolutionIssue) => row.title },
                { key: "target", header: t("admin.target"), render: (row) => row.target_path },
                { key: "score", header: t("evolution.score"), render: (row) => row.score.toFixed(2) },
                {
                  key: "status",
                  header: t("common.status"),
                  render: (row) => <Tag tone={statusTone(row.status)}>{row.status}</Tag>,
                },
                {
                  key: "actions",
                  header: t("common.actions"),
                  align: "right",
                  render: (row) => (
                    <div className="hc-row" style={{ justifyContent: "flex-end" }}>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy || row.status !== "open"}
                        onClick={() => void claimIssue(row.id)}
                      >
                        {t("evolution.claim")}
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy || row.status === "dismissed"}
                        onClick={() => void dismissIssue(row.id)}
                      >
                        {t("evolution.dismiss")}
                      </Button>
                    </div>
                  ),
                },
              ]}
              rows={issues}
              rowKey={(row: EvolutionIssue) => row.id}
            />
          )}
        </SectionCard>
      ) : null}

      {section === "code" ? (
        <SectionCard
          title={t("evolution.codeLab")}
          description={t("evolution.codeLabDesc")}
          actions={
            <Button size="sm" icon={<Code2 size={12} />} onClick={() => setJobOpen(true)}>
              {t("evolution.newJob")}
            </Button>
          }
        >
          {jobs.length === 0 ? (
            <Empty title={t("common.empty")} />
          ) : (
            <Table
              columns={[
                { key: "goal", header: t("evolution.goal"), render: (row: EvolutionCodeJob) => row.goal || row.id },
                { key: "stage", header: t("evolution.stage"), render: (row) => row.stage },
                {
                  key: "status",
                  header: t("common.status"),
                  render: (row) => <Tag tone={statusTone(row.status)}>{row.status}</Tag>,
                },
                {
                  key: "actions",
                  header: t("common.actions"),
                  align: "right",
                  render: (row) => (
                    <Button size="sm" variant="ghost" onClick={() => void openJob(row.id)}>
                      {t("common.open")}
                    </Button>
                  ),
                },
              ]}
              rows={jobs}
              rowKey={(row: EvolutionCodeJob) => row.id}
            />
          )}
        </SectionCard>
      ) : null}

      {section === "versions" ? (
        <SectionCard title={t("evolution.versions")} description={t("evolution.versionsDesc")}>
          {versions.length === 0 ? (
            <Empty title={t("common.empty")} />
          ) : (
            <Table
              columns={[
                {
                  key: "version",
                  header: t("evolution.version"),
                  render: (row: EvolutionVersion) => (
                    <span className="hc-row" style={{ gap: 6 }}>
                      {row.version ?? "—"}
                      {row.version === currentVersion ? <Tag tone="success">{t("evolution.current")}</Tag> : null}
                    </span>
                  ),
                },
                {
                  key: "actions",
                  header: t("common.actions"),
                  align: "right",
                  render: (row) => (
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy || !row.version || row.version === currentVersion}
                      onClick={() => setRollbackTarget(String(row.version))}
                    >
                      {t("evolution.rollback")}
                    </Button>
                  ),
                },
              ]}
              rows={versions}
              rowKey={(row: EvolutionVersion, i) => String(row.version ?? i)}
            />
          )}
        </SectionCard>
      ) : null}

      {/* proposal details */}
      <Modal
        open={detail !== null}
        onClose={() => setDetail(null)}
        title={detail?.title ?? t("admin.proposals")}
        size="lg"
        footer={
          detail ? (
            <div className="hc-row" style={{ justifyContent: "flex-end" }}>
              <Button
                size="sm"
                variant="secondary"
                icon={<RefreshCw size={12} />}
                disabled={detailBusy || busy}
                onClick={() => {
                  if (!detail) return;
                  void evolutionApi
                    .evaluateProposal(detail.id ?? "")
                    .then((p) => setDetail(p))
                    .catch((e) => toast.error(messageOf(e, t("errors.saveFailed"))));
                }}
              >
                {t("evolution.reEvaluate")}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                disabled={busy || detail.status === "applied"}
                onClick={() => void applyProposal(detail.id ?? "")}
              >
                {t("admin.apply")}
              </Button>
              {detail.versions && detail.versions.length > 0 ? (
                <Button
                  size="sm"
                  variant="secondary"
                  icon={<RotateCcw size={12} />}
                  disabled={busy}
                  onClick={() => void revertProposal(detail.id ?? "")}
                >
                  {t("evolution.revert")}
                </Button>
              ) : null}
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setRejectTarget(detail)}>
                {t("admin.reject")}
              </Button>
            </div>
          ) : undefined
        }
      >
        {detailBusy ? (
          <Skeleton height={200} />
        ) : detail ? (
          <div className="hc-stack">
            <div className="hc-row" style={{ gap: 8, flexWrap: "wrap" }}>
              <Tag tone={statusTone(detail.status)}>{detail.status}</Tag>
              <Tag tone={statusTone(detail.gate?.status)}>{detail.gate?.status}</Tag>
              <span className="hc-muted">{detail.target_path}</span>
            </div>
            {detail.rationale ? (
              <div>
                <div className="hc-muted" style={{ fontSize: "var(--hc-fs-2xs)" }}>{t("evolution.rationale")}</div>
                <div>{detail.rationale}</div>
              </div>
            ) : null}
            {detail.gate?.issues && detail.gate.issues.length > 0 ? (
              <div className="hc-stack" style={{ gap: 4 }}>
                {detail.gate.issues.map((issue, i) => (
                  <div key={i} className="hc-row" style={{ gap: 6 }}>
                    <Tag tone={statusTone(issue.level)}>{issue.level}</Tag>
                    <span>{issue.message}</span>
                  </div>
                ))}
              </div>
            ) : null}
            {detail.diff ? (
              <pre
                style={{
                  overflow: "auto",
                  maxHeight: 320,
                  background: "var(--hc-surface-1)",
                  padding: "var(--hc-sp-sm)",
                  fontSize: "var(--hc-fs-2xs)",
                }}
              >
                {detail.diff}
              </pre>
            ) : null}
          </div>
        ) : null}
      </Modal>

      {/* force-apply confirmation after gate warnings */}
      <ConfirmDialog
        open={forceApply !== null}
        title={t("evolution.gateWarnTitle")}
        description={
          <div className="hc-stack" style={{ gap: 4 }}>
            <span>{t("evolution.gateWarnDesc")}</span>
            {forceIssues.map((msg, i) => (
              <span key={i} style={{ color: "var(--hc-text-3)" }}>· {msg}</span>
            ))}
          </div>
        }
        confirmText={t("evolution.stillApply")}
        busy={busy}
        onConfirm={() => {
          if (forceApply) void applyProposal(forceApply.id ?? "", true);
        }}
        onCancel={() => {
          setForceApply(null);
          setForceIssues([]);
        }}
      />

      {/* rejection reason */}
      <Modal
        open={rejectTarget !== null}
        onClose={() => setRejectTarget(null)}
        title={t("admin.reject")}
        size="sm"
        footer={
          <div className="hc-row" style={{ justifyContent: "flex-end" }}>
            <Button size="sm" variant="ghost" onClick={() => setRejectTarget(null)}>
              {t("common.cancel")}
            </Button>
            <Button size="sm" variant="danger" disabled={busy} onClick={rejectProposal}>
              {t("admin.reject")}
            </Button>
          </div>
        }
      >
        <Field label={t("evolution.reason")}>
          <Textarea
            value={rejectReason}
            onChange={(e) => setRejectReason(e.target.value)}
            rows={4}
            placeholder={t("evolution.reasonHint")}
          />
        </Field>
      </Modal>

      {/* create proposal */}
      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("evolution.createProposal")}
        size="lg"
        footer={
          <div className="hc-row" style={{ justifyContent: "flex-end" }}>
            <Button size="sm" variant="ghost" onClick={() => setCreateOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button size="sm" disabled={busy || !draft.content.trim()} onClick={() => void createProposal()}>
              {t("common.create")}
            </Button>
          </div>
        }
      >
        <div className="hc-stack">
          <div className="hc-row" style={{ gap: "var(--hc-sp-sm)" }}>
            <Field label={t("evolution.agent")}>
              <Input value={draft.agent_id} onChange={(e) => setDraft({ ...draft, agent_id: e.target.value })} />
            </Field>
            <Field label={t("evolution.kind")}>
              <Select
                value={draft.kind}
                options={[
                  { value: "soul", label: "SOUL.md" },
                  { value: "agents", label: "AGENTS.md" },
                  { value: "memory", label: "MEMORY.md / USER.md" },
                  { value: "skill", label: "SKILL.md" },
                ]}
                onChange={(e) => {
                  const kind = e.target.value;
                  const path = kind === "soul" ? "SOUL.md" : kind === "agents" ? "AGENTS.md" : kind === "memory" ? "MEMORY.md" : draft.target_path;
                  setDraft({ ...draft, kind, target_path: path });
                }}
              />
            </Field>
            <Field label={t("admin.target")}>
              <Input value={draft.target_path} onChange={(e) => setDraft({ ...draft, target_path: e.target.value })} />
            </Field>
          </div>
          <Field label={t("common.name")}>
            <Input value={draft.title} onChange={(e) => setDraft({ ...draft, title: e.target.value })} />
          </Field>
          <Field label={t("evolution.rationale")}>
            <Textarea
              value={draft.rationale}
              onChange={(e) => setDraft({ ...draft, rationale: e.target.value })}
              rows={3}
            />
          </Field>
          <Field label={t("evolution.content")}>
            <Textarea
              value={draft.content}
              onChange={(e) => setDraft({ ...draft, content: e.target.value })}
              rows={10}
            />
          </Field>
        </div>
      </Modal>

      {/* new code job */}
      <Modal
        open={jobOpen}
        onClose={() => setJobOpen(false)}
        title={t("evolution.newJob")}
        size="md"
        footer={
          <div className="hc-row" style={{ justifyContent: "flex-end" }}>
            <Button size="sm" variant="ghost" onClick={() => setJobOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void createJob()}>
              {t("common.create")}
            </Button>
          </div>
        }
      >
        <Field label={t("evolution.goal")}>
          <Textarea value={jobGoal} onChange={(e) => setJobGoal(e.target.value)} rows={4} />
        </Field>
      </Modal>

      {/* code job details */}
      <Modal
        open={jobDetail !== null}
        onClose={() => setJobDetail(null)}
        title={jobDetail?.goal || t("evolution.codeLab")}
        size="xl"
        footer={
          jobDetail ? (
            <div className="hc-row" style={{ gap: 6, flexWrap: "wrap", justifyContent: "flex-end" }}>
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => void jobAction("checks")}>
                {t("evolution.runChecks")}
              </Button>
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => void jobAction("approve")}>
                {t("evolution.approve")}
              </Button>
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => void jobAction("merge")}>
                {t("evolution.merge")}
              </Button>
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => void jobAction("build")}>
                {t("evolution.build")}
              </Button>
              <Button size="sm" disabled={busy} onClick={() => void jobAction("promote")}>
                {t("evolution.promote")}
              </Button>
              <Button size="sm" variant="danger-ghost" disabled={busy} onClick={() => void jobAction("discard")}>
                {t("evolution.discard")}
              </Button>
            </div>
          ) : undefined
        }
      >
        {detailBusy ? (
          <Skeleton height={200} />
        ) : jobDetail ? (
          <div className="hc-stack">
            <div className="hc-row" style={{ gap: 8 }}>
              <Tag tone={statusTone(jobDetail.status)}>{jobDetail.status}</Tag>
              <Tag tone="info">{jobDetail.stage}</Tag>
            </div>
            {jobDetail.checks && jobDetail.checks.length > 0 ? (
              <div className="hc-row" style={{ gap: 6, flexWrap: "wrap" }}>
                {jobDetail.checks.map((c, i) => (
                  <Tag key={i} tone={c.ok ? "success" : "danger"}>
                    {c.name ?? i}: {c.ok ? "ok" : "fail"}
                  </Tag>
                ))}
              </div>
            ) : null}
            <div className="hc-row" style={{ gap: "var(--hc-sp-md)", alignItems: "flex-start" }}>
              <div style={{ minWidth: 180, maxHeight: 300, overflow: "auto" }}>
                <div className="hc-muted" style={{ fontSize: "var(--hc-fs-2xs)" }}>{t("evolution.files")}</div>
                {jobFiles.map((f, i) => (
                  <button
                    key={i}
                    type="button"
                    className="hc-truncate"
                    style={{ display: "block", width: "100%", textAlign: "left", padding: 4, cursor: "pointer" }}
                    onClick={() => void readJobFile(f.path)}
                  >
                    <ChevronRight size={12} /> {f.path}
                  </button>
                ))}
              </div>
              <div className="hc-grow">
                <Field label={jobFilePath || t("evolution.fileEditor")}>
                  <Textarea
                    value={jobFileContent}
                    onChange={(e) => setJobFileContent(e.target.value)}
                    rows={10}
                    disabled={!jobFilePath}
                  />
                </Field>
                {jobFilePath ? (
                  <Button size="sm" variant="secondary" disabled={busy} onClick={() => void saveJobFile()}>
                    {t("evolution.saveToCopy")}
                  </Button>
                ) : null}
              </div>
            </div>
            {jobDiff ? (
              <div>
                <div className="hc-muted" style={{ fontSize: "var(--hc-fs-2xs)" }}>{t("evolution.diff")}</div>
                <pre style={{ overflow: "auto", maxHeight: 240, background: "var(--hc-surface-1)", padding: "var(--hc-sp-sm)", fontSize: "var(--hc-fs-2xs)" }}>
                  {jobDiff}
                </pre>
              </div>
            ) : null}
          </div>
        ) : null}
      </Modal>

      {/* version rollback */}
      <ConfirmDialog
        open={rollbackTarget !== null}
        title={t("evolution.rollback")}
        description={`${t("evolution.rollbackConfirm")} ${rollbackTarget ?? ""}`}
        danger
        busy={busy}
        onConfirm={rollback}
        onCancel={() => setRollbackTarget(null)}
      />
    </div>
  );
}
