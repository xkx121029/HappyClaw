/**
 * Locale parity guard.
 *
 * `zh.json` is the source of truth and `en.json` must mirror it: a missing key
 * falls back to the Chinese copy inside an English UI, and a missing
 * `{{placeholder}}` silently renders the literal braces. Both are invisible in
 * review, so they are asserted here.
 */

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const LOCALES = resolve(process.cwd(), "src/locales");

type Bundle = Record<string, unknown>;

function load(locale: "zh" | "en"): Bundle {
  return JSON.parse(
    readFileSync(resolve(LOCALES, `${locale}.json`), "utf8"),
  ) as Bundle;
}

function flatten(bundle: Bundle, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [key, value] of Object.entries(bundle)) {
    const path = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object" && !Array.isArray(value)) {
      for (const [nested, leaf] of flatten(value as Bundle, path)) {
        out.set(nested, leaf);
      }
    } else if (typeof value === "string") {
      out.set(path, value);
    }
  }
  return out;
}

function placeholders(value: string): string[] {
  return [...value.matchAll(/\{\{(\w+)\}\}/g)]
    .map((match) => match[1])
    .sort();
}

describe("locale bundles", () => {
  const zh = flatten(load("zh"));
  const en = flatten(load("en"));

  it("en.json mirrors every zh.json key", () => {
    const missing = [...zh.keys()].filter((key) => !en.has(key));
    expect(missing).toEqual([]);
  });

  it("zh.json does not lag behind en.json", () => {
    const extra = [...en.keys()].filter((key) => !zh.has(key));
    expect(extra).toEqual([]);
  });

  it("every translated string keeps the same {{placeholders}}", () => {
    const offenders: string[] = [];
    for (const [key, zhValue] of zh) {
      const enValue = en.get(key);
      if (enValue === undefined) continue;
      const expected = placeholders(zhValue);
      const actual = placeholders(enValue);
      if (expected.join(",") !== actual.join(",")) {
        offenders.push(
          `${key}: zh=[${expected.join(",")}] en=[${actual.join(",")}]`,
        );
      }
    }
    expect(offenders.slice(0, 20)).toEqual([]);
  });

  it("no user-visible string is empty", () => {
    const offenders: string[] = [];
    for (const [locale, bundle] of [
      ["zh", zh],
      ["en", en],
    ] as const) {
      for (const [key, value] of bundle) {
        if (!value.trim()) offenders.push(`${locale}:${key}`);
      }
    }
    expect(offenders.slice(0, 20)).toEqual([]);
  });
});
