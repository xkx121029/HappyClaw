import { describe, expect, it } from "vitest";
import {
  isDirectKnowledgeChild,
  joinKnowledgePath,
  knowledgeBasename,
  knowledgeBreadcrumb,
  knowledgeFileNameParts,
  knowledgePathParent,
  normalizeKnowledgePath,
} from "./knowledgePath";

describe("normalizeKnowledgePath", () => {
  it("converts backslashes to forward slashes and trims segments", () => {
    expect(normalizeKnowledgePath("  docs \\ guides \\ intro.md  ")).toBe("docs/guides/intro.md");
  });

  it("drops empty segments and dot segments", () => {
    expect(normalizeKnowledgePath("/docs//./guides/")).toBe("docs/guides");
  });

  it("rejects parent traversal", () => {
    expect(() => normalizeKnowledgePath("docs/../secret")).toThrow("invalid knowledge path");
    expect(() => normalizeKnowledgePath("..")).toThrow("invalid knowledge path");
  });

  it("handles empty input", () => {
    expect(normalizeKnowledgePath(null)).toBe("");
    expect(normalizeKnowledgePath(undefined)).toBe("");
    expect(normalizeKnowledgePath("")).toBe("");
  });
});

describe("knowledgeBasename", () => {
  it("returns the last segment", () => {
    expect(knowledgeBasename("docs/guides/intro.md")).toBe("intro.md");
    expect(knowledgeBasename("intro.md")).toBe("intro.md");
  });

  it("returns empty for an empty path", () => {
    expect(knowledgeBasename("")).toBe("");
  });
});

describe("knowledgeFileNameParts", () => {
  it("splits a dotted filename at the last dot", () => {
    expect(knowledgeFileNameParts("docs/report.v2.docx")).toEqual({
      stem: "report.v2",
      suffix: ".docx",
    });
  });

  it("keeps dotfiles as a whole stem", () => {
    expect(knowledgeFileNameParts(".env")).toEqual({ stem: ".env", suffix: "" });
  });

  it("handles files without a suffix", () => {
    expect(knowledgeFileNameParts("README")).toEqual({ stem: "README", suffix: "" });
  });
});

describe("knowledgePathParent", () => {
  it("returns empty for a root-level file", () => {
    expect(knowledgePathParent("intro.md")).toBe("");
  });

  it("returns the parent folder for nested files", () => {
    expect(knowledgePathParent("docs/guides/intro.md")).toBe("docs/guides");
    expect(knowledgePathParent("docs/intro.md")).toBe("docs");
  });
});

describe("joinKnowledgePath", () => {
  it("joins a prefix and a filename", () => {
    expect(joinKnowledgePath("docs/guides", "intro.md")).toBe("docs/guides/intro.md");
  });

  it("uses only the basename of a nested child", () => {
    expect(joinKnowledgePath("docs", "tmp/intro.md")).toBe("docs/intro.md");
  });

  it("handles an empty prefix", () => {
    expect(joinKnowledgePath("", "intro.md")).toBe("intro.md");
  });

  it("returns the prefix when the child is empty", () => {
    expect(joinKnowledgePath("docs", "")).toBe("docs");
  });
});

describe("isDirectKnowledgeChild", () => {
  it("detects immediate children", () => {
    expect(isDirectKnowledgeChild("docs/intro.md", "docs")).toBe(true);
    expect(isDirectKnowledgeChild("intro.md", "")).toBe(true);
  });

  it("rejects grandchildren", () => {
    expect(isDirectKnowledgeChild("docs/guides/intro.md", "docs")).toBe(false);
  });

  it("rejects the prefix itself and unrelated paths", () => {
    expect(isDirectKnowledgeChild("docs", "docs")).toBe(false);
    expect(isDirectKnowledgeChild("guides/intro.md", "docs")).toBe(false);
    expect(isDirectKnowledgeChild("", "")).toBe(false);
  });
});

describe("knowledgeBreadcrumb", () => {
  it("returns only the root for an empty prefix", () => {
    expect(knowledgeBreadcrumb("", "全部知识")).toEqual([{ label: "全部知识", path: "" }]);
  });

  it("builds cumulative segment paths", () => {
    expect(knowledgeBreadcrumb("docs/guides", "root")).toEqual([
      { label: "root", path: "" },
      { label: "docs", path: "docs" },
      { label: "guides", path: "docs/guides" },
    ]);
  });
});
