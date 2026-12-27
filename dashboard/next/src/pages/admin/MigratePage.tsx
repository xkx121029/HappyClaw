import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowRightLeft,
  CheckCircle2,
  Circle,
  Container,
  Database,
  Folder,
  HardDrive,
  RefreshCw,
  RotateCcw,
  XCircle,
} from "lucide-react";
import {
  happyclawMigrationApi,
  type HappyClawJob,
  type HappyClawSource,
  type HappyClawSourceDetail,
  type HappyClawWarning,
  type HappyClawScanResult,
} from "@/api/migration";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { formatBytes, formatDateTime } from "@/lib/format";
import { refreshAgents } from "@/stores/agents";
import {
  Button,
  ConfirmDialog,
  Empty,
  Progress,
  Skeleton,
  Tag,
  toast,
  type Tone,
} from "@/ui";

const JOB_STORAGE_KEY = "hc:happyclaw-migration-job";
const BACKUP_DIR_NAME = "migration-backups";

const STATUS_TONE: Record<string, Tone> = {
  queued: "neutral",
  running: "info",
  succeeded: "success",
  failed: "danger",
};

const STAGE_KEYS: Record<string, string> = {
  validate: "migration.stageValidate",
  snapshot: "migration.stageSnapshot",
  backup: "migration.stageBackup",
  files: "migration.stageFiles",
  database: "migration.stageDatabase",
  verify: "migration.stageVerify",
};

function StepIcon({ status }: { status: string }) {
  if (status === "done") return <CheckCircle2 size={15} style={{ color: "var(--hc-success)" }} />;
  if (status === "running") return <RefreshCw size={15} style={{ color: "var(--hc-brand)" }} />;
  if (status === "failed") return <XCircle size={15} style={{ color: "var(--hc-danger)" }} />;
  return <Circle size={15} style={{ color: "var(--hc-text-4)" }} />;
}

