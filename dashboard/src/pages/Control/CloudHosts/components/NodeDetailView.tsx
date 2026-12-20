import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  ArrowLeft,
  Check,
  Clock,
  Copy,
  Cpu,
  HardDrive,
  Info,
  MemoryStick,
  Network,
  Server,
  Shield,
  Sparkles,
} from "lucide-react";

import {
  ALERT_MIN,
  SERIES_COLOR,
  TONE,
  WARN_MIN,
  healthTone,
  levelTone,
} from "../theme";
import { useServerTimezone } from "../../../../hooks/useServerTimezone";
import styles from "./NodeDetailView.module.less";

export type DetailRange = "1h" | "24h" | "7d";

export type DetailInstance = {
  name: string;
  instance_id: string;
  region: string;
  zone: string;
  os_name: string;
  cpu: number;
  memory_gb: number;
  private_ips: string[];
  public_ips: string[];
  state: string;
};

type Point = { t: number; v: number };
type SeriesMap = Record<string, Point[] | undefined>;
type Row = { t: number } & Partial<Record<Key, number>>;

const RANGE_LABEL_KEY: Record<DetailRange, string> = {
  "1h": "cloud.detail.range1h",
  "24h": "cloud.detail.range24h",
  "7d": "cloud.detail.range7d",
};

const RANGE_SHORT_KEY: Record<DetailRange, string> = {
  "1h": "cloud.detail.rangeShort1h",
  "24h": "cloud.detail.rangeShort24h",
  "7d": "cloud.detail.rangeShort7d",
};

const RANGE_STEP: Record<DetailRange, number> = {
  "1h": 60,
  "24h": 300,
  "7d": 3600,
};

const RANGE_SECONDS: Record<DetailRange, number> = {
  "1h": 3600,
  "24h": 86400,
  "7d": 604800,
};

/** 理论采样点数（含首尾端点），与原型 ranges.count 一致。 */
const RANGE_EXPECTED: Record<DetailRange, number> = {
  "1h": 61,
  "24h": 289,
  "7d": 169,
};

/** 地域代码 → 中/英城市名（腾讯云地域名词，不随 UI 语言切换文件）。 */
const CITY_NAME: Record<string, { zh: string; en: string }> = {
  "ap-guangzhou": { zh: "广州", en: "Guangzhou" },
  "ap-shanghai": { zh: "上海", en: "Shanghai" },
  "ap-beijing": { zh: "北京", en: "Beijing" },
  "ap-chengdu": { zh: "成都", en: "Chengdu" },
  "ap-nanjing": { zh: "南京", en: "Nanjing" },
  "ap-chongqing": { zh: "重庆", en: "Chongqing" },
  "ap-shenzhen": { zh: "深圳", en: "Shenzhen" },
  "ap-hongkong": { zh: "香港", en: "Hong Kong" },
  "ap-taipei": { zh: "台北", en: "Taipei" },
  "ap-singapore": { zh: "新加坡", en: "Singapore" },
  "ap-tokyo": { zh: "东京", en: "Tokyo" },
  "ap-seoul": { zh: "首尔", en: "Seoul" },
  "ap-mumbai": { zh: "孟买", en: "Mumbai" },
  "ap-bangkok": { zh: "曼谷", en: "Bangkok" },
  "ap-jakarta": { zh: "雅加达", en: "Jakarta" },
  "ap-siliconvalley": { zh: "硅谷", en: "Silicon Valley" },
  "ap-frankfurt": { zh: "法兰克福", en: "Frankfurt" },
  "ap-moscow": { zh: "莫斯科", en: "Moscow" },
  "ap-toronto": { zh: "多伦多", en: "Toronto" },
  "na-ashburn": { zh: "弗吉尼亚", en: "Virginia" },
  "na-siliconvalley": { zh: "硅谷", en: "Silicon Valley" },
  "eu-frankfurt": { zh: "法兰克福", en: "Frankfurt" },
};

const META = {
  cpu: {
    labelKey: "cloud.detail.metricCpu",
    color: SERIES_COLOR.cpu,
    unit: "%",
  },
  mem: {
    labelKey: "cloud.detail.metricMem",
    color: SERIES_COLOR.mem,
    unit: "%",
  },
  load: {
    labelKey: "cloud.detail.metricLoad",
    color: SERIES_COLOR.load,
    unit: "",
  },
  disk_usage: {
    labelKey: "cloud.detail.metricDisk",
    color: SERIES_COLOR.cpu,
    unit: "%",
  },
  net_in: {
    labelKey: "cloud.detail.netIn",
    color: SERIES_COLOR.net_in,
    unit: "Mbps",
  },
  net_out: {
    labelKey: "cloud.detail.netOut",
    color: SERIES_COLOR.net_out,
    unit: "Mbps",
  },
} as const;

type Key = keyof typeof META;

const GROUPS: Record<string, Key[]> = {
  overview: ["cpu", "mem"],
  load: ["load"],
  network: ["net_in", "net_out"],
};

const GROUP_UNIT_KEY: Record<string, string> = {
  overview: "cloud.detail.unitOverview",
  load: "cloud.detail.unitLoad",
  network: "cloud.detail.unitNetwork",
};

const MAJOR_STEPS: Record<DetailRange, number[]> = {
  "1h": [300, 600, 900, 1800],
  "24h": [3600, 7200, 10800, 14400, 21600],
  "7d": [21600, 43200, 86400, 172800],
};

const MINOR_STEPS: Record<DetailRange, number[]> = {
  "1h": [60, 120, 300],
  "24h": [900, 1800, 3600],
  "7d": [7200, 21600, 43200],
};

function pickStep(span: number, maxCount: number, steps: number[]) {
  for (const step of steps) {
    if (span / step <= maxCount) return step;
  }
  return steps[steps.length - 1];
}

type AxisTick = {
  t: number;
  major: boolean;
  label: string;
  anchor: "start" | "middle" | "end";
};

