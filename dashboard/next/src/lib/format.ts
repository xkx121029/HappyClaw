import i18n from "@/i18n";

function isEnglish(): boolean {
  return i18n.language === "en";
}

function locale(): string {
  return isEnglish() ? "en-US" : "zh-CN";
}

const numberFormat = new Intl.NumberFormat("zh-CN");

export function formatNumber(value: number | null | undefined): string {
  if (value == null || Number.isNaN(value)) return "—";
  return numberFormat.format(value);
}

export function formatCompact(value: number | null | undefined): string {
  if (value == null || Number.isNaN(value)) return "—";
  if (Math.abs(value) < 1000) return String(value);
  if (Math.abs(value) < 1_000_000) return `${(value / 1000).toFixed(1)}k`;
  return `${(value / 1_000_000).toFixed(1)}M`;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || Number.isNaN(bytes)) return "—";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value.toFixed(value >= 10 ? 0 : 1)} ${units[index]}`;
}

export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || Number.isNaN(ms)) return "—";
  if (ms < 1000) return `${Math.round(ms)} ms`;
  const seconds = ms / 1000;
  if (seconds < 60) return `${seconds.toFixed(1)} s`;
  const minutes = Math.floor(seconds / 60);
  const rest = Math.round(seconds % 60);
  return `${minutes}m ${rest}s`;
}

function toDate(value: number | string | Date): Date {
  if (value instanceof Date) return value;
  if (typeof value === "number") {
    // Server timestamps are seconds in some endpoints and milliseconds in others.
    return new Date(value < 1e12 ? value * 1000 : value);
  }
  return new Date(value);
}

/** `0` and `""` mean "no timestamp" in the API, not the Unix epoch. */
function isMissing(value: number | string | Date | null | undefined): boolean {
  return value == null || value === 0 || value === "";
}

export function formatDateTime(
  value: number | string | Date | null | undefined,
  timeZone?: string,
): string {
  if (isMissing(value)) return "—";
  const date = toDate(value as number | string | Date);
  if (Number.isNaN(date.getTime())) return "—";
  try {
    return new Intl.DateTimeFormat(locale(), {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    }).format(date);
  } catch {
    return date.toLocaleString();
  }
}

export function formatTime(
  value: number | string | Date | null | undefined,
  timeZone?: string,
): string {
  if (isMissing(value)) return "—";
  const date = toDate(value as number | string | Date);
  if (Number.isNaN(date.getTime())) return "—";
  try {
    return new Intl.DateTimeFormat(locale(), {
      timeZone,
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    }).format(date);
  } catch {
    return date.toLocaleTimeString();
  }
}

export function formatRelative(
  value: number | string | Date | null | undefined,
  now = Date.now(),
): string {
  if (isMissing(value)) return "—";
  const date = toDate(value as number | string | Date);
  const diff = now - date.getTime();
  if (Number.isNaN(diff)) return "—";
  const abs = Math.abs(diff);
  const minute = 60_000;
  const hour = 60 * minute;
  const day = 24 * hour;
  const en = isEnglish();
  if (abs < minute) return en ? "just now" : "刚刚";
  if (abs < hour) {
    const n = Math.round(abs / minute);
    return en ? `${n} min ago` : `${n} 分钟前`;
  }
  if (abs < day) {
    const n = Math.round(abs / hour);
    return en ? `${n} h ago` : `${n} 小时前`;
  }
  if (abs < 7 * day) {
    const n = Math.round(abs / day);
    return en ? `${n} d ago` : `${n} 天前`;
  }
  return formatDateTime(date);
}

export function formatDayLabel(value: number | string | Date): string {
  if (isMissing(value)) return "—";
  const date = toDate(value);
  const today = new Date();
  const sameDay =
    date.getFullYear() === today.getFullYear() &&
    date.getMonth() === today.getMonth() &&
    date.getDate() === today.getDate();
  if (sameDay) return isEnglish() ? "Today" : "今天";
  return new Intl.DateTimeFormat(locale(), { month: "long", day: "numeric" }).format(date);
}

export function truncate(value: string, max: number): string {
  if (value.length <= max) return value;
  return `${value.slice(0, max - 1)}…`;
}
