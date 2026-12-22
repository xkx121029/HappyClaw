import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import { Activity, Brain, Download, Lock, RefreshCw, Sparkles, Trash2, Variable } from "lucide-react";
import {
  cognitionApi,
  evolutionApi,
  observabilityApi,
  tlsApi,
  type CognitionStatus,
  type EvolutionProposal,
  type EvolutionStatus,
  type LangfuseConfig,
  type TlsStatus,
} from "@/api/advanced";
import { systemApi, type EnvVar, type UpdateStatus } from "@/api/system";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  Empty,
  Field,
  IconButton,
  Input,
  Skeleton,
  Switch,
  Table,
  Tabs,
  Tag,
  toast,
} from "@/ui";
import { formatDateTime, formatRelative } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

type TabKey = "env-vars" | "updates" | "https" | "observability" | "evolution" | "cognition";

const TABS: TabKey[] = [
  "env-vars",
  "updates",
  "https",
  "observability",
  "evolution",
  "cognition",
];

export default function AdvancedPage() {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  const [searchParams, setSearchParams] = useSearchParams();
  const rawTab = searchParams.get("tab");
  const tab: TabKey = TABS.includes(rawTab as TabKey) ? (rawTab as TabKey) : "env-vars";

  const [envs, setEnvs] = useState<EnvVar[]>([]);
  const [envKey, setEnvKey] = useState("");
  const [envValue, setEnvValue] = useState("");
  const [update, setUpdate] = useState<UpdateStatus | null>(null);
  const [tls, setTls] = useState<TlsStatus | null>(null);
  const [domain, setDomain] = useState("");
  const [langfuse, setLangfuse] = useState<LangfuseConfig | null>(null);
  const [evolution, setEvolution] = useState<EvolutionStatus | null>(null);
  const [proposals, setProposals] = useState<EvolutionProposal[]>([]);
  const [cognition, setCognition] = useState<CognitionStatus | null>(null);
  const [knowledge, setKnowledge] = useState<Array<Record<string, unknown>>>([]);
  const [loading, setLoading] = useState(false);

  const load = useCallback(async (key: TabKey) => {
    setLoading(true);
    try {
      if (key === "env-vars") setEnvs(await systemApi.envs().catch(() => []));
      if (key === "updates") setUpdate(await systemApi.updateStatus().catch(() => null));
      if (key === "https") setTls(await tlsApi.status().catch(() => null));
      if (key === "observability") setLangfuse(await observabilityApi.get().catch(() => null));
      if (key === "evolution") {
        const [status, list] = await Promise.all([
          evolutionApi.status().catch(() => null),
          evolutionApi.proposals().catch(() => []),
        ]);
        setEvolution(status);
        setProposals(list);
      }
      if (key === "cognition") {
        const [status, items] = await Promise.all([
          cognitionApi.status().catch(() => null),
          cognitionApi.knowledge().catch(() => []),
        ]);
        setCognition(status);
        setKnowledge(items);
      }
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load(tab);
  }, [tab, load]);

  const selectTab = (next: string) => {
    const params = new URLSearchParams(searchParams);
    params.set("tab", next);
    setSearchParams(params, { replace: true });
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("admin.advanced")}
        description={t("admin.advancedDesc")}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            onClick={() => void load(tab)}
          >
            {t("common.refresh")}
          </Button>
        }
      />

      <Tabs
        ariaLabel={t("admin.advanced")}
        value={tab}
        onChange={selectTab}
        items={[
          { key: "env-vars", label: t("admin.envVars"), icon: <Variable size={14} /> },
          { key: "updates", label: t("admin.update"), icon: <Download size={14} /> },
          { key: "https", label: t("admin.https"), icon: <Lock size={14} /> },
          { key: "observability", label: t("admin.observability"), icon: <Activity size={14} /> },
          { key: "evolution", label: t("admin.evolution"), icon: <Sparkles size={14} /> },
          { key: "cognition", label: t("admin.cognition"), icon: <Brain size={14} /> },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {tab === "env-vars" ? (
          <SectionCard title={t("admin.envVars")} description={t("admin.envVarsDesc")} padded={false}>
            <div style={{ padding: 16 }}>
              <div className="hc-row" style={{ marginBottom: 12 }}>
                <Input
                  size="sm"
                  value={envKey}
                  placeholder={t("admin.envKey")}
                  aria-label={t("admin.envKey")}
                  onChange={(event) => setEnvKey(event.target.value)}
                />
                <Input
                  size="sm"
                  value={envValue}
                  placeholder={t("admin.envValue")}
                  aria-label={t("admin.envValue")}
                  onChange={(event) => setEnvValue(event.target.value)}
                />
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => {
                    if (!envKey.trim()) return;
                    void systemApi
                      .putEnv(envKey.trim(), envValue)
                      .then(() => {
                        setEnvKey("");
                        setEnvValue("");
                        return load("env-vars");
                      })
                      .catch((error: unknown) =>
                        toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                      );
                  }}
                >
                  {t("common.add")}
                </Button>
              </div>
              {loading ? (
                <Skeleton height={80} />
              ) : envs.length === 0 ? (
                <Empty title={t("common.empty")} />
              ) : (
                <div className="hc-list">
                  {envs.map((env) => (
                    <div className="hc-list-row" key={env.key}>
                      <span className="hc-mono hc-grow" style={{ fontSize: "var(--hc-fs-xs)" }}>
                        {env.key}
                      </span>
                      <span
                        className="hc-mono"
                        style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}
                      >
                        {env.masked ? "••••••" : env.value}
                      </span>
                      <IconButton
                        label={t("common.delete")}
                        size="sm"
                        icon={<Trash2 size={13} />}
                        onClick={() => {
                          void systemApi
                            .deleteEnv(env.key)
                            .then(() => load("env-vars"))
                            .catch((error: unknown) =>
                              toast.error(
                                error instanceof Error ? error.message : t("errors.saveFailed"),
                              ),
                            );
                        }}
                      />
                    </div>
                  ))}
                </div>
              )}
            </div>
          </SectionCard>
        ) : tab === "updates" ? (
          <SectionCard title={t("admin.update")} description={t("admin.updateDesc")}>
            {loading && !update ? (
              <Skeleton height={120} />
            ) : (
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span className="hc-muted">{t("admin.currentVersion")}</span>
                  <span>{update?.current_version ?? "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("admin.latestVersion")}</span>
                  <span>{update?.latest_version ?? "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.status")}</span>
                  {update?.update_available ? (
                    <Tag tone="warning">{t("admin.updateAvailable")}</Tag>
                  ) : (
                    <Tag tone="success">{t("admin.upToDate")}</Tag>
                  )}
                </div>
                <div className="hc-row" style={{ flexWrap: "wrap" }}>
                  <Button
                    size="sm"
                    variant="secondary"
                    icon={<RefreshCw size={13} />}
                    onClick={() => {
                      void systemApi
                        .checkUpdate()
                        .then(setUpdate)
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.loadFailed")),
                        );
                    }}
                  >
                    {t("admin.checkUpdate")}
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    icon={<Download size={13} />}
                    disabled={!update?.update_available}
                    onClick={() => {
                      void systemApi
                        .upgrade()
                        .then(() => toast.success(t("common.success")))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.upgrade")}
                  </Button>
                  <Button
                    size="sm"
                    variant="danger-ghost"
                    onClick={() => {
                      void systemApi
                        .restart()
                        .then(() => toast.info(t("admin.restart")))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.restart")}
                  </Button>
                </div>
              </div>
            )}
          </SectionCard>
        ) : tab === "https" ? (
          <SectionCard title={t("admin.https")} description={t("admin.httpsDesc")}>
            {loading && !tls ? (
              <Skeleton height={120} />
            ) : (
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.status")}</span>
                  <Tag tone={tls?.enabled ? "success" : "neutral"}>
                    {tls?.enabled ? t("common.enabled") : t("common.disabled")}
                  </Tag>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("admin.domain")}</span>
                  <span>{tls?.domain ?? "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("admin.expiresAt")}</span>
                  <span>{tls?.expires_at ? formatDateTime(tls.expires_at, timeZone) : "—"}</span>
                </div>
                <Field label={t("admin.domain")} htmlFor="tls-domain">
                  <Input
                    id="tls-domain"
                    value={domain}
                    placeholder="example.com"
                    onChange={(event) => setDomain(event.target.value)}
                  />
                </Field>
                <div className="hc-row">
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      void tlsApi
                        .preflight()
                        .then((result) =>
                          result.ok
                            ? toast.success(t("common.success"))
                            : toast.error(t("admin.preflightFailed")),
                        )
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.loadFailed")),
                        );
                    }}
                  >
                    {t("admin.preflight")}
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={!domain.trim()}
                    onClick={() => {
                      void tlsApi
                        .issue({ domain: domain.trim() })
                        .then(() => toast.success(t("common.success")))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.issueCert")}
                  </Button>
                </div>
              </div>
            )}
          </SectionCard>
        ) : tab === "observability" ? (
          <SectionCard title={t("admin.observability")} description={t("admin.observabilityDesc")}>
            {loading && !langfuse ? (
              <Skeleton height={160} />
            ) : (
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span>{t("common.enabled")}</span>
                  <Switch
                    label={t("common.enabled")}
                    checked={Boolean(langfuse?.enabled)}
                    onChange={(checked) => {
                      const next = { ...(langfuse ?? {}), enabled: checked };
                      setLangfuse(next);
                      void observabilityApi.put(next).catch((error: unknown) =>
                        toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                      );
                    }}
                  />
                </div>
                <Field label={t("admin.langfuseHost")} htmlFor="langfuse-host">
                  <Input
                    id="langfuse-host"
                    value={langfuse?.host ?? ""}
                    placeholder="https://cloud.langfuse.com"
                    onChange={(event) =>
                      setLangfuse((prev) => ({ ...(prev ?? {}), host: event.target.value }))
                    }
                  />
                </Field>
                <Field label={t("admin.publicKey")} htmlFor="langfuse-public">
                  <Input
                    id="langfuse-public"
                    value={langfuse?.public_key ?? ""}
                    onChange={(event) =>
                      setLangfuse((prev) => ({ ...(prev ?? {}), public_key: event.target.value }))
                    }
                  />
                </Field>
                <Field label={t("admin.secretKey")} htmlFor="langfuse-secret">
                  <Input
                    id="langfuse-secret"
                    type="password"
                    value={langfuse?.secret_key ?? ""}
                    onChange={(event) =>
                      setLangfuse((prev) => ({ ...(prev ?? {}), secret_key: event.target.value }))
                    }
                  />
                </Field>
                <div className="hc-row">
                  <Button
                    size="sm"
                    variant="primary"
                    onClick={() => {
                      void observabilityApi
                        .put(langfuse ?? {})
                        .then(() => toast.success(t("common.saved")))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("common.save")}
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      void observabilityApi
                        .test()
                        .then((result) =>
                          result.ok
                            ? toast.success(t("models.testOk"))
                            : toast.error(result.message || t("models.testFail")),
                        )
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("models.testFail")),
                        );
                    }}
                  >
                    {t("admin.testConnection")}
                  </Button>
                </div>
              </div>
            )}
          </SectionCard>
        ) : tab === "evolution" ? (
          <div className="hc-stack">
            <SectionCard title={t("admin.evolution")} description={t("admin.evolutionDesc")}>
              {loading && !evolution ? (
                <Skeleton height={100} />
              ) : (
                <div className="hc-stack">
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("common.status")}</span>
                    <Tag tone={evolution?.enabled ? "success" : "neutral"}>
                      {evolution?.enabled ? t("common.enabled") : t("common.disabled")}
                    </Tag>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("tasks.lastRun")}</span>
                    <span>{formatRelative(evolution?.last_run_at)}</span>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("admin.proposals")}</span>
                    <span>{evolution?.proposals ?? proposals.length}</span>
                  </div>
                  <Button
                    size="sm"
                    variant="secondary"
                    icon={<Sparkles size={12} />}
                    onClick={() => {
                      void evolutionApi
                        .runOnce()
                        .then(() => load("evolution"))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.runOnce")}
                  </Button>
                </div>
              )}
            </SectionCard>

            <SectionCard title={t("admin.proposals")} padded={false}>
              {proposals.length === 0 ? (
                <Empty title={t("common.empty")} />
              ) : (
                <Table
                  columns={[
                    { key: "title", header: t("common.name"), render: (row) => row.title ?? row.proposal_id },
                    { key: "target", header: t("admin.target"), render: (row) => row.target ?? "—" },
                    {
                      key: "status",
                      header: t("common.status"),
                      render: (row) => <Tag tone="info">{row.status ?? "—"}</Tag>,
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
                            onClick={() => {
                              void evolutionApi
                                .apply(row.proposal_id ?? "")
                                .then(() => load("evolution"))
                                .catch((error: unknown) =>
                                  toast.error(
                                    error instanceof Error ? error.message : t("errors.saveFailed"),
                                  ),
                                );
                            }}
                          >
                            {t("admin.apply")}
                          </Button>
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => {
                              void evolutionApi
                                .reject(row.proposal_id ?? "")
                                .then(() => load("evolution"))
                                .catch((error: unknown) =>
                                  toast.error(
                                    error instanceof Error ? error.message : t("errors.saveFailed"),
                                  ),
                                );
                            }}
                          >
                            {t("admin.reject")}
                          </Button>
                        </div>
                      ),
                    },
                  ]}
                  rows={proposals}
                  rowKey={(row) => row.proposal_id ?? row.id ?? ""}
                />
              )}
            </SectionCard>
          </div>
        ) : (
          <div className="hc-stack">
            <SectionCard title={t("admin.cognition")} description={t("admin.cognitionDesc")}>
              {loading && !cognition ? (
                <Skeleton height={100} />
              ) : (
                <div className="hc-stack">
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("common.status")}</span>
                    <Tag tone={cognition?.enabled ? "success" : "neutral"}>
                      {cognition?.enabled ? t("common.enabled") : t("common.disabled")}
                    </Tag>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">atoms</span>
                    <span>{cognition?.atoms ?? 0}</span>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">entities</span>
                    <span>{cognition?.entities ?? 0}</span>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">episodes</span>
                    <span>{cognition?.episodes ?? 0}</span>
                  </div>
                  <Button
                    size="sm"
                    variant="secondary"
                    icon={<Brain size={12} />}
                    onClick={() => {
                      void cognitionApi
                        .consolidate()
                        .then(() => load("cognition"))
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.consolidate")}
                  </Button>
                </div>
              )}
            </SectionCard>

            <SectionCard title={t("admin.knowledge")} padded={false}>
              {knowledge.length === 0 ? (
                <Empty title={t("common.empty")} />
              ) : (
                <div className="hc-list">
                  {knowledge.map((row, index) => (
                    <div className="hc-list-row" key={String(row.id ?? index)}>
                      <div className="hc-grow" style={{ minWidth: 0 }}>
                        <div className="hc-truncate">
                          {String(row.title ?? row.subject ?? row.id ?? index)}
                        </div>
                        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                          {String(row.summary ?? row.content ?? "")}
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </SectionCard>
          </div>
        )}
      </div>
    </div>
  );
}