/** 按整点对齐的时间刻度。1 小时视图每分钟一格、每 5 分钟标时间。 */
function buildAxisTicks(
  range: DetailRange,
  from: number,
  to: number,
  plotWidth: number,
  clockOf: (t: number) => string,
  monthDayOf: (t: number) => string,
): AxisTick[] {
  const span = Math.max(to - from, 1);
  const labelWidth = range === "1h" ? 46 : range === "7d" ? 44 : 54;
  const budget = Math.max(4, Math.floor(Math.max(plotWidth, 160) / labelWidth));
  const majorStep = pickStep(span, budget, MAJOR_STEPS[range]);
  const minorStep = Math.min(pickStep(span, 80, MINOR_STEPS[range]), majorStep);
  const startStamp = Math.round(from);
  const endStamp = Math.round(to);

  const ticks: AxisTick[] = [];
  const seen = new Set<number>();
  const push = (t: number, major: boolean) => {
    const stamp = Math.round(t);
    if (stamp < startStamp || stamp > endStamp || seen.has(stamp)) return;
    seen.add(stamp);
    ticks.push({ t: stamp, major, label: "", anchor: "middle" });
  };

  const firstMinor = Math.ceil(from / minorStep) * minorStep;
  for (let t = firstMinor; t <= to + 0.5; t += minorStep) {
    const stamp = Math.round(t);
    push(stamp, stamp % majorStep === 0);
  }
  push(from, true);
  push(to, true);
  ticks.sort((a, b) => a.t - b.t);

  const xOf = (t: number) => ((t - from) / span) * plotWidth;
  const gap = range === "7d" ? 36 : labelWidth * 0.86;
  const kept = new Set<number>([startStamp, endStamp]);
  for (const tick of ticks) {
    if (!tick.major || kept.has(tick.t)) continue;
    const x = xOf(tick.t);
    const crowded = [...kept].some((other) => Math.abs(xOf(other) - x) < gap);
    if (!crowded) kept.add(tick.t);
  }

  let lastDate = "";
  return ticks.map((tick) => {
    const md = monthDayOf(tick.t);
    const show = kept.has(tick.t);
    const withDate = show && range !== "1h" && md !== lastDate;
    if (show) lastDate = md;
    const hm = clockOf(tick.t);
    let label = "";
    if (show) {
      if (range === "1h") label = hm;
      else if (range === "7d" && majorStep >= 86400) label = md;
      else label = withDate ? `${md} ${hm}` : hm;
    }
    return {
      ...tick,
      major: show,
      label,
      anchor:
        tick.t === startStamp
          ? "start"
          : tick.t === endStamp
          ? "end"
          : "middle",
    };
  });
}

const fmt = (value: number | null, digits = 1) =>
  value === null || !Number.isFinite(value) ? "—" : value.toFixed(digits);

const pct = (value: number | null) =>
  value === null ? "—" : `${value.toFixed(1)}%`;

function statsOf(points: Point[] | undefined) {
  const values = (points ?? []).map((point) => point.v).filter(Number.isFinite);
  if (!values.length) {
    return { latest: null, avg: null, peak: null, min: null, count: 0 };
  }
  return {
    latest: values[values.length - 1],
    avg: values.reduce((sum, value) => sum + value, 0) / values.length,
    peak: Math.max(...values),
    min: Math.min(...values),
    count: values.length,
  };
}

const ringStroke = 7;
const ringRadius = 33;
const ringCircumference = 2 * Math.PI * ringRadius;

