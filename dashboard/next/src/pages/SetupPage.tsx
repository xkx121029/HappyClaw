import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  ArrowRight,
  ArrowRightLeft,
  Check,
  CheckCircle2,
  Container,
  Cpu,
  Database,
  HardDrive,
  KeyRound,
  RefreshCw,
  Sparkles,
} from "lucide-react";
import { agentsApi } from "@/api/agents";
import { useResizableWidth } from "@/hooks/useResizableWidth";
import {
  modelsApi,
  type FetchedModel,
  type ProviderPreset,
} from "@/api/models";
import {
  octopMigrationApi,
  type OctopJob,
  type OctopScanResult,
} from "@/api/migration";
import {
  Button,
  Field,
  Input,
  Progress,
  Select,
  Spinner,
  Tag,
  toast,
  type Tone,
} from "@/ui";
import { refreshAgents } from "@/stores/agents";
import "./setup.css";

const STEPS = [
  "welcome",
  "migrate",
  "provider",
  "endpoint",
  "model",
  "expert",
  "done",
] as const;
type Step = (typeof STEPS)[number];

const STEP_COPY: Record<Step, { titleKey: string; descKey: string }> = {
  welcome: { titleKey: "setup.title", descKey: "setup.welcomeDesc" },
  migrate: { titleKey: "setup.stepMigrate", descKey: "setup.migrateDesc" },
  provider: { titleKey: "setup.stepProvider", descKey: "setup.providerDesc" },
  endpoint: { titleKey: "setup.stepEndpoint", descKey: "setup.endpointDesc" },
  model: { titleKey: "setup.stepModel", descKey: "setup.modelDesc" },
  expert: { titleKey: "setup.stepExpert", descKey: "setup.expertDesc" },
  done: { titleKey: "setup.stepDone", descKey: "setup.doneDesc" },
};

const MIGRATION_STAGE_KEYS: Record<string, string> = {
  validate: "migration.stageValidate",
  snapshot: "migration.stageSnapshot",
  backup: "migration.stageBackup",
  files: "migration.stageFiles",
  database: "migration.stageDatabase",
  verify: "migration.stageVerify",
};

const MIGRATION_STATUS_TONE: Record<string, Tone> = {
  queued: "neutral",
  running: "info",
  succeeded: "success",
  failed: "danger",
};

type ScanState = "idle" | "scanning" | "done" | "error";

function normalizeModels(raw: FetchedModel[] | string[]): FetchedModel[] {
  return raw.map((item) =>
    typeof item === "string" ? { id: item, name: item } : item,
  );
}