export default function MigratePage() {
  const { t } = useTranslation();
  const [scan, setScan] = useState<HappyClawScanResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<HappyClawSourceDetail | null>(null);
  const [confirmSource, setConfirmSource] = useState<HappyClawSource | null>(null);
  const [starting, setStarting] = useState(false);
  const [job, setJob] = useState<HappyClawJob | null>(null);

  const warningText = useCallback(
    (warning: HappyClawWarning): string => {
      switch (warning.code) {
        case "docker_unavailable":
          return t("migration.warnDockerUnavailable");
        case "docker_scan_failed":
          return t("migration.warnDockerScanFailed", { detail: warning.detail ?? "" });
        case "postgres_source":
          return t("migration.warnPostgresSource");
        case "no_database":
          return t("migration.warnNoDatabase");
        case "db_unreadable":
          return t("migration.warnDbUnreadable");
        default:
          return t("migration.warnUnknown", { code: warning.code });
      }
    },
    [t],
  );

  const sourceWarningText = useCallback(
    (code: string): string => {
      switch (code) {
        case "postgres_source":
          return t("migration.warnPostgresSource");
        case "no_database":
          return t("migration.warnNoDatabase");
        case "db_unreadable":
          return t("migration.warnDbUnreadable");
        default:
          return t("migration.warnUnknown", { code });
      }
    },
    [t],
  );

  const runScan = useCallback(async () => {
    setLoading(true);
    try {
      const result = await happyclawMigrationApi.scan();
      setScan(result);
      setSelectedId((prev) =>
        prev && result.sources.some((item) => item.id === prev)
          ? prev
          : (result.sources[0]?.id ?? null),
      );
      return result;
    } catch (err) {
      toast.error(err instanceof Error ? err.message : t("errors.loadFailed"));
      return null;
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    let active = true;
    (async () => {
      const saved = localStorage.getItem(JOB_STORAGE_KEY);
      if (saved) {
        try {
          const existing = await happyclawMigrationApi.job(saved);
          if (!active) return;
          setJob(existing);
          if (existing.status === "succeeded" || existing.status === "failed") {
            localStorage.removeItem(JOB_STORAGE_KEY);
          }
          return;
        } catch {
          localStorage.removeItem(JOB_STORAGE_KEY);
        }
      }
      if (active) await runScan();
    })();
    return () => {
      active = false;
    };
  }, [runScan]);

  const activeJobId = job?.job_id;
  const activeJobStatus = job?.status;
  useEffect(() => {
    if (!activeJobId || (activeJobStatus !== "queued" && activeJobStatus !== "running")) return;
    const timer = window.setInterval(async () => {
      try {
        const next = await happyclawMigrationApi.job(activeJobId);
        setJob(next);
        if (next.status === "succeeded" || next.status === "failed") {
          localStorage.removeItem(JOB_STORAGE_KEY);
          if (next.status === "succeeded") {
            toast.success(t("migration.jobSucceeded"));
            void refreshAgents();
          } else {
            toast.error(next.error?.message || t("migration.jobFailed"));
          }
        }
      } catch (err) {
        toast.error(err instanceof Error ? err.message : t("errors.loadFailed"));
      }
    }, 800);
    return () => window.clearInterval(timer);
  }, [activeJobId, activeJobStatus, t]);

  useEffect(() => {
    if (!selectedId && !job) {
      setDetail(null);
      return;
    }
    if (!selectedId) return;
    let active = true;
    happyclawMigrationApi
      .detail(selectedId)
      .then((result) => {
        if (active) setDetail(result);
      })
      .catch(() => {
        if (active) setDetail(null);
      });
    return () => {
      active = false;
    };
  }, [selectedId, job]);

  const handleStart = async () => {
    const source = confirmSource;
    if (!source) return;
    setStarting(true);
    try {
      const created = await happyclawMigrationApi.start(source.id);
      setJob(created);
      setConfirmSource(null);
      setDetail(null);
      localStorage.setItem(JOB_STORAGE_KEY, created.job_id);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : t("errors.loadFailed"));
    } finally {
      setStarting(false);
    }
  };

  const handleDismissJob = async () => {
    setJob(null);
    await runScan();
  };

  const sources = scan?.sources ?? [];
  const selected = sources.find((item) => item.id === selectedId) ?? null;
  const activeDetail = detail?.source.id === selectedId ? detail : null;

  return (
    <div className="hc-page">
      <PageHeader
        title={t("migration.title")}
        description={t("migration.desc")}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            loading={loading}
            onClick={() => void runScan()}
          >
            {t("migration.rescan")}
          </Button>
        }
      />

      {scan?.warnings.length ? (
        <SectionCard>
          <div style={{ display: "grid", gap: 8 }}>
            {scan.warnings.map((warning, index) => (
              <div
                key={`${warning.code}-${index}`}
                style={{
                  display: "flex",
                  alignItems: "flex-start",
                  gap: 8,
                  fontSize: "var(--hc-fs-xs)",
                  color: "var(--hc-warning)",
                }}
              >
                <AlertTriangle size={15} style={{ flexShrink: 0, marginTop: 1 }} />
                <span>{warningText(warning)}</span>
              </div>
            ))}
          </div>
        </SectionCard>
      ) : null}

      {job ? (
        <SectionCard title={t("migration.jobTitle")}>
          <div style={{ display: "grid", gap: "var(--hc-sp-md)" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
              <ArrowRightLeft size={18} style={{ color: "var(--hc-brand)" }} />
              <strong style={{ fontSize: "var(--hc-fs-sm)" }}>{job.source_label}</strong>
              <Tag tone={STATUS_TONE[job.status] ?? "neutral"}>
                {t(`migration.job${job.status.charAt(0).toUpperCase()}${job.status.slice(1)}`)}
              </Tag>
              <span style={{ color: "var(--hc-text-3)", fontSize: "var(--hc-fs-2xs)" }}>
                {formatDateTime(job.started_at)}
              </span>
            </div>

            <Progress value={job.progress} />

            <div style={{ display: "flex", justifyContent: "space-between", gap: 8 }}>
              <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-2)" }}>
                {STAGE_KEYS[job.stage] ? t(STAGE_KEYS[job.stage]) : job.stage}
                {job.message ? ` · ${job.message}` : ""}
              </span>
              <span
                style={{
                  fontSize: "var(--hc-fs-xs)",
                  color: "var(--hc-text-3)",
                  fontVariantNumeric: "tabular-nums",
                }}
              >
                {Math.round(job.progress)}%
              </span>
            </div>

            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))",
                gap: 8,
              }}
            >
              {job.steps.map((step) => (
                <div
                  key={step.key}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 6,
                    padding: "8px 10px",
                    borderRadius: "var(--hc-r-sm)",
                    border: "1px solid var(--hc-border-1)",
                    background: "var(--hc-bg-inset)",
                    fontSize: "var(--hc-fs-2xs)",
                    color:
                      step.status === "failed" ? "var(--hc-danger)" : "var(--hc-text-2)",
                  }}
                >
                  <StepIcon status={step.status} />
                  <span>{STAGE_KEYS[step.key] ? t(STAGE_KEYS[step.key]) : step.key}</span>
                </div>
              ))}
            </div>

            {job.error ? (
              <div
                style={{
                  padding: "10px 12px",
                  borderRadius: "var(--hc-r-sm)",
                  background: "var(--hc-danger-soft)",
                  color: "var(--hc-danger)",
                  fontSize: "var(--hc-fs-xs)",
                }}
              >
                <strong>{t("migration.errorLabel")}: </strong>
                {job.error.message}
              </div>
            ) : null}

            {job.result ? (
              <div
                style={{
                  display: "grid",
                  gap: 6,
                  padding: "12px",
                  borderRadius: "var(--hc-r-sm)",
                  background: "var(--hc-bg-inset)",
                  fontSize: "var(--hc-fs-xs)",
                  color: "var(--hc-text-2)",
                }}
              >
                <div>
                  {t("migration.resultSummary", {
                    agents: job.result.stats.agents ?? 0,
                    threads: job.result.stats.threads ?? 0,
                    messages: job.result.stats.thread_messages ?? 0,
                  })}
                </div>
                <div style={{ fontFamily: "var(--hc-font-mono)", color: "var(--hc-text-3)" }}>
                  {t("migration.resultBackup", { path: job.result.backup_dir })}
                </div>
                {job.result.paths_rewritten ? (
                  <div>{t("migration.resultPaths", { count: job.result.paths_rewritten })}</div>
                ) : null}
                {job.result.restart_recommended ? (
                  <div style={{ color: "var(--hc-warning)" }}>{t("migration.resultRestart")}</div>
                ) : null}
              </div>
            ) : null}

            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              {job.status === "succeeded" ? (
                <Button
                  variant="primary"
                  icon={<RotateCcw size={14} />}
                  onClick={() => window.location.reload()}
                >
                  {t("migration.reload")}
                </Button>
              ) : null}
              {job.status === "failed" ? (
                <Button
                  variant="secondary"
                  icon={<RefreshCw size={14} />}
                  onClick={() => setConfirmSource(selected)}
                  disabled={!selected}
                >
                  {t("migration.retry")}
                </Button>
              ) : null}
              {job.status === "succeeded" || job.status === "failed" ? (
                <Button variant="ghost" onClick={() => void handleDismissJob()}>
                  {t("migration.dismissJob")}
                </Button>
              ) : null}
            </div>
          </div>
        </SectionCard>
      ) : null}

      {!job && loading ? (
        <SectionCard>
          <div style={{ display: "grid", gap: 12 }}>
            <Skeleton height={72} />
            <Skeleton height={72} />
          </div>
        </SectionCard>
      ) : null}

      {!job && !loading && sources.length === 0 ? (
        <SectionCard>
          <Empty
            icon={<Database size={26} />}
            title={t("migration.emptyTitle")}
            description={t("migration.emptyDesc")}
            action={
              <Button size="sm" icon={<RefreshCw size={13} />} onClick={() => void runScan()}>
                {t("migration.rescan")}
              </Button>
            }
          />
        </SectionCard>
      ) : null}

      {!job && sources.length > 0 ? (
        <SectionCard
          title={t("migration.detected")}
          description={
            scan
              ? `${t("migration.targetPath", { path: scan.target.home })} · ${t("migration.scanTime", { time: formatDateTime(scan.scanned_at) })}`
              : undefined
          }
        >
          <div style={{ display: "grid", gap: 10 }}>
            {sources.map((source) => {
              const picked = source.id === selectedId;
              const blocked = source.warnings.includes("postgres_source");
              return (
                <div
                  key={source.id}
                  role="button"
                  tabIndex={0}
                  onClick={() => setSelectedId(source.id)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      setSelectedId(source.id);
                    }
                  }}
                  style={{
                    display: "grid",
                    gap: 10,
                    padding: "var(--hc-sp-md)",
                    borderRadius: "var(--hc-r-md)",
                    border: `1px solid ${picked ? "var(--hc-brand)" : "var(--hc-border-1)"}`,
                    background: picked ? "var(--hc-brand-soft)" : "var(--hc-bg-surface)",
                    cursor: "pointer",
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 8,
                      flexWrap: "wrap",
                    }}
                  >
                    {source.kind === "docker" ? (
                      <Container size={17} style={{ color: "var(--hc-brand)" }} />
                    ) : (
                      <HardDrive size={17} style={{ color: "var(--hc-brand)" }} />
                    )}
                    <strong style={{ fontSize: "var(--hc-fs-sm)" }}>{source.label}</strong>
                    <Tag tone="brand" outline>
                      {source.kind === "docker"
                        ? t("migration.kindDocker")
                        : t("migration.kindLocal")}
                    </Tag>
                    {source.version ? <Tag>{source.version}</Tag> : null}
                    {source.warnings.length ? <Tag tone="warning">!</Tag> : null}
                    <div style={{ flex: 1 }} />
                    <Button
                      size="sm"
                      variant="primary"
                      icon={<ArrowRightLeft size={13} />}
                      disabled={blocked || !source.readable}
                      onClick={(event) => {
                        event.stopPropagation();
                        setSelectedId(source.id);
                        setConfirmSource(source);
                      }}
                    >
                      {t("migration.oneClick")}
                    </Button>
                  </div>

                  <div
                    style={{
                      fontSize: "var(--hc-fs-2xs)",
                      color: "var(--hc-text-3)",
                      fontFamily: "var(--hc-font-mono)",
                      overflowWrap: "anywhere",
                    }}
                  >
                    {source.kind === "docker" && source.container
                      ? `${t("migration.containerLabel")}: ${source.container.name} (${source.container.image}) · ${source.data_dir}`
                      : `${t("migration.pathLabel")}: ${source.home || source.data_dir}`}
                  </div>

                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <Tag tone="neutral">{t("migration.statAgents", { count: source.stats.agents })}</Tag>
                    <Tag tone="neutral">
                      {t("migration.statThreads", { count: source.stats.threads })}
                    </Tag>
                    <Tag tone="neutral">
                      {t("migration.statMessages", { count: source.stats.thread_messages })}
                    </Tag>
                    <Tag tone="neutral">
                      {t("migration.statProviders", { count: source.stats.providers })}
                    </Tag>
                    <Tag tone="neutral">
                      {t("migration.size")}: {formatBytes(source.size_bytes)}
                    </Tag>
                  </div>

                  {source.warnings.length ? (
                    <div
                      style={{
                        display: "grid",
                        gap: 4,
                        fontSize: "var(--hc-fs-2xs)",
                        color: "var(--hc-warning)",
                      }}
                    >
                      {source.warnings.map((code) => (
                        <div key={code} style={{ display: "flex", alignItems: "center", gap: 6 }}>
                          <AlertTriangle size={12} />
                          <span>{sourceWarningText(code)}</span>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>
        </SectionCard>
      ) : null}

      {!job && selected && activeDetail ? (
        <SectionCard
          title={t("migration.previewTitle")}
          description={t("migration.previewDesc")}
        >
          <div style={{ display: "grid", gap: "var(--hc-sp-md)" }}>
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
              <Tag tone="info">
                {t("migration.previewTarget")}: {activeDetail.target.agents} /{" "}
                {activeDetail.target.threads}
              </Tag>
              {activeDetail.assets.map((asset) => (
                <Tag key={asset.name} tone="neutral" outline>
                  <Folder size={11} style={{ verticalAlign: "-1px", marginRight: 4 }} />
                  {asset.name} ({formatBytes(asset.size_bytes)})
                </Tag>
              ))}
            </div>

            {activeDetail.source.agents.length ? (
              <div style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-2)" }}>
                <strong>{t("migration.previewAgents")}: </strong>
                {activeDetail.source.agents.map((agent) => agent.name).join(" · ")}
              </div>
            ) : null}

            {activeDetail.source.providers.length ? (
              <div style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-2)" }}>
                <strong>{t("migration.previewProviders")}: </strong>
                {activeDetail.source.providers.map((provider) => provider.name).join(" · ")}
              </div>
            ) : null}

            <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
              {t("migration.previewBackup", { dir: BACKUP_DIR_NAME })}
            </div>
          </div>
        </SectionCard>
      ) : null}

      <ConfirmDialog
        open={confirmSource !== null}
        title={t("migration.confirmTitle")}
        description={
          confirmSource
            ? t("migration.confirmDesc", {
                source: confirmSource.label,
                agents: confirmSource.stats.agents,
                threads: confirmSource.stats.threads,
                messages: confirmSource.stats.thread_messages,
              })
            : undefined
        }
        confirmText={t("migration.confirmButton")}
        danger
        busy={starting}
        onConfirm={() => void handleStart()}
        onCancel={() => setConfirmSource(null)}
      />
    </div>
  );
}
