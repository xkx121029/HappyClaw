import { readFileSync, readdirSync, statSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const SRC = path.resolve(process.cwd(), "next/src");

function sourceFiles(dir = SRC, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const full = path.join(dir, name);
    if (statSync(full).isDirectory()) {
      sourceFiles(full, out);
    } else if (/\.(ts|tsx|css)$/.test(name) && !name.includes(".test.")) {
      out.push(full);
    }
  }
  return out;
}

const FILES = sourceFiles();

describe("next dependency boundary", () => {
  it("does not import antd, antd-style or @ant-design", () => {
    const offenders: string[] = [];
    const pattern = /from\s+["'](?:antd|antd-style|@ant-design\/[^"']+)["']/;
    for (const file of FILES) {
      for (const [index, line] of readFileSync(file, "utf8").split("\n").entries()) {
        if (pattern.test(line)) offenders.push(`${path.relative(SRC, file)}:${index + 1}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("does not import legacy Less modules", () => {
    const offenders: string[] = [];
    const pattern = /(?:from|import)\s+["'][^"']+\.less["']/;
    for (const file of FILES) {
      for (const [index, line] of readFileSync(file, "utf8").split("\n").entries()) {
        if (pattern.test(line)) offenders.push(`${path.relative(SRC, file)}:${index + 1}`);
      }
    }
    expect(offenders).toEqual([]);
  });

  it("does not reference the legacy dashboard/src tree", () => {
    const offenders: string[] = [];
    for (const file of FILES) {
      for (const [index, line] of readFileSync(file, "utf8").split("\n").entries()) {
        if (/dashboard\/src|\.\.\/\.\.\/src\//.test(line)) {
          offenders.push(`${path.relative(SRC, file)}:${index + 1}`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  it("uses hc design tokens rather than raw antd token names", () => {
    const offenders: string[] = [];
    const pattern = /\b(?:colorPrimary|borderRadiusLG|fontSizeLG)\b/;
    for (const file of FILES) {
      if (!file.endsWith(".css")) continue;
      for (const [index, line] of readFileSync(file, "utf8").split("\n").entries()) {
        if (pattern.test(line)) offenders.push(`${path.relative(SRC, file)}:${index + 1}`);
      }
    }
    expect(offenders).toEqual([]);
  });
});