export default function SetupPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const split = useResizableWidth({
    key: "hc.setup.leftWidth",
    initial: 460,
    min: 260,
    max: 780,
  });

  const [step, setStep] = useState<Step>("welcome");
  const [direction, setDirection] = useState<"next" | "prev">("next");
  const [presets, setPresets] = useState<ProviderPreset[]>([]);
  const [presetId, setPresetId] = useState("");

  const [providerName, setProviderName] = useState("");
  const [kind, setKind] = useState("openai");
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");

  const [scanned, setScanned] = useState<FetchedModel[]>([]);
  const [scanState, setScanState] = useState<ScanState>("idle");
  const [scanError, setScanError] = useState("");
  const [selectedModel, setSelectedModel] = useState("");
  const [reasoningEffort, setReasoningEffort] = useState("");

  const [expertName, setExpertName] = useState("");
  const [busy, setBusy] = useState(false);
  const scanSeq = useRef(0);

  const [migrationScan, setMigrationScan] = useState<OctopScanResult | null>(
    null,
  );
  const [migrationScanning, setMigrationScanning] = useState(false);
  const [migrationScanError, setMigrationScanError] = useState("");
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);
  const [migrationJob, setMigrationJob] = useState<OctopJob | null>(null);
  const [migrationStarting, setMigrationStarting] = useState(false);

  const index = STEPS.indexOf(step);
  const stepActionKey = `setup.step${step[0].toUpperCase()}${step.slice(1)}`;

  const goTo = useCallback(
    (target: Step) => {
      setDirection(
        STEPS.indexOf(target) >= STEPS.indexOf(step) ? "next" : "prev",
      );
      setStep(target);
    },
    [step],
  );

  useEffect(() => {
    void modelsApi
      .presets()
      .then(setPresets)
      .catch(() => setPresets([]));
  }, []);

  const scanModels = useCallback(async () => {
    const seq = ++scanSeq.current;
    setScanState("scanning");
    setScanError("");
    try {
      const result = await modelsApi.fetchModels({
        name: providerName.trim() || "draft",
        kind,
        base_url: baseUrl.trim() || null,
        api_key: apiKey,
      });
      if (seq !== scanSeq.current) return;
      if (result.ok === false) {
        setScanState("error");
        setScanError(result.error || "unknown error");
        return;
      }
      const models = normalizeModels(result.models || []);
      setScanned(models);
      setScanState("done");
      setSelectedModel((prev) =>
        prev && models.some((m) => m.id === prev) ? prev : models[0]?.id ?? "",
      );
    } catch (error) {
      if (seq !== scanSeq.current) return;
      setScanState("error");
      setScanError(error instanceof Error ? error.message : "unknown error");
    }
  }, [providerName, kind, baseUrl, apiKey]);

  // Auto-scan once the endpoint and key are both provided.
  useEffect(() => {
    if (step !== "endpoint") return;
    if (!baseUrl.trim() || !apiKey.trim() || kind !== "openai") return;
    const timer = window.setTimeout(() => void scanModels(), 500);
    return () => window.clearTimeout(timer);
  }, [step, baseUrl, apiKey, kind, scanModels]);

  const applyPreset = (id: string) => {
    setPresetId(id);
    const preset = presets.find((row) => row.id === id);
    if (!preset) return;
    setProviderName(preset.name);
    setKind(preset.kind);
    setBaseUrl(preset.base_url ?? "");
  };

  const activeModelMeta = scanned.find((m) => m.id === selectedModel);
  const effortOptions = activeModelMeta?.reasoning_config?.efforts ?? [];

  const scanOctop = useCallback(async () => {
    setMigrationScanning(true);
    setMigrationScanError("");
    try {
      const result = await octopMigrationApi.scan();
      setMigrationScan(result);
      setSelectedSourceId((prev) =>
        prev && result.sources.some((item) => item.id === prev)
          ? prev
          : result.sources[0]?.id ?? null,
      );
    } catch (error) {
      setMigrationScanError(
        error instanceof Error ? error.message : "unknown error",
      );
    } finally {
      setMigrationScanning(false);
    }
  }, []);

  // Scan for Octop data as soon as the migration step becomes active.
  useEffect(() => {
    if (step !== "migrate") return;
    if (migrationScan || migrationScanning || migrationJob) return;
    void scanOctop();
  }, [step, migrationScan, migrationScanning, migrationJob, scanOctop]);

  const activeJobId = migrationJob?.job_id;
  const activeJobStatus = migrationJob?.status;
  useEffect(() => {
    if (
      !activeJobId ||
      (activeJobStatus !== "queued" && activeJobStatus !== "running")
    ) {
      return;
    }
    const timer = window.setInterval(async () => {
      try {
        const next = await octopMigrationApi.job(activeJobId);
        setMigrationJob(next);
        if (next.status === "succeeded") {
          toast.success(t("migration.jobSucceeded"));
          void refreshAgents({ silent: true });
        } else if (next.status === "failed") {
          toast.error(next.error?.message || t("migration.jobFailed"));
        }
      } catch (error) {
        toast.error(
          error instanceof Error ? error.message : t("errors.loadFailed"),
        );
      }
    }, 800);
    return () => window.clearInterval(timer);
  }, [activeJobId, activeJobStatus, t]);

  const migrationSources = migrationScan?.sources ?? [];
  const selectedSource =
    migrationSources.find((item) => item.id === selectedSourceId) ?? null;
  const migrationInFlight =
    migrationJob?.status === "queued" || migrationJob?.status === "running";
  const migrationSucceeded = migrationJob?.status === "succeeded";
  const canStartMigration = Boolean(
    selectedSource &&
      selectedSource.readable &&
      !selectedSource.warnings.includes("postgres_source"),
  );

  const startMigration = async () => {
    if (!selectedSource || !canStartMigration) return;
    setMigrationStarting(true);
    try {
      const created = await octopMigrationApi.start(selectedSource.id);
      setMigrationJob(created);
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : t("errors.saveFailed"),
      );
    } finally {
      setMigrationStarting(false);
    }
  };

  const saveProvider = async () => {
    if (!providerName.trim()) {
      goTo("expert");
      return;
    }
    setBusy(true);
    try {
      const models = selectedModel.trim()
        ? [
            {
              ...(activeModelMeta ?? {}),
              id: selectedModel.trim(),
              ...(reasoningEffort
                ? {
                    reasoning_config: {
                      ...(activeModelMeta?.reasoning_config ?? {}),
                      default_effort: reasoningEffort,
                    },
                  }
                : {}),
            },
          ]
        : [];
      await modelsApi.create({
        name: providerName.trim(),
        kind,
        base_url: baseUrl.trim() || null,
        api_key: apiKey || null,
        models,
      });
      goTo("expert");
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : t("errors.saveFailed"),
      );
    } finally {
      setBusy(false);
    }
  };

  const saveExpert = async () => {
    if (!expertName.trim()) {
      goTo("done");
      return;
    }
    setBusy(true);
    try {
      await agentsApi.create({
        name: expertName.trim(),
        default_model: selectedModel.trim() || null,
      });
      await refreshAgents({ silent: true });
      goTo("done");
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : t("errors.saveFailed"),
      );
    } finally {
      setBusy(false);
    }
  };

  const onNext = () => {
    if (step === "welcome") goTo("migrate");
    else if (step === "migrate") {
      if (migrationSucceeded) {
        void refreshAgents({ silent: true });
        navigate("/home");
      } else {
        goTo("provider");
      }
    } else if (step === "provider") goTo("endpoint");
    else if (step === "endpoint") goTo("model");
    else if (step === "model") void saveProvider();
    else if (step === "expert") void saveExpert();
    else navigate("/home");
  };

  const onBack = () => {
    if (step === "migrate") goTo("welcome");
    else if (step === "provider") goTo("migrate");
  };

  const migratingStep = step === "migrate";
  const migrationCanStart =
    migratingStep && !migrationSucceeded && !migrationInFlight;
  const primaryDisabled = migrationCanStart && !canStartMigration;
  const primaryLoading =
    busy || migrationStarting || (migratingStep && migrationInFlight);
  const primaryLabel = migratingStep
    ? migrationSucceeded
      ? t("setup.finish")
      : migrationInFlight
        ? t("migration.jobRunning")
        : t("migration.oneClick")
    : step === "done"
      ? t("setup.finish")
      : t("setup.next");
  const onPrimary = () => {
    if (migrationCanStart) {
      void startMigration();
      return;
    }
    onNext();
  };

  return (
    <div
      className="hc-setup"
      role="dialog"
      aria-modal="true"
      aria-label={t("setup.title")}
    >
      <div className="hc-setup__card">
        <header className="hc-setup__header">
          <div className="hc-setup__brand">
            <span className="hc-setup__brand-mark" aria-hidden="true">
              H
            </span>
            <span className="hc-setup__brand-name">HappyClaw</span>
          </div>

          <div className="hc-setup__header-side">
            <div className="hc-setup__action">
              <span className="hc-setup__action-text">
                <span className="hc-setup__action-label">
                  {t("setup.subtitle")}
                </span>
                <span className="hc-setup__action-title">
                  {t(stepActionKey)}
                </span>
              </span>
              <div className="hc-setup__dots" aria-hidden="true">
                {STEPS.map((item, itemIndex) => (
                  <span
                    key={item}
                    className="hc-setup__dot"
                    data-state={
                      itemIndex < index
                        ? "done"
                        : itemIndex === index
                        ? "active"
                        : "upcoming"
                    }
                  />
                ))}
              </div>
            </div>
            <div className="hc-setup__rule" aria-hidden="true" />
          </div>
        </header>

        <div
          className="hc-setup__body"
          key={step}
          data-direction={direction}
          style={{ ["--hc-setup-left" as string]: `${split.width}px` }}
        >
          <div
            className="hc-resize hc-setup__resize"
            style={{ left: `calc(${split.width}px + var(--hc-sp-3xl) / 2)` }}
            {...split.handleProps(1)}
            aria-label={t("shell.resize")}
          />
          <div className="hc-setup__desc">
            <h1 className="hc-setup__desc-title">
              {t(STEP_COPY[step].titleKey)}
            </h1>
            <p className="hc-setup__desc-text">{t(STEP_COPY[step].descKey)}</p>
          </div>

          <div className="hc-setup__config">
            {step === "welcome" ? (
              <div className="hc-setup__hero">
                <Sparkles size={44} strokeWidth={1.5} />
              </div>
            ) : step === "migrate" ? (
              <div className="hc-setup__migrate">
                {migrationInFlight ||
                migrationJob?.status === "failed" ||
                migrationSucceeded ? (
                  <div className="hc-setup__migrate-progress">
                    <div className="hc-setup__migrate-status">
                      <span className="hc-setup__migrate-source">
                        <ArrowRightLeft size={16} />
                        {migrationJob?.source_label}
                      </span>
                      <Tag
                        tone={
                          MIGRATION_STATUS_TONE[migrationJob?.status ?? ""] ??
                          "neutral"
                        }
                      >
                        {t(
                          `migration.job${(migrationJob?.status ?? "queued")
                            .charAt(0)
                            .toUpperCase()}${(migrationJob?.status ?? "queued").slice(1)}`,
                        )}
                      </Tag>
                    </div>
                    <Progress value={migrationJob?.progress ?? 0} />
                    <div className="hc-setup__migrate-stage">
                      <span>
                        {MIGRATION_STAGE_KEYS[migrationJob?.stage ?? ""]
                          ? t(MIGRATION_STAGE_KEYS[migrationJob?.stage ?? ""])
                          : migrationJob?.stage}
                        {migrationJob?.message
                          ? ` · ${migrationJob.message}`
                          : ""}
                      </span>
                      <span className="hc-setup__migrate-percent">
                        {Math.round(migrationJob?.progress ?? 0)}%
                      </span>
                    </div>
                    {migrationJob?.error ? (
                      <div className="hc-setup__migrate-error">
                        <strong>{t("migration.errorLabel")}: </strong>
                        {migrationJob.error.message}
                      </div>
                    ) : null}
                    {migrationJob?.result ? (
                      <div className="hc-setup__migrate-result">
                        <div>
                          {t("migration.resultSummary", {
                            agents: migrationJob.result.stats.agents ?? 0,
                            threads: migrationJob.result.stats.threads ?? 0,
                            messages:
                              migrationJob.result.stats.thread_messages ?? 0,
                          })}
                        </div>
                        <div className="hc-setup__migrate-path">
                          {t("migration.resultBackup", {
                            path: migrationJob.result.backup_dir,
                          })}
                        </div>
                      </div>
                    ) : null}
                  </div>
                ) : migrationScanning ? (
                  <div className="hc-setup__scan-status">
                    <Spinner /> {t("setup.migrateScanning")}
                  </div>
                ) : migrationScanError ? (
                  <div className="hc-setup__scan-status" data-tone="error">
                    {t("setup.scanError", { message: migrationScanError })}
                  </div>
                ) : migrationSources.length === 0 ? (
                  <div className="hc-setup__migrate-empty">
                    <Database size={26} />
                    <strong>{t("setup.migrateEmpty")}</strong>
                    <span>{t("setup.migrateEmptyHint")}</span>
                  </div>
                ) : (
                  <>
                    <div className="hc-setup__migrate-head">
                      {t("setup.migrateFound", {
                        count: migrationSources.length,
                      })}
                    </div>
                    <div className="hc-setup__migrate-list">
                      {migrationSources.map((source) => {
                        const picked = source.id === selectedSourceId;
                        const blocked =
                          !source.readable ||
                          source.warnings.includes("postgres_source");
                        return (
                          <button
                            type="button"
                            key={source.id}
                            className="hc-setup__migrate-source-card"
                            data-selected={picked}
                            disabled={blocked}
                            onClick={() => setSelectedSourceId(source.id)}
                          >
                            <span className="hc-setup__migrate-source-row">
                              {source.kind === "docker" ? (
                                <Container size={15} />
                              ) : (
                                <HardDrive size={15} />
                              )}
                              <strong>{source.label}</strong>
                              <Tag tone="brand" outline>
                                {source.kind === "docker"
                                  ? t("migration.kindDocker")
                                  : t("migration.kindLocal")}
                              </Tag>
                              {picked ? <CheckCircle2 size={15} /> : null}
                            </span>
                            <span className="hc-setup__migrate-source-path">
                              {source.kind === "docker" && source.container
                                ? `${source.container.name} · ${source.data_dir}`
                                : source.home || source.data_dir}
                            </span>
                            <span className="hc-setup__migrate-source-stats">
                              <Tag tone="neutral">
                                {t("migration.statAgents", {
                                  count: source.stats.agents,
                                })}
                              </Tag>
                              <Tag tone="neutral">
                                {t("migration.statThreads", {
                                  count: source.stats.threads,
                                })}
                              </Tag>
                              <Tag tone="neutral">
                                {t("migration.statMessages", {
                                  count: source.stats.thread_messages,
                                })}
                              </Tag>
                              <Tag tone="neutral">
                                {t("migration.statProviders", {
                                  count: source.stats.providers,
                                })}
                              </Tag>
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </>
                )}
                {!migrationInFlight && !migrationSucceeded ? (
                  <div className="hc-setup__migrate-actions">
                    <Button
                      variant="ghost"
                      size="sm"
                      loading={migrationScanning}
                      onClick={() => void scanOctop()}
                    >
                      <RefreshCw size={13} /> {t("migration.rescan")}
                    </Button>
                  </div>
                ) : null}
              </div>
            ) : step === "provider" ? (
              <div className="hc-stack">
                <Field label={t("setup.preset")} htmlFor="setup-preset">
                  <Select
                    id="setup-preset"
                    value={presetId}
                    placeholder={t("setup.custom")}
                    onChange={(event) => applyPreset(event.target.value)}
                    options={presets.map((preset) => ({
                      value: preset.id,
                      label: preset.name,
                    }))}
                  />
                </Field>
                <Field label={t("setup.protocol")} htmlFor="setup-kind">
                  <Select
                    id="setup-kind"
                    value={kind}
                    onChange={(event) => setKind(event.target.value)}
                    options={[
                      { value: "openai", label: "OpenAI" },
                      { value: "anthropic", label: "Anthropic" },
                    ]}
                  />
                </Field>
                <Field label={t("setup.providerName")} htmlFor="setup-name">
                  <Input
                    id="setup-name"
                    value={providerName}
                    onChange={(event) => setProviderName(event.target.value)}
                    placeholder="OpenAI"
                  />
                </Field>
              </div>
            ) : step === "endpoint" ? (
              <div className="hc-stack">
                <Field label={t("models.baseUrl")} htmlFor="setup-base">
                  <Input
                    id="setup-base"
                    value={baseUrl}
                    onChange={(event) => setBaseUrl(event.target.value)}
                    placeholder="https://api.openai.com/v1"
                  />
                </Field>
                <Field label={t("models.apiKey")} htmlFor="setup-key">
                  <Input
                    id="setup-key"
                    type="password"
                    value={apiKey}
                    onChange={(event) => setApiKey(event.target.value)}
                    placeholder="sk-…"
                  />
                </Field>
                <div className="hc-setup__scan">
                  {scanState === "scanning" ? (
                    <span className="hc-setup__scan-status">
                      <Spinner /> {t("setup.scanning")}
                    </span>
                  ) : scanState === "done" ? (
                    <span className="hc-setup__scan-status" data-tone="success">
                      <Check size={14} />
                      {t("setup.scanDone", { count: scanned.length })}
                    </span>
                  ) : scanState === "error" ? (
                    <span className="hc-setup__scan-status" data-tone="error">
                      {t("setup.scanError", { message: scanError })}
                    </span>
                  ) : (
                    <span className="hc-setup__scan-hint">
                      <KeyRound size={14} /> {t("setup.endpointDesc")}
                    </span>
                  )}
                  {baseUrl.trim() && apiKey.trim() ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      loading={scanState === "scanning"}
                      onClick={() => void scanModels()}
                    >
                      <RefreshCw size={13} /> {t("setup.rescan")}
                    </Button>
                  ) : null}
                </div>
              </div>
            ) : step === "model" ? (
              <div className="hc-stack">
                {scanned.length > 0 ? (
                  <div className="hc-setup__models">
                    <div className="hc-setup__models-label">
                      <Cpu size={14} /> {t("setup.modelsFound")} (
                      {scanned.length})
                    </div>
                    <div className="hc-setup__model-list">
                      {scanned.map((item) => (
                        <button
                          type="button"
                          key={item.id}
                          className="hc-setup__model"
                          data-selected={selectedModel === item.id}
                          onClick={() => {
                            setSelectedModel(item.id);
                            setReasoningEffort(
                              item.reasoning_config?.default_effort ?? "",
                            );
                          }}
                        >
                          <span className="hc-setup__model-id">{item.id}</span>
                          <span className="hc-setup__model-meta">
                            {item.context_window
                              ? `${t("setup.contextWindow")} ${Math.round(
                                  item.context_window / 1024,
                                )}K`
                              : null}
                            {item.max_output_tokens
                              ? `${t("setup.maxOutput")} ${Math.round(
                                  item.max_output_tokens / 1024,
                                )}K`
                              : null}
                            {item.reasoning ? t("setup.reasoning") : null}
                          </span>
                        </button>
                      ))}
                    </div>
                  </div>
                ) : (
                  <p className="hc-setup__scan-empty">
                    {scanState === "error"
                      ? t("setup.scanError", { message: scanError })
                      : t("setup.scanEmpty")}
                  </p>
                )}
                <Field label={t("setup.manualModel")} htmlFor="setup-model">
                  <Input
                    id="setup-model"
                    value={selectedModel}
                    onChange={(event) => setSelectedModel(event.target.value)}
                    placeholder="gpt-4o-mini"
                  />
                </Field>
                {effortOptions.length > 0 ? (
                  <Field
                    label={t("setup.reasoningEffort")}
                    htmlFor="setup-effort"
                  >
                    <Select
                      id="setup-effort"
                      value={reasoningEffort}
                      placeholder={t("setup.reasoningEffort")}
                      onChange={(event) =>
                        setReasoningEffort(event.target.value)
                      }
                      options={effortOptions.map((effort) => ({
                        value: effort,
                        label: effort,
                      }))}
                    />
                  </Field>
                ) : null}
              </div>
            ) : step === "expert" ? (
              <div className="hc-stack">
                <Field label={t("experts.name")} htmlFor="setup-expert">
                  <Input
                    id="setup-expert"
                    value={expertName}
                    onChange={(event) => setExpertName(event.target.value)}
                    placeholder={t("experts.namePlaceholder")}
                  />
                </Field>
                <Field label={t("experts.model")} htmlFor="setup-expert-model">
                  <Select
                    id="setup-expert-model"
                    value={selectedModel}
                    placeholder={t("models.activeModel")}
                    onChange={(event) => setSelectedModel(event.target.value)}
                    options={
                      selectedModel &&
                      !scanned.some((m) => m.id === selectedModel)
                        ? [
                            { value: selectedModel, label: selectedModel },
                            ...scanned.map((item) => ({
                              value: item.id,
                              label: item.name || item.id,
                            })),
                          ]
                        : scanned.map((item) => ({
                            value: item.id,
                            label: item.name || item.id,
                          }))
                    }
                  />
                </Field>
              </div>
            ) : (
              <div className="hc-setup__done">
                <div className="hc-setup__hero hc-setup__hero--done">
                  <Check size={40} strokeWidth={2} />
                </div>
                {providerName.trim() ||
                selectedModel.trim() ||
                expertName.trim() ? (
                  <div className="hc-setup__done-list">
                    {providerName.trim() ? (
                      <div className="hc-setup__done-row">
                        <span className="hc-setup__done-label">
                          {t("setup.doneProvider")}
                        </span>
                        <span className="hc-setup__done-value">
                          {providerName.trim()}
                        </span>
                      </div>
                    ) : null}
                    {selectedModel.trim() ? (
                      <div className="hc-setup__done-row">
                        <span className="hc-setup__done-label">
                          {t("setup.doneModel")}
                        </span>
                        <span className="hc-setup__done-value">
                          {selectedModel.trim()}
                        </span>
                      </div>
                    ) : null}
                    {expertName.trim() ? (
                      <div className="hc-setup__done-row">
                        <span className="hc-setup__done-label">
                          {t("setup.doneExpert")}
                        </span>
                        <span className="hc-setup__done-value">
                          {expertName.trim()}
                        </span>
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>
            )}
          </div>
        </div>

        <footer className="hc-setup__footer">
          <div className="hc-setup__footer-start">
            {step === "migrate" || step === "provider" ? (
              <Button variant="ghost" onClick={onBack}>
                <ArrowLeft size={15} /> {t("setup.back")}
              </Button>
            ) : null}
            {step === "migrate" && !migrationSucceeded && !migrationInFlight ? (
              <Button variant="ghost" onClick={() => goTo("provider")}>
                {t("setup.skip")}
              </Button>
            ) : null}
          </div>
          <Button
            variant="primary"
            loading={primaryLoading}
            disabled={
              primaryDisabled || (migratingStep && migrationInFlight)
            }
            onClick={onPrimary}
          >
            {primaryLabel}
            {step !== "done" && !(migratingStep && migrationSucceeded) ? (
              <ArrowRight size={15} />
            ) : null}
          </Button>
        </footer>
      </div>
    </div>
  );
}
