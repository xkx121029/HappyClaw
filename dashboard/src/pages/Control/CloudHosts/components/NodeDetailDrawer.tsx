import { X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useServerTimezone } from "../../../../hooks/useServerTimezone";
import { useFocusTrap } from "../../../../hooks/useFocusTrap";
import { formatServerHourMinute } from "../../../../utils/formatMessageTime";
import { ALERT_MIN, WARN_MIN, levelTone } from "../theme";
import styles from "./NodeDetailDrawer.module.less";

export type DrawerNode = {
  name: string;
  ip: string;
  regionName: string;
  regionId: string;
  index: number;
  total: number;
  status: "healthy" | "warning" | "critical" | "offline";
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

const STATUS_LABEL_KEY: Record<DrawerNode["status"], string> = {
  healthy: "cloud.nodeDetail.statusHealthy",
  warning: "cloud.nodeDetail.statusWarning",
  critical: "cloud.nodeDetail.statusCritical",
  offline: "cloud.nodeDetail.statusOffline",
};

const METRIC_ROWS: Array<{
  key: "cpu" | "mem" | "disk";
  labelKey: string | null;
  label: string;
}> = [
  { key: "cpu", labelKey: null, label: "CPU" },
  { key: "mem", labelKey: "cloud.nodeDetail.metricMem", label: "" },
  { key: "disk", labelKey: "cloud.nodeDetail.metricDisk", label: "" },
];

export default function NodeDetailDrawer({
  node,
  onClose,
  onOpenFull,
}: {
  node: DrawerNode | null;
  onClose: () => void;
  onOpenFull?: () => void;
}) {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  // Esc, focus containment and focus restore for this hand-rolled drawer.
  const trapRef = useFocusTrap<HTMLElement>(Boolean(node), onClose);

  if (!node) return null;

  const noteBody = (): string => {
    if (node.status === "offline") {
      return t(
        "cloud.nodeDetail.noteOffline",
        "该节点已停止，不把缺失采样当作 0 计入平均值。",
      );
    }
    if ((node.disk ?? 0) >= ALERT_MIN) {
      return t(
        "cloud.nodeDetail.noteDiskAlert",
        "磁盘占用已达到 80%，建议尽快清理空间或扩容。",
      );
    }
    if ((node.disk ?? 0) >= WARN_MIN) {
      return t(
        "cloud.nodeDetail.noteDiskWarn",
        "磁盘占用处于 60%–80%，建议关注剩余空间。",
      );
    }
    if (node.status === "critical") {
      return t(
        "cloud.nodeDetail.noteCritical",
        "该节点 CPU 或内存处于高负载区间，建议立即排查占用进程。",
      );
    }
    if (node.status === "warning") {
      return t(
        "cloud.nodeDetail.noteWarning",
        "该节点有指标接近阈值，可切换矩阵视图观察资源趋势。",
      );
    }
    return t("cloud.nodeDetail.noteHealthy", "该节点各项资源处于正常区间。");
  };

  const meta: Array<[string, string]> = [
    [t("cloud.nodeDetail.labelPrivateIp", "私网地址"), node.ip],
    [t("cloud.nodeDetail.labelRegionId", "地域标识"), node.regionId],
    [
      t("cloud.nodeDetail.labelSpec", "规格"),
      `${node.cores} vCPU / ${node.memoryGib} GiB`,
    ],
    [
      t("cloud.nodeDetail.labelNodeIndex", "节点编号"),
      `${String(node.index).padStart(2, "0")} / ${node.total}`,
    ],
    [t("cloud.nodeDetail.labelOs", "系统"), node.osName || "—"],
    [
      t("cloud.nodeDetail.labelSample", "采样状态"),
      node.status === "offline"
        ? t("cloud.nodeDetail.sampleOffline", "离线 · 无采样")
        : t("cloud.nodeDetail.sampleLive", "1 分钟粒度 · 实时"),
    ],
  ];

  return (
    <div className={styles.backdrop} role="presentation" onClick={onClose}>
      <section
        ref={trapRef}
        className={styles.drawer}
        role="dialog"
        aria-modal="true"
        aria-label={t("cloud.nodeDetail.ariaLabel", "{{name}} 节点详情", {
          name: node.name,
        })}
        tabIndex={-1}
        onClick={(event) => event.stopPropagation()}
      >
        <div className={styles.titlebar}>
          <div>
            <div className={styles.eyebrow}>
              {t("cloud.nodeDetail.eyebrow", "NODE INSPECTOR / 节点详情")}
            </div>
            <h2 className={styles.title}>{node.name}</h2>
          </div>
          <button
            type="button"
            className={styles.closeBtn}
            onClick={onClose}
            aria-label={t("cloud.nodeDetail.close", "关闭节点详情")}
          >
            <X size={16} />
          </button>
        </div>

        <span className={styles.badge}>
          <i className={styles.badgeDot} />
          {t("cloud.nodeDetail.badge", "实时采样 · 只读")}
        </span>

        <div className={styles.statusRow}>
          <span className={styles.statusBadge} data-status={node.status}>
            <i className={styles.statusDot} />
            {t(STATUS_LABEL_KEY[node.status])}
          </span>
          <span className={styles.statusRegion}>{node.regionName}</span>
        </div>

        <dl className={styles.metaGrid}>
          {meta.map(([label, value]) => (
            <div key={label}>
              <dt className={styles.metaLabel}>{label}</dt>
              <dd className={styles.metaValue}>{value}</dd>
            </div>
          ))}
        </dl>

        <div className={styles.resource}>
          <h3 className={styles.resourceTitle}>
            {t("cloud.nodeDetail.resourceTitle", "当前资源使用")}
          </h3>
          {METRIC_ROWS.map((row) => {
            const value = node[row.key];
            const tone = levelTone(value);
            return (
              <div key={row.key} className={styles.metric}>
                <div className={styles.metricLabel}>
                  <span>{row.labelKey ? t(row.labelKey) : row.label}</span>
                  <strong style={{ color: tone.ink }}>
                    {value === null ? "—" : `${value.toFixed(1)}%`}
                  </strong>
                </div>
                <div
                  className={styles.track}
                  style={{ background: tone.track }}
                >
                  <span
                    style={{
                      width: `${value === null ? 0 : Math.min(100, value)}%`,
                      background: tone.stroke,
                    }}
                  />
                </div>
              </div>
            );
          })}

          <div className={styles.networkRow}>
            <span>
              {t("cloud.nodeDetail.networkRow", "网络 · 入站 / 出站")}
            </span>
            <strong>
              {node.netIn === null || node.netOut === null
                ? "—"
                : `${node.netIn.toFixed(1)} / ${node.netOut.toFixed(1)} Mbps`}
            </strong>
          </div>
        </div>

        <div className={styles.note} data-status={node.status}>
          <strong>{node.reason}</strong>
          {noteBody()}
        </div>

        <p className={styles.help}>
          {t(
            "cloud.nodeDetail.help",
            "此视图展示该实例的实时采样指标。不会对服务器执行任何命令，也不发起重启、扩缩容或授权请求。",
          )}
        </p>

        <div className={styles.footer}>
          <span>
            {t("cloud.nodeDetail.footerEsc", "ESC 关闭 · 点击遮罩关闭")}
          </span>
          {onOpenFull ? (
            <button
              type="button"
              className={styles.fullBtn}
              onClick={onOpenFull}
            >
              {t("cloud.nodeDetail.openFull", "查看完整监控")}
            </button>
          ) : (
            <span>{formatServerHourMinute(new Date(), timeZone)}</span>
          )}
        </div>
      </section>
    </div>
  );
}
