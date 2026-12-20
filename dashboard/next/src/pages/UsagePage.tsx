import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Bar,
  BarChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip as ChartTooltip,
  XAxis,
  YAxis,
} from "recharts";
import { BarChart3, Coins, MessageSquare, TrendingUp } from "lucide-react";
import { usageApi } from "@/api/insights";
import type { UsageSummary } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { StatTile } from "@/components/StatTile";
import { Empty, Segmented, Skeleton, Table, toast } from "@/ui";
import { formatCompact, formatNumber } from "@/lib/format";

type WindowKey = "today" | "7d" | "30d";

export default function UsagePage() {
  const { t } = useTranslation();
  const [windowKey, setWindowKey] = useState<WindowKey>("7d");
  const [summary, setSummary] = useState<UsageSummary | null>(null);
  const [loading, setLoading] = useState(true);

  const load = useCallback(
    async (key: WindowKey) => {
      setLoading(true);
      try {
        setSummary(
          await usageApi.summary({
            window: key === "today" ? "today" : key === "7d" ? "last_7d" : "last_30d",
            granularity: "by_day",
          }),
        );
      } catch (error) {
        toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
        setSummary(null);
      } finally {
        setLoading(false);
      }
    },
    [t],
  );

  useEffect(() => {
    void load(windowKey);
  }, [load, windowKey]);

  const buckets = summary?.buckets ?? [];

  return (
    <div className="hc-page">
      <PageHeader
        title={t("models.usageTitle")}
        description={t("models.usageSubtitle")}
        actions={
          <Segmented
            ariaLabel={t("models.usageTitle")}
            value={windowKey}
            onChange={(value) => setWindowKey(value as WindowKey)}
            options={[
              { value: "today", label: t("models.today") },
              { value: "7d", label: t("models.last7d") },
              { value: "30d", label: t("models.last30d") },
            ]}
          />
        }
      />

      <div className="hc-grid hc-grid--4" style={{ marginBottom: "var(--hc-sp-md)" }}>
        <StatTile
          label={t("models.totalTokens")}
          value={loading ? "—" : formatCompact(summary?.total_tokens ?? 0)}
          icon={<Coins size={16} />}
          tone="brand"
        />
        <StatTile
          label={t("models.inputTokens")}
          value={loading ? "—" : formatCompact(summary?.input_tokens ?? 0)}
          icon={<TrendingUp size={16} />}
        />
        <StatTile
          label={t("models.outputTokens")}
          value={loading ? "—" : formatCompact(summary?.output_tokens ?? 0)}
          icon={<BarChart3 size={16} />}
        />
        <StatTile
          label={t("models.turns")}
          value={loading ? "—" : formatNumber(summary?.turns ?? 0)}
          hint={
            summary ? `${t("models.avgPerTurn")} ${formatCompact(summary.avg_per_turn)}` : undefined
          }
          icon={<MessageSquare size={16} />}
        />
      </div>

      <SectionCard title={t("models.usage")} padded>
        {loading ? (
          <Skeleton height={240} />
        ) : buckets.length === 0 ? (
          <Empty icon={<BarChart3 size={20} />} title={t("common.empty")} />
        ) : (
          <div style={{ width: "100%", height: 280 }}>
            <ResponsiveContainer width="100%" height="100%">
              <BarChart data={buckets} margin={{ top: 8, right: 8, bottom: 0, left: -12 }}>
                <CartesianGrid strokeDasharray="3 3" stroke="var(--hc-border-1)" vertical={false} />
                <XAxis
                  dataKey="label"
                  tick={{ fontSize: 11, fill: "var(--hc-text-4)" }}
                  axisLine={false}
                  tickLine={false}
                />
                <YAxis
                  tick={{ fontSize: 11, fill: "var(--hc-text-4)" }}
                  axisLine={false}
                  tickLine={false}
                  tickFormatter={(value: number) => formatCompact(value)}
                />
                <ChartTooltip
                  contentStyle={{
                    background: "var(--hc-bg-raised)",
                    border: "1px solid var(--hc-border-1)",
                    borderRadius: 8,
                    fontSize: 12,
                  }}
                />
                <Bar dataKey="input_tokens" name={t("models.inputTokens")} stackId="a" fill="var(--hc-brand)" radius={[0, 0, 0, 0]} />
                <Bar dataKey="output_tokens" name={t("models.outputTokens")} stackId="a" fill="var(--hc-info)" radius={[4, 4, 0, 0]} />
              </BarChart>
            </ResponsiveContainer>
          </div>
        )}
      </SectionCard>

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        <Table
          columns={[
            { key: "label", header: t("common.name"), render: (row) => row.label },
            {
              key: "input",
              header: t("models.inputTokens"),
              align: "right",
              render: (row) => formatNumber(row.input_tokens),
            },
            {
              key: "output",
              header: t("models.outputTokens"),
              align: "right",
              render: (row) => formatNumber(row.output_tokens),
            },
            {
              key: "total",
              header: t("models.totalTokens"),
              align: "right",
              render: (row) => formatNumber(row.total_tokens),
            },
            {
              key: "turns",
              header: t("models.turns"),
              align: "right",
              render: (row) => formatNumber(row.turns),
            },
          ]}
          rows={buckets}
          rowKey={(row) => row.key}
          loading={loading}
        />
      </div>
    </div>
  );
}
