import type { ReactNode } from "react";
import { cx } from "@/lib/cx";

export function StatTile({
  label,
  value,
  hint,
  icon,
  tone,
}: {
  label: ReactNode;
  value: ReactNode;
  hint?: ReactNode;
  icon?: ReactNode;
  tone?: "brand" | "success" | "warning" | "danger";
}) {
  return (
    <div className="hc-card hc-card--pad" style={{ display: "flex", gap: 12, alignItems: "flex-start" }}>
      {icon ? (
        <span
          className={cx("hc-empty__icon")}
          style={{
            width: 34,
            height: 34,
            borderRadius: "var(--hc-r-md)",
            background:
              tone === "brand"
                ? "var(--hc-brand-soft)"
                : tone === "success"
                  ? "var(--hc-success-soft)"
                  : tone === "warning"
                    ? "var(--hc-warning-soft)"
                    : tone === "danger"
                      ? "var(--hc-danger-soft)"
                      : "var(--hc-bg-inset)",
            color:
              tone === "brand"
                ? "var(--hc-brand-ink)"
                : tone === "success"
                  ? "var(--hc-success)"
                  : tone === "warning"
                    ? "var(--hc-warning)"
                    : tone === "danger"
                      ? "var(--hc-danger)"
                      : "var(--hc-text-3)",
          }}
        >
          {icon}
        </span>
      ) : null}
      <div style={{ minWidth: 0 }}>
        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>{label}</div>
        <div
          style={{
            fontSize: "var(--hc-fs-2xl)",
            fontWeight: "var(--hc-fw-semibold)",
            letterSpacing: "-0.02em",
            lineHeight: 1.2,
          }}
        >
          {value}
        </div>
        {hint ? (
          <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>{hint}</div>
        ) : null}
      </div>
    </div>
  );
}
