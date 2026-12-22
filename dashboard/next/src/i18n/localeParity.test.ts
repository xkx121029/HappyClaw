import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { en } from "./en";
import { zh } from "./zh";

function flatten(value: unknown, prefix = ""): string[] {
  if (!value || typeof value !== "object") return [prefix];
  return Object.entries(value as Record<string, unknown>).flatMap(([key, child]) =>
    flatten(child, prefix ? `${prefix}.${key}` : key),
  );
}

const SRC = path.resolve(process.cwd(), "next/src");

function sourceFiles(dir = SRC, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) {
      if (name === "i18n") continue;
      sourceFiles(full, out);
    } else if (/\.(ts|tsx|css)$/.test(name) && !name.includes(".test.")) {
      out.push(full);
    }
  }
  return out;
}

describe("locale parity", () => {
  it("keeps zh and en key sets identical", () => {
    const zhKeys = flatten(zh).sort();
    const enKeys = flatten(en).sort();
    expect(enKeys).toEqual(zhKeys);
    expect(zhKeys.length).toBeGreaterThan(400);
  });

  it("has no hardcoded Chinese outside the locale files", () => {
    const offenders: string[] = [];
    const han = /[\u4e00-\u9fff]/;
    for (const file of sourceFiles()) {
      for (const [index, line] of readFileSync(file, "utf8").split("\n").entries()) {
        if (han.test(line)) offenders.push(`${path.relative(SRC, file)}:${index + 1}: ${line.trim()}`);
      }
    }
    expect(offenders).toEqual([]);
  });
});
