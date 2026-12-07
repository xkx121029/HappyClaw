import { useMemo, useState } from "react";
import type { TFunction } from "i18next";
import {
  Activity,
  Cloud,
  Cpu,
  Network,
  Server,
  Shield,
  ShieldAlert,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { useServerTimezone } from "../../../../hooks/useServerTimezone";
import { formatServerHourMinute } from "../../../../utils/formatMessageTime";
import { ALERT_MIN, WARN_MIN, levelTone, TONE } from "../theme";
import NodeDetailDrawer, { type DrawerNode } from "./NodeDetailDrawer";
import styles from "./CloudOverviewBoard.module.less";

type Health = "healthy" | "warning" | "critical" | "offline";

export type BoardInstance = {
  instance_id: string;
  name: string;
  region: string;
  zone: string;
  state: string;
  os_name: string;
  cpu: number;
  memory_gb: number;
  private_ips: string[];
  public_ips: string[];
};

export type BoardRegion = { id: string; name: string };

export type BoardNode = {
  id: string;
  name: string;
  ip: string;
  region: string;
  regionName: string;
  index: number;
  health: Health;
  cpu: number | null;
  mem: number | null;
  disk: number | null;
  netIn: number | null;
  netOut: number | null;
  cores: number;
  memoryGib: number;
  osName: string;
  reason: string;
};

const HEALTH_LABEL: Record<Health, string> = {
  healthy: "cloud.detail.statusHealthy",
  warning: "cloud.detail.statusWarning",
  critical: "cloud.detail.statusCritical",
  offline: "cloud.detail.statusOffline",
};

// 健康绿、关注（60%–80%）橙、异常（≥80%）红、离线灰
const HEALTH_COLOR: Record<Health, [string, string, string]> = {
  healthy: ["#dff3e9", "#398b6e", "#c4e8d7"],
  warning: ["#fdf3e8", "#c56a12", "#f3d7b4"],
  critical: ["#fdefef", "#c64756", "#f4d0d4"],
  offline: ["#f1f3f6", "#a3abb8", "#dce0e6"],
};

function toHealth(
  state: string,
  cpu: number | null,
  mem: number | null,
  disk: number | null,
): Health {
  if (state === "STOPPED") return "offline";
  // 没采到数据时不能当成健康的 0 值，统一走"离线 / 无采样"这一档
  if (cpu === null && mem === null) return "offline";
  const peak = Math.max(cpu ?? 0, mem ?? 0, disk ?? 0);
  if (peak >= ALERT_MIN) return "critical";
  if (peak >= WARN_MIN) return "warning";
  return "healthy";
}

function reasonOf(
  t: TFunction,
  health: Health,
  state: string,
  cpu: number | null,
  mem: number | null,
  disk: number | null,
): string {
  if (health === "offline") {
    return state === "STOPPED"
      ? t("cloud.overview.reason.stopped")
      : t("cloud.overview.reason.noMetrics");
  }
  if ((disk ?? 0) >= ALERT_MIN) return t("cloud.overview.reason.diskCritical");
  if ((disk ?? 0) >= WARN_MIN) return t("cloud.overview.reason.diskWarning");
  if ((cpu ?? 0) >= ALERT_MIN) return t("cloud.overview.reason.cpuHigh");
  if ((mem ?? 0) >= ALERT_MIN) return t("cloud.overview.reason.memHigh");
  if ((cpu ?? 0) >= WARN_MIN || (mem ?? 0) >= WARN_MIN)
    return t("cloud.overview.reason.resourceHigh");
  return t("cloud.overview.reason.normal");
}

/** 迷你折线：不依赖图表库，直接画路径。 */
function Spark({ values, color }: { values: number[]; color: string }) {
  if (!values.length) return null;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const span = Math.max(max - min, 4);
  const points = values.map((value, index) => {
    const x = (index / Math.max(values.length - 1, 1)) * 88 + 1;
    const y = 30 - ((value - min) / span) * 22;
    return [x, y] as const;
  });
  const d = points
    .map(
      ([x, y], index) => `${index ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`,
    )
    .join(" ");

  return (
    <svg className={styles.spark} viewBox="0 0 90 34" aria-hidden="true">
      <path d={`${d} L89 34 L1 34 Z`} fill={color} opacity="0.08" />
      <path
        d={d}
        fill="none"
        stroke={color}
        strokeWidth="1.7"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function Ring({ percent, color }: { percent: number; color: string }) {
  const radius = 16;
  const circumference = 2 * Math.PI * radius;
  const value = Math.max(0, Math.min(100, percent)) / 100;
  return (
    <svg className={styles.kpiRing} viewBox="0 0 40 40" aria-hidden="true">
      <circle
        cx="20"
        cy="20"
        r={radius}
        fill="none"
        stroke="#edf3f0"
        strokeWidth="3.4"
      />
      <circle
        cx="20"
        cy="20"
        r={radius}
        fill="none"
        stroke={color}
        strokeWidth="3.4"
        strokeLinecap="round"
        strokeDasharray={`${(circumference * value).toFixed(
          1,
        )} ${circumference.toFixed(1)}`}
        transform="rotate(-90 20 20)"
      />
    </svg>
  );
}

export type TrendPoint = {
  t: number;
  cpu?: number;
  mem?: number;
  net_in?: number;
  net_out?: number;
};

export default function CloudOverviewBoard({
  instances,
  clusterMetrics,
  regions,
  metric,
  onMetricChange,
  onSelectNode,
  trend,
  trendSampled,
  trendTotal,
  trendLoading,
  sampledAt,
}: {
  instances: BoardInstance[];
  clusterMetrics: Record<string, Record<string, number>>;
  regions: BoardRegion[];
  metric: "health" | "cpu" | "mem";
  onMetricChange: (value: "health" | "cpu" | "mem") => void;
  onSelectNode: (row: BoardInstance) => void;
  trend: TrendPoint[];
  trendSampled: number;
  trendTotal: number;
  trendLoading: boolean;
  sampledAt: number;
}) {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();

  const nodes = useMemo<BoardNode[]>(() => {
    const regionNameOf = new Map(regions.map((item) => [item.id, item.name]));
    const counters = new Map<string, number>();

    return instances.map((row) => {
      const index = (counters.get(row.region) ?? 0) + 1;
      counters.set(row.region, index);

      const metricRow = clusterMetrics[row.instance_id] ?? {};
      const stopped = row.state === "STOPPED";
      // 只认真实采样值：缺失就保持 null，用"—"呈现，不再生成演示数据
      const read = (key: string): number | null => {
        if (stopped) return null;
        const raw = metricRow[key];
        return typeof raw === "number" && Number.isFinite(raw) ? raw : null;
      };

      const cpu = read("cpu");
      const mem = read("mem");
      const disk = read("disk_usage");
      const netIn = read("net_in");
      const netOut = read("net_out");

      const health = toHealth(row.state, cpu, mem, disk);

      return {
        id: `${row.region}:${row.instance_id}`,
        name: row.name,
        ip: row.private_ips[0] || row.public_ips[0] || row.instance_id,
        region: row.region,
        regionName: regionNameOf.get(row.region) ?? row.region,
        index,
        health,
        cpu,
        mem,
        disk,
        netIn,
        netOut,
        cores: row.cpu || 1,
        memoryGib: Math.round((row.memory_gb || 0) * 1.073741824),
        osName: row.os_name || "",
        reason: reasonOf(t, health, row.state, cpu, mem, disk),
      };
    });
  }, [instances, clusterMetrics, regions, t]);

  const [activeNode, setActiveNode] = useState<BoardNode | null>(null);

  const drawerNode: DrawerNode | null = activeNode
    ? {
        name: activeNode.name,
        ip: activeNode.ip,
        regionName: activeNode.regionName,
        regionId: activeNode.region,
        index: activeNode.index,
        total: nodes.filter((item) => item.region === activeNode.region).length,
        status: activeNode.health,
        cpu: activeNode.cpu,
        mem: activeNode.mem,
        disk: activeNode.disk,
        netIn: activeNode.netIn,
        netOut: activeNode.netOut,
        cores: activeNode.cores,
        memoryGib: activeNode.memoryGib,
        osName: activeNode.osName,
        reason: activeNode.reason,
      }
    : null;

  // 地域筛选由页面顶部的地区选择器完成，这里直接用已过滤的实例集合
  const visible = nodes;

  const summary = useMemo(() => {
    const online = visible.filter((node) => node.health !== "offline");
    const healthy = visible.filter((node) => node.health === "healthy").length;
    const warning = visible.filter((node) => node.health === "warning").length;
    const critical = visible.filter(
      (node) => node.health === "critical",
    ).length;
    const cpuValues = online.map((node) => node.cpu ?? 0);
    const memValues = online.map((node) => node.mem ?? 0);
    const netIn = online.reduce((sum, node) => sum + (node.netIn ?? 0), 0);
    const netOut = online.reduce((sum, node) => sum + (node.netOut ?? 0), 0);

    return {
      total: visible.length,
      online: online.length,
      offline: visible.length - online.length,
      healthy,
      warning,
      critical,
      attention: warning + critical,
      healthyRatio: online.length ? (healthy / online.length) * 100 : 0,
      onlineRatio: visible.length ? (online.length / visible.length) * 100 : 0,
      cpuAvg: cpuValues.length
        ? cpuValues.reduce((a, b) => a + b, 0) / cpuValues.length
        : null,
      cpuPeak: cpuValues.length ? Math.max(...cpuValues) : null,
      memAvg: memValues.length
        ? memValues.reduce((a, b) => a + b, 0) / memValues.length
        : null,
      netIn,
      netOut,
      netTotal: netIn + netOut,
      totalCores: visible.reduce((sum, node) => sum + node.cores, 0),
    };
  }, [visible]);

  const grouped = useMemo(() => {
    return regions
      .map((region) => {
        const items = visible.filter((node) => node.region === region.id);
        return { region, items };
      })
      .filter((group) => group.items.length > 0);
  }, [regions, visible]);

  const attention = useMemo(
    () =>
      visible
        .filter(
          (node) => node.health === "warning" || node.health === "critical",
        )
        .sort(
          (a, b) =>
            (b.health === "critical" ? 1 : 0) -
              (a.health === "critical" ? 1 : 0) || (b.cpu ?? 0) - (a.cpu ?? 0),
        )
        .slice(0, 5),
    [visible],
  );

  // 趋势曲线直接用后端返回的真实序列，不做任何插值或模拟
  const cpuSeries = useMemo(
    () =>
      trend
        .map((point) => point.cpu)
        .filter((value): value is number => typeof value === "number"),
    [trend],
  );

  const netSeries = useMemo(
    () =>
      trend
        .map((point) => (point.net_in ?? 0) + (point.net_out ?? 0))
        .filter((value) => value > 0),
    [trend],
  );

  const tone = (node: BoardNode): [string, string, string] => {
    if (node.health === "offline") return HEALTH_COLOR.offline;
    if (metric === "health") return HEALTH_COLOR[node.health];
    const tone = levelTone(node[metric]);
    return [tone.bg, tone.ink, tone.stroke];
  };

  const valueOf = (node: BoardNode): string => {
    if (node.health === "offline") return "—";
    if (metric === "health") return String(node.index).padStart(2, "0");
    return (node[metric] ?? 0).toFixed(0);
  };

  const unitOf = (value: number): { value: string; unit: string } => {
    if (value >= 1000)
      return { value: (value / 1000).toFixed(2), unit: "Gbps" };
    return { value: value.toFixed(0), unit: "Mbps" };
  };

  const net = unitOf(summary.netTotal);

  return (
    <div className={styles.board}>
      <div className={styles.summaryBand}>
        <Shield size={14} className={styles.bandIcon} />
        <span className={styles.bandMain}>
          {!summary.total
            ? t("cloud.overview.band.noMatch")
            : summary.critical
            ? t("cloud.overview.band.localAlert")
            : t("cloud.overview.band.stable")}
        </span>
        <span className={styles.bandSep}>/</span>
        <span>
          {t("cloud.overview.band.attention", { count: summary.attention })}
        </span>
        <span className={styles.bandTime}>
          {sampledAt
            ? t("cloud.overview.band.sampled", {
                time: formatServerHourMinute(sampledAt * 1000, timeZone),
              })
            : t("cloud.overview.band.waitingSample")}
        </span>
      </div>

      <section className={styles.kpiGrid}>
        <article className={styles.kpi}>
          <div className={styles.kpiHead}>
            <span>{t("cloud.overview.kpi.onlineNodes")}</span>
            <span className={styles.kpiIcon}>
              <Server size={13} />
            </span>
          </div>
          <div className={styles.kpiValue}>
            {summary.online}
            <span className={styles.kpiUnit}>/ {summary.total}</span>
          </div>
          <div className={styles.kpiFoot}>
            <span className={styles.miniTag}>
              {t("cloud.overview.kpi.onlineRatio", {
                pct: summary.onlineRatio.toFixed(1),
              })}
            </span>
            <span>
              {t("cloud.overview.kpi.offline", { count: summary.offline })}
            </span>
          </div>
        </article>

        <article className={styles.kpi}>
          <div className={styles.kpiHead}>
            <span>{t("cloud.overview.kpi.healthyRatio")}</span>
            <span className={styles.kpiIcon}>
              <Shield size={13} />
            </span>
          </div>
          <div className={styles.kpiValue}>
            {summary.healthyRatio.toFixed(1)}
            <span className={styles.kpiUnit}>%</span>
          </div>
          <Ring percent={summary.healthyRatio} color="#43b68e" />
          <div className={styles.kpiFoot}>
            <span className={styles.miniTag}>
              {t("cloud.overview.kpi.healthy", { count: summary.healthy })}
            </span>
            <span>
              {t("cloud.overview.kpi.attention", {
                count: summary.attention,
              })}
            </span>
          </div>
        </article>

        <article className={styles.kpi}>
          <div className={styles.kpiHead}>
            <span>{t("cloud.overview.kpi.cpuAvg")}</span>
            <span className={styles.kpiIcon}>
              <Cpu size={13} />
            </span>
          </div>
          <div className={styles.kpiValue}>
            {summary.cpuAvg === null ? "—" : summary.cpuAvg.toFixed(1)}
            <span className={styles.kpiUnit}>%</span>
          </div>
          <Spark values={cpuSeries} color="#4a86d8" />
          <div className={styles.kpiFoot}>
            <span className={styles.okText}>
              {summary.cpuAvg === null
                ? t("cloud.overview.kpi.noSample")
                : summary.cpuAvg >= WARN_MIN
                ? t("cloud.overview.kpi.loadHigh")
                : t("cloud.overview.kpi.loadModerate")}
            </span>
            <span>
              {t("cloud.overview.kpi.peak", {
                value:
                  summary.cpuPeak === null
                    ? "—"
                    : `${summary.cpuPeak.toFixed(0)}%`,
              })}
            </span>
          </div>
        </article>

        <article className={styles.kpi}>
          <div className={styles.kpiHead}>
            <span>{t("cloud.overview.kpi.network")}</span>
            <span className={styles.kpiIcon}>
              <Network size={13} />
            </span>
          </div>
          <div className={styles.kpiValue}>
            {net.value}
            <span className={styles.kpiUnit}>{net.unit}</span>
          </div>
          <Spark values={netSeries} color="#87a4ce" />
          <div className={styles.kpiFoot}>
            <span>↓ {summary.netIn.toFixed(0)} M</span>
            <span className={styles.faint}>/</span>
            <span>↑ {summary.netOut.toFixed(0)} M</span>
          </div>
        </article>
      </section>

      <div className={styles.contentGrid}>
        <section className={styles.panel}>
          <div className={styles.panelHead}>
            <div>
              <div className={styles.panelTitleRow}>
                <h2 className={styles.panelTitle}>
                  {t("cloud.overview.matrix.title")}
                </h2>
                <span className={styles.count}>{visible.length}</span>
              </div>
              <p className={styles.panelSub}>
                {t("cloud.overview.matrix.subtitle")}
              </p>
            </div>
            <div className={styles.segmented}>
              {(
                [
                  ["health", t("cloud.detail.statusHealthy")],
                  ["cpu", t("cloud.detail.metricCpu")],
                  ["mem", t("cloud.detail.metricMem")],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  className={metric === key ? styles.segActive : ""}
                  onClick={() => onMetricChange(key)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div className={styles.matrixGroups}>
            {grouped.map((group) => {
              const onlineCount = group.items.filter(
                (item) => item.health !== "offline",
              ).length;
              const attentionCount = group.items.filter(
                (item) =>
                  item.health === "warning" || item.health === "critical",
              ).length;
              return (
                <div key={group.region.id} className={styles.regionGroup}>
                  <div className={styles.regionTitle}>
                    <span className={styles.regionName}>
                      <i className={styles.regionMark} />
                      {group.region.name}
                    </span>
                    <span className={styles.regionTotal}>
                      {t("cloud.overview.region.total", {
                        online: onlineCount,
                        total: group.items.length,
                      })}
                      {attentionCount
                        ? t("cloud.overview.region.attention", {
                            count: attentionCount,
                          })
                        : ""}
                    </span>
                  </div>
                  <div className={styles.nodeGrid}>
                    {group.items.map((node) => {
                      const [bg, ink, line] = tone(node);
                      return (
                        <button
                          key={node.id}
                          type="button"
                          className={styles.tile}
                          data-health={node.health}
                          style={{
                            background: bg,
                            color: ink,
                            borderColor: line,
                          }}
                          title={t("cloud.overview.matrix.tile", {
                            name: node.name,
                            health: t(HEALTH_LABEL[node.health]),
                            cpu: node.cpu?.toFixed(0) ?? "—",
                            mem: node.mem?.toFixed(0) ?? "—",
                          })}
                          onClick={() => setActiveNode(node)}
                        >
                          <i className={styles.tileDot} />
                          <span>{valueOf(node)}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}
            {!grouped.length ? (
              <div className={styles.empty}>
                {t("cloud.overview.matrix.empty")}
              </div>
            ) : null}
          </div>

          <div className={styles.matrixLegend}>
            {(metric === "health"
              ? [
                  [t("cloud.detail.statusHealthy"), TONE.good.stroke],
                  [t("cloud.detail.statusWarning"), TONE.warn.stroke],
                  [t("cloud.detail.statusCritical"), TONE.alert.stroke],
                  [t("cloud.detail.statusOffline"), TONE.offline.stroke],
                ]
              : [
                  ["<40%", TONE.good.stroke],
                  ["40–59%", TONE.normal.stroke],
                  ["60–79%", TONE.warn.stroke],
                  ["≥80%", TONE.alert.stroke],
                  [
                    t("cloud.overview.matrix.legendOfflineNoSample"),
                    TONE.offline.stroke,
                  ],
                ]
            ).map(([label, color]) => (
              <span key={label} className={styles.legendItem}>
                <i
                  className={styles.legendSquare}
                  style={{ background: color, borderColor: color }}
                />
                {label}
              </span>
            ))}
            <span className={styles.legendNote}>
              {metric === "health"
                ? t("cloud.overview.matrix.noteIndex")
                : t("cloud.overview.matrix.noteColor")}
            </span>
          </div>
        </section>

        <div className={styles.rightStack}>
          <section className={styles.panel}>
            <div className={styles.panelHead}>
              <div>
                <h2 className={styles.panelTitle}>
                  {t("cloud.overview.trend.title")}
                </h2>
                <p className={styles.panelSub}>
                  {trendLoading
                    ? t("cloud.overview.trend.loading")
                    : trend.length
                    ? t("cloud.overview.trend.sampled", {
                        sampled: trendSampled,
                        total: trendTotal,
                      })
                    : t("cloud.overview.trend.empty")}
                </p>
              </div>
              <Activity size={14} className={styles.headIcon} />
            </div>
            <div className={styles.trendLegend}>
              <span>
                <i className={styles.lineMark} />
                {t("cloud.detail.metricCpu")}{" "}
                <b>{summary.cpuAvg?.toFixed(1) ?? "—"}%</b>
              </span>
              <span>
                <i className={`${styles.lineMark} ${styles.lineMarkBlue}`} />
                {t("cloud.detail.metricMem")}{" "}
                <b>{summary.memAvg?.toFixed(1) ?? "—"}%</b>
              </span>
            </div>
            <svg
              className={styles.trendSvg}
              viewBox="0 0 390 150"
              preserveAspectRatio="none"
            >
              <defs>
                <linearGradient id="boardCpuFill" x1="0" y1="0" x2="0" y2="1">
                  <stop stopColor="#4a86d8" stopOpacity="0.12" />
                  <stop offset="1" stopColor="#4a86d8" stopOpacity="0" />
                </linearGradient>
              </defs>
              {[0, 25, 50, 75, 100].map((value) => {
                const y = 130 - (value / 100) * 118;
                return (
                  <g key={value}>
                    <line
                      x1="30"
                      y1={y}
                      x2="384"
                      y2={y}
                      stroke="#edf0f4"
                      strokeDasharray="3 4"
                    />
                    <text
                      x="24"
                      y={y + 3}
                      textAnchor="end"
                      fill="#aab2bf"
                      fontSize="10"
                    >
                      {value}
                    </text>
                  </g>
                );
              })}
              {(["mem", "cpu"] as const).map((key) => {
                const valid = trend.filter(
                  (point) => typeof point[key] === "number",
                );
                if (valid.length < 2) return null;
                const path = valid
                  .map((point, index) => {
                    const x = 30 + (index / (valid.length - 1)) * 354;
                    const y = 130 - ((point[key] as number) / 100) * 118;
                    return `${index ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(
                      1,
                    )}`;
                  })
                  .join(" ");
                return (
                  <path
                    key={key}
                    d={path}
                    fill="none"
                    stroke={key === "cpu" ? "#4a86d8" : "#8b7fd4"}
                    strokeWidth="1.65"
                    strokeLinejoin="round"
                  />
                );
              })}
            </svg>
            {!trend.length && !trendLoading ? (
              <div className={styles.trendEmpty}>
                {t("cloud.overview.trend.empty")}
              </div>
            ) : null}
          </section>

          <section className={styles.panel}>
            <div className={styles.panelHead}>
              <h2 className={styles.panelTitle}>
                {t("cloud.overview.distribution.title")}
              </h2>
              <span className={styles.panelSub}>
                {t("cloud.overview.distribution.unit")}
              </span>
            </div>
            <div className={styles.resourceRows}>
              {grouped.map((group) => {
                const cores = group.items.reduce(
                  (sum, item) => sum + item.cores,
                  0,
                );
                const share = summary.totalCores
                  ? (cores / summary.totalCores) * 100
                  : 0;
                const onlineCount = group.items.filter(
                  (item) => item.health !== "offline",
                ).length;
                return (
                  <div key={group.region.id} className={styles.resourceRow}>
                    <span className={styles.resourceName}>
                      {group.region.name}
                      <i>{cores}c</i>
                    </span>
                    <div className={styles.resourceBar}>
                      <span style={{ width: `${share}%` }} />
                    </div>
                    <span className={styles.resourceNumber}>
                      {onlineCount}/{group.items.length}
                    </span>
                  </div>
                );
              })}
              {!grouped.length ? (
                <div className={styles.empty}>
                  {t("cloud.overview.distribution.empty")}
                </div>
              ) : null}
            </div>
          </section>
        </div>
      </div>

      <div className={styles.bottomGrid}>
        <section className={styles.panel}>
          <div className={styles.panelHead}>
            <div className={styles.panelTitleRow}>
              <h2 className={styles.panelTitle}>
                {t("cloud.overview.attention.title")}
              </h2>
              <span className={styles.alertCount}>{attention.length}</span>
            </div>
          </div>
          <div className={styles.tableWrap}>
            <table className={styles.table}>
              <thead>
                <tr>
                  <th>{t("cloud.overview.attention.colNode")}</th>
                  <th>{t("cloud.overview.attention.colHost")}</th>
                  <th>{t("cloud.overview.attention.colCpu")}</th>
                  <th>{t("cloud.overview.attention.colMem")}</th>
                  <th>{t("cloud.overview.attention.colReason")}</th>
                </tr>
              </thead>
              <tbody>
                {attention.map((node) => (
                  <tr key={node.id}>
                    <td>
                      <button
                        type="button"
                        className={styles.nodeNameBtn}
                        onClick={() => setActiveNode(node)}
                      >
                        <i
                          className={styles.rowDot}
                          data-health={node.health}
                        />
                        {node.name}
                      </button>
                    </td>
                    <td>
                      <strong className={styles.cellMain}>
                        {node.regionName}
                      </strong>
                      <div className={styles.cellSub}>{node.ip}</div>
                    </td>
                    <td>
                      <span className={styles.metricNumber}>
                        {node.cpu === null ? "—" : `${node.cpu.toFixed(1)}%`}
                      </span>
                    </td>
                    <td>
                      <span className={styles.metricNumber}>
                        {node.mem === null ? "—" : `${node.mem.toFixed(1)}%`}
                      </span>
                    </td>
                    <td>
                      <span
                        className={styles.reasonTag}
                        data-health={node.health}
                      >
                        {node.reason}
                      </span>
                    </td>
                  </tr>
                ))}
                {!attention.length ? (
                  <tr>
                    <td colSpan={5} className={styles.tableEmpty}>
                      {t("cloud.overview.attention.empty")}
                    </td>
                  </tr>
                ) : null}
              </tbody>
            </table>
          </div>
        </section>

        <section className={styles.panel}>
          <div className={styles.panelHead}>
            <h2 className={styles.panelTitle}>
              {t("cloud.overview.events.title")}
            </h2>
            <span className={styles.softBadge}>
              {t("cloud.overview.events.badge")}
            </span>
          </div>
          <div className={styles.events}>
            {attention.slice(0, 4).map((node) => (
              <div key={node.id} className={styles.event}>
                <i className={styles.eventDot} data-health={node.health} />
                <div className={styles.eventBody}>
                  <div className={styles.eventTitle}>
                    <span>{node.reason}</span>
                    <span className={styles.eventTime}>
                      {sampledAt
                        ? formatServerHourMinute(sampledAt * 1000, timeZone)
                        : "—"}
                    </span>
                  </div>
                  <div className={styles.eventDesc}>
                    {t("cloud.overview.events.line", {
                      name: node.name,
                      cpu: node.cpu?.toFixed(0) ?? "—",
                      mem: node.mem?.toFixed(0) ?? "—",
                    })}
                  </div>
                </div>
              </div>
            ))}
            {!attention.length ? (
              <div className={styles.empty}>
                <ShieldAlert size={22} />
                <span>{t("cloud.overview.events.empty")}</span>
              </div>
            ) : null}
          </div>
        </section>
      </div>

      <div className={styles.footer}>
        <i className={styles.footerDot} />
        <span>
          {t("cloud.overview.footer.summary", {
            cores: summary.totalCores,
            total: summary.total,
          })}
        </span>
        <span className={styles.faint}>|</span>
        <span>
          {t("cloud.overview.footer.coverage", {
            online: summary.online,
            total: summary.total,
          })}
        </span>
        <span className={styles.footerRight}>
          <Cloud size={12} /> {t("cloud.overview.footer.source")}
        </span>
      </div>

      <NodeDetailDrawer
        node={drawerNode}
        onClose={() => setActiveNode(null)}
        onOpenFull={() => {
          if (!activeNode) return;
          const target = instances.find(
            (row) => `${row.region}:${row.instance_id}` === activeNode.id,
          );
          if (target) onSelectNode(target);
          setActiveNode(null);
        }}
      />
    </div>
  );
}
