import { useRef, type ReactNode } from "react";
import { cx } from "@/lib/cx";
import i18n from "@/i18n";

/* ---- tabs -------------------------------------------------------------- */
export interface TabItem {
  key: string;
  label: ReactNode;
  icon?: ReactNode;
  badge?: number;
}

export interface TabsProps {
  items: TabItem[];
  value: string;
  onChange: (key: string) => void;
  ariaLabel: string;
  className?: string;
}

export function Tabs({ items, value, onChange, ariaLabel, className }: TabsProps) {
  const listRef = useRef<HTMLDivElement>(null);

  const move = (delta: number) => {
    const index = items.findIndex((item) => item.key === value);
    if (index < 0) return;
    const next = (index + delta + items.length) % items.length;
    const key = items[next]?.key;
    if (key) onChange(key);
  };

  return (
    <div
      ref={listRef}
      className={cx("hc-tablist", className)}
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={(event) => {
        if (event.key === "ArrowRight") {
          event.preventDefault();
          move(1);
        } else if (event.key === "ArrowLeft") {
          event.preventDefault();
          move(-1);
        } else if (event.key === "Home") {
          event.preventDefault();
          const key = items[0]?.key;
          if (key) onChange(key);
        } else if (event.key === "End") {
          event.preventDefault();
          const key = items[items.length - 1]?.key;
          if (key) onChange(key);
        }
      }}
    >
      {items.map((item) => {
        const selected = item.key === value;
        return (
          <button
            key={item.key}
            type="button"
            role="tab"
            aria-selected={selected}
            tabIndex={selected ? 0 : -1}
            className="hc-tab"
            onClick={() => onChange(item.key)}
          >
            {item.icon}
            {item.label}
            {item.badge ? <span className="hc-badge">{item.badge}</span> : null}
          </button>
        );
      })}
    </div>
  );
}

/* ---- segmented --------------------------------------------------------- */
export interface SegmentedOption {
  value: string;
  label: ReactNode;
  icon?: ReactNode;
}

export interface SegmentedProps {
  options: SegmentedOption[];
  value: string;
  onChange: (value: string) => void;
  ariaLabel: string;
  className?: string;
}

export function Segmented({ options, value, onChange, ariaLabel, className }: SegmentedProps) {
  return (
    <div className={cx("hc-segmented", className)} role="group" aria-label={ariaLabel}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          className="hc-seg"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.icon}
          {option.label}
        </button>
      ))}
    </div>
  );
}

/* ---- tag / badge ------------------------------------------------------- */
export type Tone = "neutral" | "brand" | "success" | "warning" | "danger" | "info";

export function Tag({
  tone = "neutral",
  outline,
  children,
  className,
}: {
  tone?: Tone;
  outline?: boolean;
  children: ReactNode;
  className?: string;
}) {
  return (
    <span
      className={cx(
        "hc-tag",
        tone !== "neutral" && `hc-tag--${tone}`,
        outline && "hc-tag--outline",
        className,
      )}
    >
      {children}
    </span>
  );
}

export function Badge({ count, max = 99 }: { count: number; max?: number }) {
  if (count <= 0) return null;
  return <span className="hc-badge">{count > max ? `${max}+` : count}</span>;
}

export function Dot({ tone = "neutral", pulse }: { tone?: Tone; pulse?: boolean }) {
  return (
    <span
      className={cx("hc-dot", tone !== "neutral" && `hc-dot--${tone}`, pulse && "hc-dot--pulse")}
      aria-hidden="true"
    />
  );
}

/* ---- avatar ------------------------------------------------------------ */
const AVATAR_TONES = [
  "hsl(350 72% 62%)",
  "hsl(243 66% 61%)",
  "hsl(174 62% 40%)",
  "hsl(268 62% 62%)",
  "hsl(158 58% 40%)",
  "hsl(32 88% 50%)",
  "hsl(212 82% 56%)",
];

