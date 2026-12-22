import { afterEach, describe, expect, it, vi } from "vitest";
import { apiErrorMessage, isNotFoundApiError, parseApiError } from "./apiError";
import { isCatalogNetworkError, isNetworkFetchError } from "./networkError";
import { copyText } from "./copyText";
import { getDocKind, isEditableDoc, getEditableDocLanguage } from "./docKind";
import {
  knowledgeBasename,
  knowledgeBreadcrumb,
  knowledgeFileNameParts,
  knowledgePathParent,
  normalizeKnowledgePath,
} from "./knowledgePath";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("API error helpers", () => {
  it("parses structured envelopes and embedded JSON", () => {
    const structured = Object.assign(new Error("denied"), { code: "FORBIDDEN", details: { reason: "policy" } });
    expect(parseApiError(structured)?.code).toBe("FORBIDDEN");
    const embedded = new Error('HTTP 400: {"error":{"code":"BAD_INPUT","message":"invalid"}}');
    expect(parseApiError(embedded)).toMatchObject({ code: "BAD_INPUT", message: "invalid" });
    expect(parseApiError("plain")).toBeNull();
  });

  it("formats user-facing errors with fallbacks", () => {
    expect(apiErrorMessage(Object.assign(new Error("x"), { code: "NOT_FOUND" }), "fallback")).toBe("x");
    expect(apiErrorMessage(undefined, "fallback")).toBe("fallback");
    expect(isNotFoundApiError(Object.assign(new Error("x"), { code: "NOT_FOUND" }))).toBe(true);
    expect(isNotFoundApiError(new Error("HTTP 404"))).toBe(true);
  });

  it("detects browser network failures separately from API errors", () => {
    expect(isNetworkFetchError(new TypeError("Failed to fetch"))).toBe(true);
    expect(isNetworkFetchError(new Error("HTTP 500"))).toBe(false);
    expect(
      isCatalogNetworkError(Object.assign(new Error("no catalog"), { code: "NETWORK_ERROR" }), "NETWORK_ERROR"),
    ).toBe(true);
  });
});

describe("clipboard", () => {
  it("uses the legacy textarea path when the async API is unavailable", async () => {
    const exec = vi.fn(() => true);
    Object.defineProperty(document, "execCommand", { value: exec, configurable: true });
    vi.stubGlobal("navigator", { ...navigator, clipboard: undefined });
    await expect(copyText("hello")).resolves.toBe(true);
    expect(exec).toHaveBeenCalledWith("copy");
  });

  it("does nothing for empty text", async () => {
    await expect(copyText("")).resolves.toBe(false);
  });
});

describe("document classification", () => {
  it("recognises rich formats and editable docs", () => {
    expect(getDocKind("a/report.pdf")).toBe("pdf");
    expect(getDocKind("a/report.docx")).toBe("word");
    expect(getDocKind("a/sheet.xlsx")).toBe("excel");
    expect(getDocKind("a/slides.pptx")).toBe("pptx");
    expect(getDocKind("a/readme.md")).toBeNull();
    expect(isEditableDoc("a/report.docx")).toBe(true);
    expect(getEditableDocLanguage("a/report.docx")).toBe("markdown");
  });
});

describe("knowledge paths", () => {
  it("normalises paths and rejects traversal", () => {
    expect(normalizeKnowledgePath("a\\b/./c")).toBe("a/b/c");
    expect(() => normalizeKnowledgePath("../secret")).toThrow("invalid knowledge path");
    expect(knowledgeBasename("a/b/c.txt")).toBe("c.txt");
    expect(knowledgeFileNameParts("a/b/c.txt")).toEqual({ stem: "c", suffix: ".txt" });
    expect(knowledgePathParent("a/b/c.txt")).toBe("a/b");
    expect(knowledgeBreadcrumb("a/b", "root").map((item) => item.path)).toEqual(["", "a", "a/b"]);
  });
});
