import { describe, expect, it, vi } from "vitest";

const i18nMock = vi.hoisted(() => ({
  language: "zh",
  t: (key: string, options?: { count?: number }) => {
    const count = options?.count ?? 0;
    const en: Record<string, string> = {
      "common.justNow": "just now",
      "common.minutesAgo": `${count} min ago`,
      "common.hoursAgo": `${count} h ago`,
      "common.daysAgo": `${count} d ago`,
      "common.today": "Today",
    };
    const zh: Record<string, string> = {
      "common.justNow": "刚刚",
      "common.minutesAgo": `${count} 分钟前`,
      "common.hoursAgo": `${count} 小时前`,
      "common.daysAgo": `${count} 天前`,
      "common.today": "今天",
    };
    return (i18nMock.language === "en" ? en : zh)[key] ?? key;
  },
}));
vi.mock("@/i18n", () => ({ default: i18nMock }));

import {
  formatBytes,
  formatCompact,
  formatDateTime,
  formatDuration,
  formatNumber,
  formatRelative,
  formatTime,
  truncate,
} from "@/lib/format";

describe("formatNumber / formatCompact", () => {
  it("formats numbers and handles nullish input", () => {
    expect(formatNumber(1234)).toBe("1,234");
    expect(formatNumber(null)).toBe("—");
    expect(formatNumber(Number.NaN)).toBe("—");
  });

  it("compacts thousands and millions", () => {
    expect(formatCompact(999)).toBe("999");
    expect(formatCompact(1500)).toBe("1.5k");
    expect(formatCompact(2_400_000)).toBe("2.4M");
    expect(formatCompact(undefined)).toBe("—");
  });
});

describe("formatBytes", () => {
  it("scales units", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2.0 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(formatBytes(null)).toBe("—");
  });
});

describe("formatDuration", () => {
  it("renders ms, seconds and minutes", () => {
    expect(formatDuration(320)).toBe("320 ms");
    expect(formatDuration(1500)).toBe("1.5 s");
    expect(formatDuration(65_000)).toBe("1m 5s");
    expect(formatDuration(null)).toBe("—");
  });
});

describe("formatRelative", () => {
  const now = new Date("2026-01-02T12:00:00Z").getTime();

  it("uses Chinese labels by default", () => {
    expect(formatRelative(now - 10_000, now)).toBe("刚刚");
    expect(formatRelative(now - 5 * 60_000, now)).toBe("5 分钟前");
    expect(formatRelative(now - 3 * 3_600_000, now)).toBe("3 小时前");
    expect(formatRelative(now - 2 * 86_400_000, now)).toBe("2 天前");
  });

  it("switches to English labels", () => {
    i18nMock.language = "en";
    expect(formatRelative(now - 10_000, now)).toBe("just now");
    expect(formatRelative(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(formatRelative(now - 3 * 3_600_000, now)).toBe("3 h ago");
    i18nMock.language = "zh";
  });

  it("falls back to an absolute date beyond a week", () => {
    const value = formatRelative(now - 30 * 86_400_000, now);
    expect(value).not.toContain("天前");
    expect(value).toMatch(/\d{4}/);
  });
});

describe("formatDateTime", () => {
  it("accepts seconds and milliseconds", () => {
    const seconds = 1_767_355_200; // 2026-01-02T12:00:00Z
    const fromSeconds = formatDateTime(seconds, "UTC");
    const fromMillis = formatDateTime(seconds * 1000, "UTC");
    expect(fromSeconds).toBe(fromMillis);
    expect(fromSeconds).toContain("2026");
  });

  it("returns a dash for invalid input", () => {
    expect(formatDateTime(null)).toBe("—");
    expect(formatDateTime("not-a-date")).toBe("—");
  });

  it("treats zero as missing instead of the Unix epoch", () => {
    expect(formatDateTime(0)).toBe("—");
    expect(formatRelative(0)).toBe("—");
    expect(formatTime(0)).toBe("—");
  });
});

describe("truncate", () => {
  it("keeps short strings and ellipsizes long ones", () => {
    expect(truncate("hello", 10)).toBe("hello");
    expect(truncate("hello world", 8)).toBe("hello w…");
  });
});