export default function NodeDetailView({
  instance,
  series,
  loading,
  refreshing,
  range,
  onRangeChange,
  onBack,
}: {
  instance: DetailInstance;
  series: SeriesMap;
  loading: boolean;
  /** 屏上已有数据、后台正在拉新点（stale-while-revalidate） */
  refreshing?: boolean;
  range: DetailRange;
  onRangeChange: (value: DetailRange) => void;
  onBack: () => void;
}) {
  const { t, i18n } = useTranslation();
  const timeZone = useServerTimezone();
  const [group, setGroup] = useState<keyof typeof GROUPS>("overview");
  const [hidden, setHidden] = useState<Key[]>([]);
  const [hover, setHover] = useState<number | null>(null);
  const [copied, setCopied] = useState<"ip" | "id" | null>(null);
  const [width, setWidth] = useState(800);
  const [plotHeight, setPlotHeight] = useState(260);
  const plotRef = useRef<HTMLDivElement>(null);

  const clock = useCallback(
    (t: number, withSeconds = false) =>
      new Date(t * 1000).toLocaleTimeString(undefined, {
        hour12: false,
        hour: "2-digit",
        minute: "2-digit",
        ...(withSeconds ? { second: "2-digit" } : {}),
        timeZone,
      }),
    [timeZone],
  );

  const monthDay = useCallback(
    (t: number) => {
      const parts = new Intl.DateTimeFormat("en-CA", {
        timeZone,
        month: "2-digit",
        day: "2-digit",
      }).formatToParts(new Date(t * 1000));
      const month = Number(parts.find((p) => p.type === "month")?.value ?? 1);
      const day = Number(parts.find((p) => p.type === "day")?.value ?? 1);
      return `${month}/${day}`;
    },
    [timeZone],
  );

  const dateTime = (t: number) => `${monthDay(t)} ${clock(t)}`;

  useEffect(() => {
    const element = plotRef.current;
    if (!element) return undefined;
    const observer = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (!rect) return;
      setWidth(Math.max(300, Math.round(rect.width)));
      setPlotHeight(Math.max(220, Math.round(rect.height)));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const rows = useMemo<Row[]>(() => {
    const map = new Map<number, Row>();
    (Object.keys(META) as Key[]).forEach((key) => {
      for (const point of series[key] ?? []) {
        if (!Number.isFinite(point.v)) continue;
        const row = map.get(point.t) ?? { t: point.t };
        row[key] = point.v;
        map.set(point.t, row);
      }
    });
    return [...map.values()].sort((a, b) => a.t - b.t);
  }, [series]);

  const stats = useMemo(
    () =>
      Object.fromEntries(
        (Object.keys(META) as Key[]).map((key) => [key, statsOf(series[key])]),
      ) as Record<Key, ReturnType<typeof statsOf>>,
    [series],
  );

  const cores = instance.cpu || 1;
  const perCore = stats.load.latest === null ? null : stats.load.latest / cores;
  const cityOf =
    CITY_NAME[instance.region]?.[
      i18n.language.startsWith("zh") ? "zh" : "en"
    ] ?? instance.region;
  const zoneNo = instance.zone ? instance.zone.split("-").pop() ?? "" : "";
  const privateIp = instance.private_ips[0] || "";

  const copyText = async (value: string, which: "ip" | "id") => {
    if (!value) return;
    try {
      await navigator.clipboard.writeText(value);
      setCopied(which);
      window.setTimeout(() => setCopied(null), 1600);
    } catch {
      /* 剪贴板不可用时忽略 */
    }
  };

  const status = useMemo(() => {
    if (instance.state === "STOPPED") return "offline" as const;
    if (stats.cpu.latest === null && stats.mem.latest === null)
      return "offline" as const;
    const peak = Math.max(
      stats.cpu.latest ?? 0,
      stats.mem.latest ?? 0,
      stats.disk_usage.latest ?? 0,
    );
    if (peak >= ALERT_MIN) return "critical" as const;
    if (peak >= WARN_MIN) return "warning" as const;
    return "healthy" as const;
  }, [instance.state, stats]);

  const statusText =
    status === "offline"
      ? t("cloud.detail.statusOffline")
      : status === "critical"
      ? t("cloud.detail.statusCritical")
      : status === "warning"
      ? t("cloud.detail.statusWarning")
      : t("cloud.detail.statusHealthy");
  const peakMeanLabel =
    range === "1h" ? t("cloud.detail.avgRange") : t("cloud.detail.avgPeak");
  const peakMeanTitle =
    range === "1h"
      ? t("cloud.detail.peakMeanTitle1h")
      : t("cloud.detail.peakMeanTitle");
  const statusTone = healthTone(status);

  const loadTone =
    perCore === null
      ? TONE.offline
      : perCore >= 1
      ? TONE.alert
      : perCore >= 0.7
      ? TONE.normal
      : TONE.good;

  const sampleEnd = rows.length ? rows[rows.length - 1].t : null;

  const windowRows = rows;
  const activeKeys = GROUPS[group].filter((key) => !hidden.includes(key));

  const expected = RANGE_EXPECTED[range];

  const geometry = useMemo(() => {
    const height = plotHeight;
    const left = 43;
    const right = width - 15;
    const top = 18;
    const bottom = height - 14;
    let ceiling = 100;
    if (group !== "overview") {
      const values = windowRows.flatMap((row) =>
        activeKeys.map((key) => row[key] ?? 0),
      );
      const max = Math.max(group === "load" ? cores : 1, ...values) * 1.15;
      const scale = 10 ** Math.floor(Math.log10(max || 1));
      ceiling = (Math.ceil((max / scale) * 2) / 2) * scale;
    }
    return { width, height, left, right, top, bottom, ceiling };
  }, [width, plotHeight, group, windowRows, activeKeys, cores]);

  // 横轴始终是所选窗口。新机器只有几个点时，点会落在右侧真实时间上，而不是被拉成一条假的全段曲线。
  const axisTo = sampleEnd ?? Math.floor(Date.now() / 1000);
  const axisFrom = axisTo - RANGE_SECONDS[range];
  const dataSpan = rows.length > 1 ? rows[rows.length - 1].t - rows[0].t : 0;

  const axisTicks = useMemo(
    () =>
      buildAxisTicks(
        range,
        axisFrom,
        axisTo,
        Math.max(1, geometry.right - geometry.left),
        clock,
        monthDay,
      ),
    [range, axisFrom, axisTo, geometry.right, geometry.left, clock, monthDay],
  );

  const plotSpan = Math.max(axisTo - axisFrom, 1);
  const xOf = (t: number) =>
    axisTo <= axisFrom
      ? geometry.right
      : geometry.left +
        ((t - axisFrom) / plotSpan) * (geometry.right - geometry.left);

  const refLine =
    group === "overview" || group === "load"
      ? {
          value: group === "overview" ? 80 : cores,
          label:
            group === "overview"
              ? t("cloud.detail.refLinePct")
              : t("cloud.detail.refLineCores", { cores }),
          width: group === "overview" ? 76 : 87,
        }
      : null;

  const toggleSeries = (key: Key) => {
    if (!GROUPS[group].includes(key)) return;
    const shown = GROUPS[group].filter((item) => !hidden.includes(item));
    if (shown.length <= 1 && !hidden.includes(key)) return;
    setHidden((prev) =>
      prev.includes(key) ? prev.filter((item) => item !== key) : [...prev, key],
    );
  };

  const pointed = hover !== null ? windowRows[hover] : null;

  const hoverX = pointed ? xOf(pointed.t) : null;

  const tooltipLeft = useMemo(() => {
    if (hoverX === null) return 0;
    return Math.min(Math.max(hoverX + 12, 5), Math.max(5, width - 190));
  }, [hoverX, width]);

  const sparkPoints = (key: Key, ceiling: number) => {
    const points = series[key] ?? [];
    if (!points.length) return "";
    return points
      .map((point, index) => {
        const x = (index / Math.max(points.length - 1, 1)) * 220;
        const y = 28 - (point.v / ceiling) * 25;
        return `${index ? "L" : "M"}${x.toFixed(2)} ${y.toFixed(2)}`;
      })
      .join(" ");
  };

  const networkCeiling =
    Math.max(
      1,
      ...(series.net_in ?? []).map((point) => point.v),
      ...(series.net_out ?? []).map((point) => point.v),
    ) * 1.1;

  const ringState = (key: Key) => {
    const value = stats[key].latest;
    const numeric = value ?? 0;
    const valid = value !== null && Number.isFinite(value);
    const tone = levelTone(valid ? numeric : null);
    return { value, numeric, valid, tone };
  };

  const ringBlock = (key: Key, caption: string) => {
    const { value, numeric, valid, tone } = ringState(key);
    const ratio = valid ? Math.max(0, Math.min(100, numeric)) / 100 : 0;
    const occupied = ringCircumference * ratio;
    const rounded = valid && occupied > ringStroke && ratio < 1;
    const dash = rounded ? occupied - ringStroke : occupied;
    const capAngle = rounded ? (ringStroke / 2 / ringCircumference) * 360 : 0;

    return (
      <>
        <div
          className={`${styles.resourceRing} ${
            valid ? "" : styles.ringMissing
          }`}
          style={
            {
              "--ring-color": tone.stroke,
              "--ring-track": tone.track,
            } as CSSProperties
          }
        >
          <svg viewBox="0 0 80 80" aria-hidden="true">
            <circle
              className={styles.ringTrack}
              cx="40"
              cy="40"
              r={ringRadius}
              fill="none"
              strokeWidth={ringStroke}
            />
            <circle
              className={styles.ringProgress}
              cx="40"
              cy="40"
              r={ringRadius}
              fill="none"
              strokeWidth={ringStroke}
              strokeLinecap={rounded ? "round" : "butt"}
              strokeDasharray={`${dash.toFixed(3)} ${(
                ringCircumference - dash
              ).toFixed(3)}`}
              transform={`rotate(${(-90 + capAngle).toFixed(3)} 40 40)`}
              style={{ opacity: valid && ratio > 0 ? 1 : 0 }}
            />
          </svg>
          <div className={styles.ringCenter}>
            <span className={styles.kpiNumber}>{fmt(value)}</span>
            <span className={styles.kpiUnit}>%</span>
          </div>
        </div>
        <div className={styles.resourceSide}>
          <span className={styles.ringState} data-tone={tone.key}>
            {tone.label}
          </span>
          <p className={styles.kpiCaption}>{caption}</p>
        </div>
      </>
    );
  };

  const observations = useMemo(() => {
    if (status === "offline") {
      return [
        [
          t("cloud.detail.obsStatusTitle"),
          t("cloud.detail.obsStatusText"),
          "#a0aabb",
        ],
        [
          t("cloud.detail.obsMissingTitle"),
          t("cloud.detail.obsMissingText"),
          "#a0aabb",
        ],
        [
          t("cloud.detail.obsConfigTitle"),
          t("cloud.detail.obsConfigText", {
            cores,
            mem: instance.memory_gb,
          }),
          "#a0aabb",
        ],
      ] as const;
    }
    return [
      [
        t("cloud.detail.obsCpuPeakTitle"),
        (stats.cpu.peak ?? 0) >= 80
          ? t("cloud.detail.obsCpuPeakHit", { value: pct(stats.cpu.peak) })
          : t("cloud.detail.obsCpuPeakMiss", { value: pct(stats.cpu.peak) }),
        (stats.cpu.peak ?? 0) >= 80 ? TONE.alert.stroke : TONE.good.stroke,
      ],
      [
        t("cloud.detail.obsMemSwingTitle"),
        t("cloud.detail.obsMemSwingText", {
          delta: fmt((stats.mem.peak ?? 0) - (stats.mem.min ?? 0)),
          avg: pct(stats.mem.avg),
        }),
        TONE.normal.stroke,
      ],
      [
        t("cloud.detail.obsHealthTitle"),
        t("cloud.detail.obsHealthText", {
          status: statusText,
          peak: pct(
            Math.max(
              stats.cpu.latest ?? 0,
              stats.mem.latest ?? 0,
              stats.disk_usage.latest ?? 0,
            ),
          ),
        }),
        levelTone(
          Math.max(
            stats.cpu.latest ?? 0,
            stats.mem.latest ?? 0,
            stats.disk_usage.latest ?? 0,
          ),
        ).stroke,
      ],
    ] as const;
  }, [status, statusText, stats, cores, instance.memory_gb, t]);

  const detailRows: Array<{ key: string; value: string; mono?: boolean }> = [
    { key: "cloud.detail.labelRegion", value: instance.region, mono: true },
    {
      key: "cloud.detail.labelZone",
      value: zoneNo ? `${cityOf} ${zoneNo}` : "—",
    },
    {
      key: "cloud.detail.labelPrivateIp",
      value: privateIp || "—",
      mono: true,
    },
    {
      key: "cloud.detail.labelPublicIp",
      value: instance.public_ips[0] || t("cloud.detail.notConfigured"),
    },
    { key: "cloud.detail.labelOs", value: instance.os_name || "—" },
    {
      key: "cloud.detail.labelSpec",
      value: `${cores}c / ${instance.memory_gb} GiB`,
    },
  ];

  const diskUsage = stats.disk_usage.latest;

  return (
    <div className={styles.page}>
      <section className={styles.identity}>
        <div className={styles.identityTop}>
          <div className={styles.breadcrumb}>
            <span>{t("cloud.detail.breadcrumbCloud")}</span>
            <span className={styles.slash}>/</span>
            <span>{t("cloud.detail.breadcrumbMonitor")}</span>
          </div>
          <button type="button" className={styles.backLink} onClick={onBack}>
            <ArrowLeft size={13} />
            {t("cloud.detail.backToOverview")}
          </button>
        </div>

        <div className={styles.identityRow}>
          <div>
            <div className={styles.identityName}>
              <span className={styles.titleIcon}>
                <Server size={20} />
              </span>
              <h1 className={styles.title}>{instance.name}</h1>
              <span className={styles.badge} data-tone={statusTone.key}>
                <i className={styles.dot} />
                {statusText}
              </span>
            </div>
            <div className={styles.identityMeta}>
              <div className={styles.identityLine}>
                <button
                  type="button"
                  className={`${styles.ipCopy} ${styles.mono}`}
                  onClick={() => void copyText(privateIp, "ip")}
                  title={t("cloud.detail.copyPrivateIp", {
                    ip: privateIp || "—",
                  })}
                >
                  <span>{privateIp || "—"}</span>
                  {copied === "ip" ? <Check size={12} /> : <Copy size={12} />}
                </button>
                <span className={styles.sep}>·</span>
                <button
                  type="button"
                  className={`${styles.ipCopy} ${styles.mono}`}
                  onClick={() => void copyText(instance.instance_id, "id")}
                  title={t("cloud.detail.copyInstanceId", {
                    id: instance.instance_id,
                  })}
                >
                  <span>{instance.instance_id}</span>
                  {copied === "id" ? <Check size={12} /> : <Copy size={12} />}
                </button>
              </div>
              <div className={styles.identityLine}>
                <span>
                  {cityOf}
                  {zoneNo ? t("cloud.detail.zoneSuffix", { zone: zoneNo }) : ""}
                </span>
                {instance.os_name ? (
                  <>
                    <span className={styles.sep}>·</span>
                    <span className={styles.osName}>{instance.os_name}</span>
                  </>
                ) : null}
                <span className={styles.specChip}>{cores} vCPU</span>
                <span className={styles.specChip}>
                  {instance.memory_gb} GiB
                </span>
              </div>
            </div>
          </div>

          <div className={styles.identityTools}>
            <span
              className={styles.sampleIndicator}
              data-paused={status === "offline" ? "true" : "false"}
            >
              <i className={styles.dot} />
              {status === "offline"
                ? t("cloud.detail.sampleOffline")
                : loading
                ? t("cloud.detail.sampleCollecting")
                : refreshing
                ? t("cloud.detail.sampleRefreshing")
                : t("cloud.detail.sampleLive")}
            </span>
            <div className={styles.segmented}>
              {(["1h", "24h", "7d"] as DetailRange[]).map((key) => (
                <button
                  key={key}
                  type="button"
                  className={key === range ? styles.segActive : ""}
                  onClick={() => onRangeChange(key)}
                >
                  {t(RANGE_SHORT_KEY[key])}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>

      <div className={styles.summaryBand} data-tone={statusTone.key}>
        <Shield size={15} />
        <strong>
          {status === "offline"
            ? t("cloud.detail.summaryOfflineTitle")
            : status === "critical"
            ? t("cloud.detail.summaryCriticalTitle")
            : status === "warning"
            ? t("cloud.detail.summaryWarningTitle")
            : t("cloud.detail.summaryHealthyTitle")}
        </strong>
        <span className={styles.summaryDivider}>/</span>
        <span>
          {status === "offline"
            ? t("cloud.detail.summaryOfflineText")
            : status === "critical"
            ? t("cloud.detail.summaryCriticalText")
            : status === "warning"
            ? t("cloud.detail.summaryWarningText")
            : t("cloud.detail.summaryHealthyText")}
        </span>
        <span className={styles.summaryDivider}>·</span>
        <span>{t("cloud.detail.sampleEvery", { sec: RANGE_STEP[range] })}</span>
        <span className={styles.summaryTime}>
          {t("cloud.detail.sampleWord")}{" "}
          <span className={styles.mono}>
            {sampleEnd ? clock(sampleEnd, true) : "—"}
          </span>
        </span>
        <span className={styles.summaryDivider}>·</span>
        <span
          className={styles.summaryHint}
          title={t("cloud.detail.sampleHintTitle")}
        >
          {refreshing
            ? t("cloud.detail.pullingLatest")
            : t("cloud.detail.sampleHint")}
        </span>
      </div>

      <section className={styles.kpiGrid}>
        <article
          className={`${styles.kpi} ${styles.resourceCard} ${styles.cpuCard}`}
        >
          <div className={styles.kpiHead}>
            <span>{t("cloud.detail.cpuUsage")}</span>
            <Cpu size={15} />
          </div>
          <div className={styles.resourceBody}>
            {ringBlock(
              "cpu",
              status === "offline"
                ? t("cloud.detail.cpuCaptionMissing", { cores })
                : t("cloud.detail.cpuCaption", { cores }),
            )}
          </div>
          <div className={styles.kpiStatRow}>
            <span title={peakMeanTitle}>
              {peakMeanLabel}{" "}
              <strong className={styles.mono}>{pct(stats.cpu.avg)}</strong>
            </span>
            <span>
              {t("cloud.detail.peak")}{" "}
              <strong className={styles.mono}>{pct(stats.cpu.peak)}</strong>
            </span>
          </div>
          <div className={styles.kpiUpdate}>
            <i className={styles.dot} />
            {sampleEnd
              ? t("cloud.detail.latestSample", {
                  time: clock(sampleEnd, true),
                })
              : t("cloud.detail.noSample")}
          </div>
        </article>

        <article
          className={`${styles.kpi} ${styles.resourceCard} ${styles.memoryCard}`}
        >
          <div className={styles.kpiHead}>
            <span>{t("cloud.detail.memUsage")}</span>
            <MemoryStick size={15} />
          </div>
          <div className={styles.resourceBody}>
            {ringBlock(
              "mem",
              stats.mem.latest === null
                ? t("cloud.detail.memCaptionMissing", {
                    mem: instance.memory_gb,
                  })
                : `${fmt((instance.memory_gb * stats.mem.latest) / 100)} / ${
                    instance.memory_gb
                  } GiB`,
            )}
          </div>
          <div className={styles.kpiStatRow}>
            <span>
              {t("cloud.detail.avgRange")}{" "}
              <strong className={styles.mono}>{pct(stats.mem.avg)}</strong>
            </span>
            <span>
              {t("cloud.detail.peak")}{" "}
              <strong className={styles.mono}>{pct(stats.mem.peak)}</strong>
            </span>
          </div>
          <div className={styles.kpiUpdate}>
            <i className={styles.dot} />
            {sampleEnd
              ? t("cloud.detail.latestSample", {
                  time: clock(sampleEnd, true),
                })
              : t("cloud.detail.noSample")}
          </div>
        </article>

        <article
          className={`${styles.kpi} ${styles.resourceCard} ${styles.diskCard}`}
        >
          <div className={styles.kpiHead}>
            <span>{t("cloud.detail.diskUsage")}</span>
            <HardDrive size={15} />
          </div>
          <div className={styles.resourceBody}>
            {ringBlock(
              "disk_usage",
              diskUsage === null
                ? t("cloud.detail.diskCaptionMissing")
                : t("cloud.detail.diskCaption", { value: pct(diskUsage) }),
            )}
          </div>
          <div className={styles.kpiStatRow}>
            <span
              title={
                range === "1h"
                  ? t("cloud.detail.diskPeakMeanTitle")
                  : peakMeanTitle
              }
            >
              {peakMeanLabel}{" "}
              <strong className={styles.mono}>
                {pct(stats.disk_usage.avg)}
              </strong>
            </span>
            <span>
              {t("cloud.detail.peak")}{" "}
              <strong className={styles.mono}>
                {pct(stats.disk_usage.peak)}
              </strong>
            </span>
          </div>
          <div className={styles.kpiUpdate}>
            <i className={styles.dot} />
            {sampleEnd
              ? t("cloud.detail.latestSample", {
                  time: clock(sampleEnd, true),
                })
              : t("cloud.detail.noSample")}
          </div>
        </article>

        <article className={`${styles.kpi} ${styles.networkCard}`}>
          <div className={styles.kpiHead}>
            <span>{t("cloud.detail.networkThroughput")}</span>
            <Network size={15} />
          </div>
          <div className={styles.networkMain}>
            <div>
              <span className={styles.networkNumber}>
                {fmt(stats.net_in.latest)}
              </span>
              <div className={styles.networkDirection}>
                ↓ {t("cloud.detail.netIn")}{" "}
                <span className={styles.kpiUnit}>Mbps</span>
              </div>
            </div>
            <div>
              <span className={styles.networkNumber}>
                {fmt(stats.net_out.latest)}
              </span>
              <div className={styles.networkDirection}>
                ↑ {t("cloud.detail.netOut")}{" "}
                <span className={styles.kpiUnit}>Mbps</span>
              </div>
            </div>
          </div>
          <svg
            className={styles.kpiSpark}
            viewBox="0 0 220 30"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            {series.net_in && series.net_in.length > 1 ? (
              <path
                d={`${sparkPoints("net_in", networkCeiling)} L220 30 L0 30Z`}
                fill={META.net_in.color}
                opacity="0.055"
              />
            ) : null}
            {series.net_in?.length ? (
              <path
                d={sparkPoints("net_in", networkCeiling)}
                fill="none"
                stroke={META.net_in.color}
                strokeWidth="1.65"
              />
            ) : null}
            {series.net_out && series.net_out.length > 1 ? (
              <path
                d={`${sparkPoints("net_out", networkCeiling)} L220 30 L0 30Z`}
                fill={META.net_out.color}
                opacity="0.055"
              />
            ) : null}
            {series.net_out?.length ? (
              <path
                d={sparkPoints("net_out", networkCeiling)}
                fill="none"
                stroke={META.net_out.color}
                strokeWidth="1.65"
              />
            ) : null}
          </svg>
          <div className={styles.kpiStatRow}>
            <span>
              {t("cloud.detail.netInPeak")}{" "}
              <strong className={styles.mono}>{fmt(stats.net_in.peak)}</strong>
            </span>
            <span>
              {t("cloud.detail.netOutPeak")}{" "}
              <strong className={styles.mono}>{fmt(stats.net_out.peak)}</strong>
            </span>
          </div>
          <div className={styles.kpiUpdate}>
            <i className={styles.dot} />
            {sampleEnd
              ? t("cloud.detail.latestSample", {
                  time: clock(sampleEnd, true),
                })
              : t("cloud.detail.noSample")}
          </div>
        </article>
      </section>

      <div className={styles.analysisGrid}>
        <section className={`${styles.panel} ${styles.trendPanel}`}>
          <div className={styles.panelHead}>
            <div>
              <h2 className={styles.panelTitle}>
                {t("cloud.detail.trendTitle")}
              </h2>
              <p className={styles.panelSubtitle}>
                {t("cloud.detail.trendSubtitle", {
                  range: t(RANGE_LABEL_KEY[range]),
                  sec: RANGE_STEP[range],
                })}
              </p>
            </div>
            <div className={styles.trendTools}>
              <div className={styles.segmented}>
                {(
                  [
                    ["overview", "cloud.trendGroupOverview"],
                    ["load", "cloud.trendGroupLoad"],
                    ["network", "cloud.trendGroupNetwork"],
                  ] as const
                ).map(([key, labelKey]) => (
                  <button
                    key={key}
                    type="button"
                    className={group === key ? styles.segActive : ""}
                    onClick={() => setGroup(key)}
                  >
                    {t(labelKey)}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className={styles.legendRow}>
            {GROUPS[group].map((key) => {
              const isHidden = hidden.includes(key);
              return (
                <button
                  key={key}
                  type="button"
                  className={`${styles.legendBtn} ${
                    isHidden ? styles.legendHidden : ""
                  }`}
                  onClick={() => toggleSeries(key)}
                  style={{ "--series-color": META[key].color } as CSSProperties}
                >
                  <i className={styles.lineMark} />
                  {t(META[key].labelKey)}
                  <strong>
                    {META[key].unit
                      ? `${fmt(stats[key].latest, key === "load" ? 2 : 1)} ${
                          META[key].unit
                        }`
                      : fmt(stats[key].latest, 2)}
                  </strong>
                </button>
              );
            })}
          </div>

          <div className={styles.chartUnit}>
            <span>{t(GROUP_UNIT_KEY[group])}</span>
          </div>

          <div className={styles.chartWrap}>
            <div className={styles.plotSlot} ref={plotRef}>
              <svg
                className={styles.trendSvg}
                viewBox={`0 0 ${geometry.width} ${geometry.height}`}
                preserveAspectRatio="none"
                role="img"
                aria-label={t("cloud.detail.trendTitle")}
                onPointerMove={(event) => {
                  if (!windowRows.length) return;
                  const rect = event.currentTarget.getBoundingClientRect();
                  const x =
                    ((event.clientX - rect.left) /
                      (rect.width || geometry.width)) *
                    geometry.width;
                  if (x < geometry.left || x > geometry.right) {
                    setHover(null);
                    return;
                  }
                  const ratio =
                    (x - geometry.left) / (geometry.right - geometry.left);
                  const stamp = axisFrom + ratio * plotSpan;
                  let nearest = 0;
                  let best = Number.POSITIVE_INFINITY;
                  windowRows.forEach((row, index) => {
                    const distance = Math.abs(row.t - stamp);
                    if (distance < best) {
                      best = distance;
                      nearest = index;
                    }
                  });
                  setHover(nearest);
                }}
                onPointerLeave={() => setHover(null)}
              >
                <defs>
                  {activeKeys.map((key) => (
                    <linearGradient
                      key={key}
                      id={`detail-fill-${key}`}
                      x1="0"
                      y1="0"
                      x2="0"
                      y2="1"
                    >
                      <stop stopColor={META[key].color} stopOpacity="0.12" />
                      <stop
                        offset="1"
                        stopColor={META[key].color}
                        stopOpacity="0"
                      />
                    </linearGradient>
                  ))}
                </defs>

                {[0, 25, 50, 75, 100].map((step) => {
                  const value = (geometry.ceiling * step) / 100;
                  const y =
                    geometry.bottom -
                    (value / geometry.ceiling) *
                      (geometry.bottom - geometry.top);
                  return (
                    <g key={step}>
                      <line
                        x1={geometry.left}
                        y1={y}
                        x2={geometry.right}
                        y2={y}
                        stroke="#edf0f4"
                        strokeDasharray="3 4"
                      />
                      <text
                        x={geometry.left - 10}
                        y={y + 4}
                        textAnchor="end"
                        fill="#727b8b"
                        fontSize="11"
                      >
                        {group === "overview"
                          ? Math.round(value)
                          : value < 1
                          ? value.toFixed(2)
                          : value.toFixed(1)}
                      </text>
                    </g>
                  );
                })}

                {refLine ? (
                  <g>
                    <line
                      x1={geometry.left}
                      y1={
                        geometry.bottom -
                        (refLine.value / geometry.ceiling) *
                          (geometry.bottom - geometry.top)
                      }
                      x2={geometry.right}
                      y2={
                        geometry.bottom -
                        (refLine.value / geometry.ceiling) *
                          (geometry.bottom - geometry.top)
                      }
                      stroke="#d99179"
                      strokeOpacity="0.65"
                      strokeDasharray="5 4"
                    />
                    <rect
                      x={geometry.right - refLine.width}
                      y={
                        geometry.bottom -
                        (refLine.value / geometry.ceiling) *
                          (geometry.bottom - geometry.top) -
                        16
                      }
                      width={refLine.width}
                      height="15"
                      fill="#fff"
                      opacity="0.9"
                    />
                    <text
                      x={geometry.right}
                      y={
                        geometry.bottom -
                        (refLine.value / geometry.ceiling) *
                          (geometry.bottom - geometry.top) -
                        5
                      }
                      textAnchor="end"
                      fill="#b77b66"
                      fontSize="11"
                    >
                      {refLine.label}
                    </text>
                  </g>
                ) : null}

                {axisTicks.map((tick) => {
                  if (!tick.major || tick.anchor !== "middle") return null;
                  const x = xOf(tick.t);
                  return (
                    <line
                      key={`grid-${tick.t}`}
                      x1={x}
                      y1={geometry.top}
                      x2={x}
                      y2={geometry.bottom}
                      stroke="#f3f5f8"
                    />
                  );
                })}

                {[...activeKeys].reverse().map((key) => {
                  const valid = windowRows.filter(
                    (row) => typeof row[key] === "number",
                  );
                  if (!valid.length) return null;
                  const path = valid
                    .map((row, index) => {
                      const x = xOf(row.t);
                      const y =
                        geometry.bottom -
                        ((row[key] as number) / geometry.ceiling) *
                          (geometry.bottom - geometry.top);
                      return `${index ? "L" : "M"}${x.toFixed(2)} ${y.toFixed(
                        2,
                      )}`;
                    })
                    .join(" ");
                  const lastRow = valid[valid.length - 1];
                  const last = lastRow[key] as number;
                  const lastX = xOf(lastRow.t);
                  const lastY =
                    geometry.bottom -
                    (last / geometry.ceiling) *
                      (geometry.bottom - geometry.top);
                  return (
                    <g key={key}>
                      {valid.length > 1 ? (
                        <path
                          d={`${path} L${lastX.toFixed(2)} ${
                            geometry.bottom
                          } L${xOf(valid[0].t).toFixed(2)} ${geometry.bottom}Z`}
                          fill={`url(#detail-fill-${key})`}
                        />
                      ) : null}
                      <path
                        d={path}
                        fill="none"
                        stroke={META[key].color}
                        strokeWidth="1.8"
                        strokeLinejoin="round"
                        strokeLinecap="round"
                      />
                      <circle
                        cx={lastX}
                        cy={lastY}
                        r="3"
                        fill={META[key].color}
                        stroke="#fff"
                        strokeWidth="1.5"
                      />
                    </g>
                  );
                })}

                {hoverX !== null && pointed ? (
                  <g>
                    <line
                      x1={hoverX}
                      y1={geometry.top}
                      x2={hoverX}
                      y2={geometry.bottom}
                      stroke="#b7c1ce"
                      strokeDasharray="3 3"
                    />
                    {activeKeys.map((key) => {
                      const value = pointed[key];
                      if (typeof value !== "number") return null;
                      return (
                        <circle
                          key={key}
                          cx={hoverX}
                          cy={
                            geometry.bottom -
                            (value / geometry.ceiling) *
                              (geometry.bottom - geometry.top)
                          }
                          r="3.5"
                          fill={META[key].color}
                          stroke="#fff"
                          strokeWidth="1.7"
                        />
                      );
                    })}
                  </g>
                ) : null}
              </svg>

              {!windowRows.length && !loading ? (
                <div className={styles.chartEmpty}>
                  <Activity size={24} />
                  <span>
                    {status === "offline"
                      ? t("cloud.detail.chartEmptyOffline")
                      : t("cloud.detail.chartEmptyNoSamples", {
                          range: t(RANGE_LABEL_KEY[range]),
                        })}
                  </span>
                  <small>
                    {status === "offline"
                      ? t("cloud.detail.chartEmptyOfflineHint")
                      : t("cloud.detail.chartEmptyHint")}
                  </small>
                </div>
              ) : null}

              {windowRows.length &&
              (rows.length < 2 || dataSpan < RANGE_SECONDS[range] * 0.75) ? (
                <div className={styles.sparseNote}>
                  {rows.length < 2
                    ? t("cloud.detail.sparseSingle", {
                        range: t(RANGE_LABEL_KEY[range]),
                        time:
                          range === "1h"
                            ? clock(rows[0].t)
                            : dateTime(rows[0].t),
                      })
                    : t("cloud.detail.sparsePartial", {
                        points: rows.length,
                        span:
                          dataSpan < 3600
                            ? t("cloud.detail.durationMinutes", {
                                n: Math.max(1, Math.round(dataSpan / 60)),
                              })
                            : dataSpan < 86400
                            ? t("cloud.detail.durationHours", {
                                n: Math.max(1, Math.round(dataSpan / 3600)),
                              })
                            : t("cloud.detail.durationDays", {
                                n: Math.max(1, Math.round(dataSpan / 86400)),
                              }),
                        from:
                          range === "1h"
                            ? clock(rows[0].t)
                            : dateTime(rows[0].t),
                        to:
                          range === "1h"
                            ? clock(rows[rows.length - 1].t)
                            : dateTime(rows[rows.length - 1].t),
                      })}
                </div>
              ) : null}

              {hover !== null && pointed ? (
                <div
                  className={styles.chartTooltip}
                  style={{ left: tooltipLeft }}
                >
                  <div className={styles.tooltipTitle}>
                    {t("cloud.detail.tooltipLive", {
                      time: dateTime(pointed.t),
                    })}
                  </div>
                  {activeKeys.map((key) => (
                    <div key={key} className={styles.tooltipRow}>
                      <i
                        className={styles.dot}
                        style={{ color: META[key].color }}
                      />
                      {t(META[key].labelKey)}
                      <strong>
                        {typeof pointed[key] === "number"
                          ? `${fmt(
                              pointed[key] as number,
                              key === "load" ? 2 : 1,
                            )} ${META[key].unit}`
                          : "—"}
                      </strong>
                    </div>
                  ))}
                </div>
              ) : null}
            </div>
            {axisTicks.length ? (
              <div className={styles.timeAxis}>
                {axisTicks.map((tick) => (
                  <span
                    key={tick.t}
                    className={`${styles.timeTick} ${
                      tick.major ? styles.timeTickMajor : ""
                    }`}
                    style={{ left: xOf(tick.t) }}
                  >
                    {tick.label ? (
                      <span
                        className={styles.timeTickLabel}
                        data-anchor={tick.anchor}
                      >
                        {tick.label}
                      </span>
                    ) : null}
                  </span>
                ))}
              </div>
            ) : null}
          </div>
        </section>

        <aside className={styles.panel}>
          <div className={styles.panelHead}>
            <h2 className={styles.panelTitle}>
              {t("cloud.detail.nodeInfoPanel")}
            </h2>
            <Info size={15} />
          </div>

          <div
            className={styles.loadBlock}
            title={t("cloud.detail.loadTooltip")}
          >
            <div className={styles.loadTitle}>
              <span>{t("cloud.detail.metricLoad")}</span>
            </div>
            <div className={styles.loadMain}>
              <strong className={styles.loadNumber}>
                {fmt(stats.load.latest, 2)}
              </strong>
              <div className={styles.perCore}>
                <strong>{fmt(perCore, 2)}</strong>
                <span>{t("cloud.detail.perCoreLoad", { cores })}</span>
              </div>
            </div>
            <div className={styles.track}>
              <span
                style={{
                  width: `${
                    perCore === null
                      ? 0
                      : Math.min(100, Math.max(0, perCore * 100))
                  }%`,
                  background: loadTone.stroke,
                }}
              />
            </div>
            <div className={styles.loadCaption}>
              {perCore === null
                ? t("cloud.detail.loadOffline")
                : t("cloud.detail.loadCaption", {
                    perCore: fmt(perCore, 2),
                    load: fmt(stats.load.latest, 2),
                    cores,
                  })}
            </div>
          </div>

          <dl className={styles.nodeDetails}>
            {detailRows.map(({ key, value, mono }) => (
              <div key={key} className={styles.detailRow}>
                <dt>{t(key)}</dt>
                <dd className={mono ? styles.mono : ""}>{value}</dd>
              </div>
            ))}
          </dl>

          <div className={styles.infoSeparator} />

          <div className={styles.observations}>
            <h3>
              <Sparkles size={14} />
              {t("cloud.detail.observationsTitle")}
              <span className={styles.muted}>
                {t("cloud.detail.ruleBased")}
              </span>
            </h3>
            {observations.map(([title, text, color]) => (
              <div key={title} className={styles.observation}>
                <i className={styles.dot} style={{ color }} />
                <div>
                  <strong>{title}</strong>
                  <br />
                  {text}
                </div>
              </div>
            ))}
          </div>
        </aside>
      </div>

      <div className={styles.bottomGrid}>
        <section className={`${styles.panel} ${styles.miniPanel}`}>
          <div className={styles.miniHead}>
            <span>{t("cloud.detail.diskPanelTitle")}</span>
            <HardDrive size={14} />
          </div>
          <div className={styles.miniMain}>
            <strong>{diskUsage === null ? "—" : `${fmt(diskUsage)}%`}</strong>
            <span>
              {diskUsage === null
                ? t("cloud.detail.sampleOffline")
                : t("cloud.detail.diskRemaining", {
                    value: pct(100 - diskUsage),
                  })}
            </span>
          </div>
          <div className={styles.track}>
            <span
              style={{
                width: `${diskUsage === null ? 0 : Math.min(100, diskUsage)}%`,
                background: levelTone(diskUsage).stroke,
              }}
            />
          </div>
          <p className={styles.miniCaption}>
            {diskUsage === null
              ? t("cloud.detail.diskMissingNote")
              : t("cloud.detail.diskSampleNote")}
          </p>
        </section>

        <section className={`${styles.panel} ${styles.miniPanel}`}>
          <div className={styles.miniHead}>
            <span>{t("cloud.detail.samplingTitle")}</span>
            <Clock size={14} />
          </div>
          <div className={styles.miniMain}>
            <strong>
              {rows.length} / {expected}
            </strong>
            <span>
              {t("cloud.detail.samplePerPoint", { sec: RANGE_STEP[range] })}
            </span>
          </div>
          <p className={styles.miniCaption}>
            {status === "offline"
              ? t("cloud.detail.samplingOffline")
              : t("cloud.detail.samplingNote")}
          </p>
        </section>

        <section className={`${styles.panel} ${styles.miniPanel}`}>
          <div className={styles.miniHead}>
            <span>{t("cloud.detail.recentEventTitle")}</span>
            <span className={styles.badgeNeutral}>
              {t("cloud.detail.liveBadge")}
            </span>
          </div>
          <div className={styles.eventInline}>
            <i className={styles.dot} style={{ color: statusTone.stroke }} />
            <div>
              <strong>
                {status === "offline"
                  ? t("cloud.detail.eventOfflineTitle")
                  : status === "critical"
                  ? t("cloud.detail.eventCriticalTitle")
                  : status === "warning"
                  ? t("cloud.detail.eventWarningTitle")
                  : t("cloud.detail.eventHealthyTitle")}
              </strong>
              <p>
                {status === "offline"
                  ? t("cloud.detail.eventOfflineText")
                  : status === "critical"
                  ? t("cloud.detail.eventCriticalText")
                  : status === "warning"
                  ? t("cloud.detail.eventWarningText")
                  : t("cloud.detail.eventHealthyText")}
              </p>
              <time className={styles.mono}>
                {sampleEnd
                  ? t("cloud.detail.tooltipLive", {
                      time: dateTime(sampleEnd),
                    })
                  : "—"}
              </time>
            </div>
          </div>
        </section>
      </div>

      <footer className={styles.footer}>
        <i className={styles.dot} />
        <span>
          {t("cloud.detail.footerEndpoints", {
            range,
            total: rows.length,
          })}
        </span>
        <span className={styles.footerRight}>
          <Copy size={11} /> {t("cloud.detail.footerSource")}
        </span>
      </footer>
    </div>
  );
}
