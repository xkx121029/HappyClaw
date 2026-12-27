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
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { agentsApi } from "@/api/agents";
import {
  modelsApi,
  type FetchedModel,
  type ProviderPreset,
} from "@/api/models";
import {
  happyclawMigrationApi,
  type HappyClawJob,
  type HappyClawScanResult,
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

const cap = (value: string) => `${value[0].toUpperCase()}${value.slice(1)}`;
const stepTitleKey = (step: Step) => `setup.step${cap(step)}`;
const stepHintKey = (step: Step) => `setup.hint${cap(step)}`;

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

  const [migrationScan, setMigrationScan] = useState<HappyClawScanResult | null>(
    null,
  );
  const [migrationScanning, setMigrationScanning] = useState(false);
  const [migrationScanError, setMigrationScanError] = useState("");
  const [selectedSourceId, setSelectedSourceId] = useState<string | null>(null);
  const [migrationJob, setMigrationJob] = useState<HappyClawJob | null>(null);
  const [migrationStarting, setMigrationStarting] = useState(false);

  const index = STEPS.indexOf(step);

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

  const scanHappyClaw = useCallback(async () => {
    setMigrationScanning(true);
    setMigrationScanError("");
    try {
      const result = await happyclawMigrationApi.scan();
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

  // Scan for HappyClaw data as soon as the migration step becomes active.
  useEffect(() => {
    if (step !== "migrate") return;
    if (migrationScan || migrationScanning || migrationJob) return;
    void scanHappyClaw();
  }, [step, migrationScan, migrationScanning, migrationJob, scanHappyClaw]);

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
        const next = await happyclawMigrationApi.job(activeJobId);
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
      const created = await happyclawMigrationApi.start(selectedSource.id);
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

  const stepsMeta = STEPS.map((item, itemIndex) => ({
    item,
    state:
      itemIndex < index
        ? ("done" as const)
        : itemIndex === index
          ? ("active" as const)
          : ("upcoming" as const),
  }));

  const features = [
    {
      icon: <HardDrive size={17} strokeWidth={1.75} />,
      titleKey: "setup.featureLocalTitle",
      descKey: "setup.featureLocalDesc",
    },
    {
      icon: <Cpu size={17} strokeWidth={1.75} />,
      titleKey: "setup.featureScanTitle",
      descKey: "setup.featureScanDesc",
    },
    {
      icon: <Sparkles size={17} strokeWidth={1.75} />,
      titleKey: "setup.featureExpertTitle",
      descKey: "setup.featureExpertDesc",
    },
  ];

  const doneRows = [
    { labelKey: "setup.doneProvider", value: providerName.trim() },
    { labelKey: "setup.doneModel", value: selectedModel.trim() },
    { labelKey: "setup.doneExpert", value: expertName.trim() },
  ].filter((row) => row.value);

  return (
    <div
      className="hc-setup"
      role="dialog"
      aria-modal="true"
      aria-label={t("setup.title")}
    >
      <div className="hc-setup__window">
        <aside className="hc-setup__side">
          <div className="hc-setup__brand">
            <img
              src="/logo_mark.svg"
              alt=""
              className="hc-setup__brand-mark"
              aria-hidden="true"
            />
            <span className="hc-setup__brand-text">
              <span className="hc-setup__brand-name">HappyClaw</span>
              <span className="hc-setup__brand-tag">{t("setup.subtitle")}</span>
            </span>
          </div>

          <ol className="hc-setup__steps">
            {stepsMeta.map(({ item, state }, itemIndex) => (
              <li key={item} className="hc-setup__step" data-state={state}>
                <span className="hc-setup__step-marker" aria-hidden="true">
                  {state === "done" ? (
                    <Check size={13} strokeWidth={2.6} />
                  ) : (
                    itemIndex + 1
                  )}
                </span>
                <span className="hc-setup__step-text">
                  <span className="hc-setup__step-title">
                    {t(stepTitleKey(item))}
                  </span>
                  <span className="hc-setup__step-hint">
                    {t(stepHintKey(item))}
                  </span>
                </span>
              </li>
            ))}
          </ol>

          <div className="hc-setup__side-note">
            <ShieldCheck size={15} strokeWidth={1.75} aria-hidden="true" />
            <span>{t("setup.featureLocalTitle")}</span>
          </div>
        </aside>

        <section className="hc-setup__main">
          <header className="hc-setup__head">
            <div className="hc-setup__meta">
              <span className="hc-setup__count">
                {t("setup.stepCount", {
                  current: index + 1,
                  total: STEPS.length,
                })}
              </span>
              <div className="hc-setup__progress" aria-hidden="true">
                {stepsMeta.map(({ item, state }) => (
                  <span
                    key={item}
                    className="hc-setup__progress-seg"
                    data-state={state}
                  />
                ))}
              </div>
            </div>
            <h1 className="hc-setup__title">
              {t(STEP_COPY[step].titleKey)}
            </h1>
            <p className="hc-setup__desc">{t(STEP_COPY[step].descKey)}</p>
          </header>

          <div
            className="hc-setup__stage"
            key={step}
            data-direction={direction}
          >
            {step === "welcome" ? (
              <div className="hc-setup__welcome">
                <div className="hc-setup__hero">
                  <span className="hc-setup__hero-icon" aria-hidden="true">
                    <Sparkles size={20} strokeWidth={1.8} />
                  </span>
                  <span className="hc-setup__hero-text">
                    <strong>{t("setup.welcomeCardTitle")}</strong>
                    <span>{t("setup.welcomeCardDesc")}</span>
                  </span>
                </div>
                <div className="hc-setup__features">
                  {features.map((feature) => (
                    <div className="hc-setup__feature" key={feature.titleKey}>
                      <span
                        className="hc-setup__feature-icon"
                        aria-hidden="true"
                      >
                        {feature.icon}
                      </span>
                      <span className="hc-setup__feature-title">
                        {t(feature.titleKey)}
                      </span>
                      <span className="hc-setup__feature-desc">
                        {t(feature.descKey)}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            ) : step === "migrate" ? (
              <div className="hc-setup__panel hc-setup__migrate">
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
                          `migration.job${cap(migrationJob?.status ?? "queued")}`,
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
                    <Database size={26} strokeWidth={1.5} />
                    <strong>{t("setup.migrateEmpty")}</strong>
                    <span>{t("setup.migrateEmptyHint")}</span>
                  </div>
                ) : (
                  <>
                    <div className="hc-setup__panel-head">
                      <span className="hc-setup__panel-title">
                        {t("setup.migrateFound", {
                          count: migrationSources.length,
                        })}
                      </span>
                      <Button
                        variant="ghost"
                        size="sm"
                        loading={migrationScanning}
                        onClick={() => void scanHappyClaw()}
                      >
                        <RefreshCw size={13} /> {t("migration.rescan")}
                      </Button>
                    </div>
                    <div className="hc-setup__source-list">
                      {migrationSources.map((source) => {
                        const picked = source.id === selectedSourceId;
                        const blocked =
                          !source.readable ||
                          source.warnings.includes("postgres_source");
                        return (
                          <button
                            type="button"
                            key={source.id}
                            className="hc-setup__source"
                            data-selected={picked}
                            disabled={blocked}
                            onClick={() => setSelectedSourceId(source.id)}
                          >
                            <span className="hc-setup__source-icon">
                              {source.kind === "docker" ? (
                                <Container size={16} />
                              ) : (
                                <HardDrive size={16} />
                              )}
                            </span>
                            <span className="hc-setup__source-body">
                              <span className="hc-setup__source-head">
                                <strong>{source.label}</strong>
                                <Tag tone="brand" outline>
                                  {source.kind === "docker"
                                    ? t("migration.kindDocker")
                                    : t("migration.kindLocal")}
                                </Tag>
                                {picked ? (
                                  <CheckCircle2
                                    size={15}
                                    className="hc-setup__source-check"
                                  />
                                ) : null}
                              </span>
                              <span className="hc-setup__source-path">
                                {source.kind === "docker" && source.container
                                  ? `${source.container.name} · ${source.data_dir}`
                                  : source.home || source.data_dir}
                              </span>
                              <span className="hc-setup__source-stats">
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
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </>
                )}
              </div>
            ) : step === "provider" ? (
              <div className="hc-setup__panel hc-setup__form">
                <div className="hc-setup__grid2">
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
                </div>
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
              <div className="hc-setup__panel hc-setup__form">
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
              <div className="hc-setup__form">
                {scanned.length > 0 ? (
                  <div className="hc-setup__models">
                    <div className="hc-setup__label-row">
                      <span className="hc-setup__label">
                        <Cpu size={14} /> {t("setup.modelsFound")}
                      </span>
                      <span className="hc-setup__count-chip">
                        {scanned.length}
                      </span>
                    </div>
                    <div className="hc-setup__model-grid">
                      {scanned.map((item) => {
                        const selected = selectedModel === item.id;
                        return (
                          <button
                            type="button"
                            key={item.id}
                            className="hc-setup__model"
                            data-selected={selected}
                            onClick={() => {
                              setSelectedModel(item.id);
                              setReasoningEffort(
                                item.reasoning_config?.default_effort ?? "",
                              );
                            }}
                          >
                            <span className="hc-setup__model-top">
                              <span className="hc-setup__model-id">
                                {item.id}
                              </span>
                              {selected ? (
                                <CheckCircle2
                                  size={15}
                                  className="hc-setup__model-check"
                                />
                              ) : null}
                            </span>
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
                        );
                      })}
                    </div>
                  </div>
                ) : (
                  <p className="hc-setup__empty-note">
                    {scanState === "error"
                      ? t("setup.scanError", { message: scanError })
                      : t("setup.scanEmpty")}
                  </p>
                )}
                <div className="hc-setup__panel hc-setup__form">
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
              </div>
            ) : step === "expert" ? (
              <div className="hc-setup__panel hc-setup__form">
                <div className="hc-setup__grid2">
                  <Field label={t("experts.name")} htmlFor="setup-expert">
                    <Input
                      id="setup-expert"
                      value={expertName}
                      onChange={(event) => setExpertName(event.target.value)}
                      placeholder={t("experts.namePlaceholder")}
                    />
                  </Field>
                  <Field
                    label={t("experts.model")}
                    htmlFor="setup-expert-model"
                  >
                    <Select
                      id="setup-expert-model"
                      value={selectedModel}
                      placeholder={t("models.activeModel")}
                      onChange={(event) =>
                        setSelectedModel(event.target.value)
                      }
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
              </div>
            ) : (
              <div className="hc-setup__done">
                <div className="hc-setup__done-mark" aria-hidden="true">
                  <Check size={34} strokeWidth={2.2} />
                </div>
                {doneRows.length > 0 ? (
                  <div className="hc-setup__done-list">
                    {doneRows.map((row) => (
                      <div className="hc-setup__done-row" key={row.labelKey}>
                        <span className="hc-setup__done-label">
                          {t(row.labelKey)}
                        </span>
                        <span className="hc-setup__done-value">
                          {row.value}
                        </span>
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            )}
          </div>

          <footer className="hc-setup__nav">
            <div className="hc-setup__nav-start">
              {step === "migrate" || step === "provider" ? (
                <Button variant="ghost" onClick={onBack}>
                  <ArrowLeft size={15} /> {t("setup.back")}
                </Button>
              ) : null}
              {step === "migrate" &&
              !migrationSucceeded &&
              !migrationInFlight ? (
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
        </section>
      </div>
    </div>
  );
}