function hashIndex(value: string, length: number): number {
  let hash = 0;
  for (let i = 0; i < value.length; i += 1) {
    hash = (hash * 31 + value.charCodeAt(i)) >>> 0;
  }
  return hash % length;
}

export interface AvatarProps {
  name: string;
  src?: string | null;
  size?: "sm" | "md" | "lg" | "xl";
  round?: boolean;
  className?: string;
}

export function Avatar({ name, src, size = "md", round, className }: AvatarProps) {
  const initials = name.trim().slice(0, 2).toUpperCase() || "?";
  const tone = AVATAR_TONES[hashIndex(name, AVATAR_TONES.length)];
  return (
    <span
      className={cx(
        "hc-avatar",
        size !== "md" && `hc-avatar--${size}`,
        round && "hc-avatar--round",
        className,
      )}
      style={src ? undefined : { background: `${tone}22`, color: tone }}
      aria-hidden="true"
    >
      {src ? <img src={src} alt="" loading="lazy" /> : initials}
    </span>
  );
}

/* ---- empty / skeleton / spinner / progress ----------------------------- */
export function Empty({
  icon,
  title,
  description,
  action,
}: {
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="hc-empty">
      {icon ? <div className="hc-empty__icon">{icon}</div> : null}
      <div className="hc-empty__title">{title}</div>
      {description ? <div className="hc-empty__desc">{description}</div> : null}
      {action}
    </div>
  );
}

export function Skeleton({
  width = "100%",
  height = 14,
  radius,
  className,
}: {
  width?: number | string;
  height?: number | string;
  radius?: number | string;
  className?: string;
}) {
  return (
    <span
      className={cx("hc-skeleton", className)}
      style={{ display: "block", width, height, borderRadius: radius }}
      aria-hidden="true"
    />
  );
}

export function Spinner({ large }: { large?: boolean }) {
  return (
    <span
      className={cx("hc-spinner", large && "hc-spinner--lg")}
      role="status"
      aria-label={i18n.t("common.loading")}
    />
  );
}

export function Progress({ value }: { value: number }) {
  const clamped = Math.max(0, Math.min(100, value));
  return (
    <div
      className="hc-progress"
      role="progressbar"
      aria-valuenow={Math.round(clamped)}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div className="hc-progress__bar" style={{ width: `${clamped}%` }} />
    </div>
  );
}

/* ---- table ------------------------------------------------------------- */
export interface Column<T> {
  key: string;
  header: ReactNode;
  width?: number | string;
  align?: "left" | "right" | "center";
  render: (row: T, index: number) => ReactNode;
}

export interface TableProps<T> {
  columns: Column<T>[];
  rows: T[];
  rowKey: (row: T, index: number) => string;
  empty?: ReactNode;
  loading?: boolean;
  onRowClick?: (row: T) => void;
}

export function Table<T>({
  columns,
  rows,
  rowKey,
  empty,
  loading,
  onRowClick,
}: TableProps<T>) {
  if (loading) {
    return (
      <div className="hc-table-wrap" style={{ padding: 16 }}>
        <div className="hc-stack">
          <Skeleton height={18} />
          <Skeleton height={18} />
          <Skeleton height={18} />
        </div>
      </div>
    );
  }
  // Defensive: a malformed payload must not take the whole page down.
  const list = Array.isArray(rows) ? rows : [];
  if (list.length === 0) {
    return (
      <div className="hc-table-wrap">
        {empty ?? <Empty title={i18n.t("common.empty")} />}
      </div>
    );
  }
  return (
    <div className="hc-table-wrap">
      <table className="hc-table">
        <thead>
          <tr>
            {columns.map((column) => (
              <th
                key={column.key}
                style={{ width: column.width, textAlign: column.align }}
                scope="col"
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {list.map((row, index) => (
            <tr
              key={rowKey(row, index)}
              onClick={onRowClick ? () => onRowClick(row) : undefined}
              style={onRowClick ? { cursor: "pointer" } : undefined}
            >
              {columns.map((column) => (
                <td key={column.key} style={{ textAlign: column.align }}>
                  {column.render(row, index)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
