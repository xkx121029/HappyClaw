import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import { RefreshCw, ShieldCheck } from "lucide-react";
import { systemApi, type SecurityPolicy } from "@/api/system";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  Empty,
  Input,
  Skeleton,
  Switch,
  Table,
  Tabs,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { formatDateTime } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

type TabKey = "policy" | "rules" | "audit";

interface AuditRow {
  id: number;
  ts: number;
  actor: string;
  action: string;
  target?: string | null;
  payload?: unknown;
}

export default function SecurityPage() {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  const [searchParams, setSearchParams] = useSearchParams();
  const rawTab = searchParams.get("tab");
  const tab: TabKey =
    rawTab === "rules" || rawTab === "audit" ? rawTab : "policy";
  const [policy, setPolicy] = useState<SecurityPolicy | null>(null);
  const [rulesRaw, setRulesRaw] = useState("");
  const [rules, setRules] = useState<Array<{ id: string; pattern: string; action: string; note?: string }>>([]);
  const [audit, setAudit] = useState<AuditRow[]>([]);
  const [auditFilter, setAuditFilter] = useState("");
  const [loading, setLoading] = useState(false);

  const loadPolicy = useCallback(async () => {
    setLoading(true);
    try {
      const [next, raw, list] = await Promise.all([
        systemApi.security().catch(() => null),
        systemApi.guardRulesRaw().catch(() => ({ yaml: "" })),
        systemApi.guardRules().catch(() => []),
      ]);
      setPolicy(next);
      setRulesRaw(raw.yaml);
      setRules(list);
    } finally {
      setLoading(false);
    }
  }, []);

  const loadAudit = useCallback(async () => {
    setLoading(true);
    try {
      const rows = await systemApi.auditLog(200);
      setAudit(Array.isArray(rows) ? (rows as unknown as AuditRow[]) : []);
    } catch {
      setAudit([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (tab === "audit") void loadAudit();
    else void loadPolicy();
  }, [tab, loadAudit, loadPolicy]);

  const patchPolicy = (key: string, patch: Record<string, unknown>) => {
    if (!policy) return;
    const next = { ...policy, [key]: { ...(policy[key] as object), ...patch } };
    setPolicy(next);
    void systemApi.putSecurity(next).catch((error: unknown) =>
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
    );
  };

  const filteredAudit = audit.filter((row) => {
    if (!auditFilter.trim()) return true;
    const needle = auditFilter.toLowerCase();
    return (
      row.action?.toLowerCase().includes(needle) ||
      row.actor?.toLowerCase().includes(needle) ||
      (row.target ?? "").toLowerCase().includes(needle)
    );
  });

  return (
    <div className="hc-page">
      <PageHeader
        title={t("admin.security")}
        description={t("admin.securityDesc")}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            onClick={() => (tab === "audit" ? void loadAudit() : void loadPolicy())}
          >
            {t("common.refresh")}
          </Button>
        }
      />

      <Tabs
        ariaLabel={t("admin.security")}
        value={tab}
        onChange={(value) => {
          const params = new URLSearchParams(searchParams);
          params.set("tab", value);
          setSearchParams(params, { replace: true });
        }}
        items={[
          { key: "policy", label: t("admin.securityPolicy") },
          { key: "rules", label: t("admin.guardRules") },
          { key: "audit", label: t("admin.auditLog") },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {tab === "policy" ? (
          <SectionCard title={t("admin.securityPolicy")} description={t("admin.securityPolicyDesc")}>
            {loading && !policy ? (
              <Skeleton height={160} />
            ) : policy ? (
              <div className="hc-stack">
                {(
                  [
                    ["hitl", "admin.policyHitl", "admin.policyHitlHint"],
                    ["filesystem", "admin.policyFilesystem", "admin.policyFilesystemHint"],
                    ["pii", "admin.policyPii", "admin.policyPiiHint"],
                    ["tool_guard", "admin.policyToolGuard", "admin.policyToolGuardHint"],
                  ] as const
                ).map(([key, labelKey, hintKey]) => {
                  const label = t(labelKey);
                  const hint = t(hintKey);
                  const group = policy[key] as { enabled?: boolean; mode?: string } | undefined;
                  if (!group || typeof group.enabled !== "boolean") return null;
                  return (
                    <div className="hc-row-between" key={key}>
                      <div>
                        <div style={{ fontSize: "var(--hc-fs-sm)" }}>{label}</div>
                        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                          {hint}
                          {group.mode ? ` · ${group.mode}` : ""}
                        </div>
                      </div>
                      <Switch
                        label={label}
                        checked={group.enabled}
                        onChange={(checked) => patchPolicy(key, { enabled: checked })}
                      />
                    </div>
                  );
                })}
                {policy.skill_scan?.mode ? (
                  <div className="hc-row-between">
                    <span style={{ fontSize: "var(--hc-fs-sm)" }}>{t("admin.skillScan")}</span>
                    <Tag tone="info">{policy.skill_scan.mode}</Tag>
                  </div>
                ) : null}
                <div className="hc-row" style={{ marginTop: 4 }}>
                  <ShieldCheck size={14} style={{ color: "var(--hc-success)" }} />
                  <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {t("admin.securityPolicyHint")}
                  </span>
                </div>
              </div>
            ) : (
              <Empty title={t("common.empty")} />
            )}
          </SectionCard>
        ) : tab === "rules" ? (
          <div className="hc-stack">
            <SectionCard
              title={t("admin.guardRulesRaw")}
              description={t("admin.guardRulesRawDesc")}
              actions={
                <>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => {
                      void systemApi
                        .resetGuardRules()
                        .then(() => loadPolicy())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("admin.resetRules")}
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    onClick={() => {
                      void systemApi
                        .putGuardRulesRaw(rulesRaw)
                        .then(() => {
                          toast.success(t("common.saved"));
                          return loadPolicy();
                        })
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("common.save")}
                  </Button>
                </>
              }
            >
              <Textarea
                value={rulesRaw}
                rows={16}
                onChange={(event) => setRulesRaw(event.target.value)}
                aria-label={t("admin.guardRulesRaw")}
                style={{ fontFamily: "var(--hc-font-mono)", fontSize: "var(--hc-fs-xs)" }}
              />
            </SectionCard>

            <SectionCard title={t("admin.guardRules")} padded={false}>
              {rules.length === 0 ? (
                <Empty title={t("common.empty")} />
              ) : (
                <Table
                  columns={[
                    { key: "id", header: "ID", render: (row) => row.id },
                    {
                      key: "pattern",
                      header: t("admin.rulePattern"),
                      render: (row) => (
                        <span className="hc-mono" style={{ fontSize: "var(--hc-fs-2xs)" }}>
                          {row.pattern}
                        </span>
                      ),
                    },
                    {
                      key: "action",
                      header: t("common.status"),
                      render: (row) => <Tag tone="warning">{row.action}</Tag>,
                    },
                    { key: "note", header: t("common.description"), render: (row) => row.note ?? "—" },
                  ]}
                  rows={rules}
                  rowKey={(row) => row.id}
                />
              )}
            </SectionCard>
          </div>
        ) : (
          <SectionCard
            title={t("admin.auditLog")}
            description={t("admin.auditLogDesc")}
            actions={
              <Input
                size="sm"
                value={auditFilter}
                placeholder={t("common.search")}
                aria-label={t("common.search")}
                onChange={(event) => setAuditFilter(event.target.value)}
              />
            }
            padded={false}
          >
            {loading ? (
              <div style={{ padding: 16 }}>
                <Skeleton height={80} />
              </div>
            ) : filteredAudit.length === 0 ? (
              <Empty title={t("admin.auditEmpty")} />
            ) : (
              <Table
                columns={[
                  {
                    key: "ts",
                    header: t("common.createdAt"),
                    render: (row) => formatDateTime(row.ts, timeZone),
                  },
                  { key: "actor", header: t("admin.actor"), render: (row) => row.actor },
                  {
                    key: "action",
                    header: t("admin.action"),
                    render: (row) => (
                      <span className="hc-mono" style={{ fontSize: "var(--hc-fs-2xs)" }}>
                        {row.action}
                      </span>
                    ),
                  },
                  { key: "target", header: t("admin.target"), render: (row) => row.target ?? "—" },
                ]}
                rows={filteredAudit}
                rowKey={(row) => String(row.id)}
              />
            )}
          </SectionCard>
        )}
      </div>
    </div>
  );
}
