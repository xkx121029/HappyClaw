import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import {
  apiErrorMessage,
  isNotFoundApiError,
  parseApiError,
  probeErrorMessage,
  wsStreamErrorMessage,
} from "./apiError";

/** Minimal i18next-compatible translator: known keys resolve, unknown keys echo. */
function makeT(messages: Record<string, string> = {}): TFunction {
  return ((key: string) => messages[key] ?? key) as unknown as TFunction;
}

describe("parseApiError", () => {
  it("returns null for non-Error values", () => {
    expect(parseApiError(null)).toBeNull();
    expect(parseApiError("boom")).toBeNull();
    expect(parseApiError({ code: "X" })).toBeNull();
  });

  it("reads structured code and details from request() errors", () => {
    const error = Object.assign(new Error("server said no"), {
      code: "RATE_LIMITED",
      details: { retry_after: 3 },
    });
    expect(parseApiError(error)).toEqual({
      code: "RATE_LIMITED",
      message: "server said no",
      details: { retry_after: 3 },
    });
  });

  it("ignores blank structured codes and falls back to the message envelope", () => {
    const error = Object.assign(new Error('prefix {"error":{"code":"NOT_FOUND","message":"gone"}}'), {
      code: "   ",
    });
    expect(parseApiError(error)).toEqual({ code: "NOT_FOUND", message: "gone", details: undefined });
  });

  it("drops non-object details from structured errors", () => {
    const error = Object.assign(new Error("x"), { code: "E", details: "nope" });
    expect(parseApiError(error)?.details).toBeUndefined();
  });

  it("parses an error envelope embedded in the message", () => {
    const error = new Error('HTTP 400 - {"error":{"code":"BAD_INPUT","message":"bad"}}');
    expect(parseApiError(error)).toEqual({
      code: "BAD_INPUT",
      message: "bad",
      details: undefined,
    });
  });

  it("parses a FastAPI detail string", () => {
    expect(parseApiError(new Error('500 - {"detail":"internal failure"}'))).toEqual({
      message: "internal failure",
      code: undefined,
      details: undefined,
    });
  });

  it("parses a generic message field", () => {
    expect(parseApiError(new Error('oops {"message":"something failed"}'))).toEqual({
      message: "something failed",
      code: undefined,
      details: undefined,
    });
  });

  it("returns null when no JSON object is present", () => {
    expect(parseApiError(new Error("plain failure"))).toBeNull();
  });

  it("returns null for malformed JSON", () => {
    expect(parseApiError(new Error('x {"error": broken}'))).toBeNull();
  });
});

describe("isNotFoundApiError", () => {
  it("recognizes structured NOT_FOUND codes", () => {
    for (const code of ["NOT_FOUND", "KNOWLEDGE_NOT_FOUND", "SKILL_PACKAGE_NOT_FOUND"]) {
      expect(isNotFoundApiError(Object.assign(new Error("x"), { code }))).toBe(true);
    }
  });

  it("recognizes 404 and not-found text", () => {
    expect(isNotFoundApiError(new Error("HTTP 404"))).toBe(true);
    expect(isNotFoundApiError(new Error("resource not found"))).toBe(true);
    expect(isNotFoundApiError("404")).toBe(true);
  });

  it("does not treat other errors as not-found", () => {
    expect(isNotFoundApiError(new Error("permission denied"))).toBe(false);
    expect(isNotFoundApiError(Object.assign(new Error("x"), { code: "FORBIDDEN" }))).toBe(false);
    expect(isNotFoundApiError(null)).toBe(false);
  });
});

describe("apiErrorMessage", () => {
  const t = makeT({
    "apiErrors.RATE_LIMITED": "请求太频繁，请稍后再试。",
    "apiErrors.BAD_INPUT": "输入有误。",
  });

  it("prefers a localized code message", () => {
    const error = Object.assign(new Error(""), { code: "RATE_LIMITED" });
    expect(apiErrorMessage(error, "fallback", t)).toBe("请求太频繁，请稍后再试。");
  });

  it("appends a reason from details", () => {
    const error = Object.assign(new Error("raw"), {
      code: "RATE_LIMITED",
      details: { reason: "请 5 秒后再试" },
    });
    expect(apiErrorMessage(error, "fallback", t)).toBe("请求太频繁，请稍后再试：请 5 秒后再试");
  });

  it("uses a richer server message over the generic localized copy", () => {
    const error = Object.assign(new Error("字段 email 格式错误"), { code: "BAD_INPUT" });
    expect(apiErrorMessage(error, "fallback", t)).toBe("字段 email 格式错误");
  });

  it("falls back to the parsed message when no translator is given", () => {
    const error = new Error('HTTP 500 - {"detail":"backend exploded"}');
    expect(apiErrorMessage(error, "fallback")).toBe("backend exploded");
  });

  it("strips the status prefix from plain request errors", () => {
    expect(apiErrorMessage(new Error("HTTP 502 - Bad Gateway"), "fallback")).toBe("Bad Gateway");
  });

  it("handles plain string errors from WebSocket callbacks", () => {
    expect(apiErrorMessage("socket closed", "fallback")).toBe("socket closed");
  });

  it("uses the fallback for empty or unknown errors", () => {
    expect(apiErrorMessage(new Error("   "), "fallback")).toBe("fallback");
    expect(apiErrorMessage(undefined, "fallback")).toBe("fallback");
  });
});

describe("probeErrorMessage", () => {
  const t = makeT({ "apiErrors.NETWORK": "无法连接目录服务。" });

  it("prefers the localized error_code", () => {
    expect(probeErrorMessage({ error: "raw", error_code: "NETWORK" }, "fallback", t)).toBe(
      "无法连接目录服务。",
    );
  });

  it("uses the raw error when the code has no translation", () => {
    expect(probeErrorMessage({ error: "boom", error_code: "UNKNOWN" }, "fallback", t)).toBe("boom");
  });

  it("falls back when there is no error text", () => {
    expect(probeErrorMessage({}, "fallback", t)).toBe("fallback");
  });
});

describe("wsStreamErrorMessage", () => {
  const t = makeT({ "apiErrors.STREAM_FAILED": "流式连接中断。" });

  it("prefers a localized code with details", () => {
    expect(
      wsStreamErrorMessage({ code: "STREAM_FAILED", message: "raw" }, "fallback", t),
    ).toBe("流式连接中断。");
  });

  it("uses the message when the code is untranslated", () => {
    expect(wsStreamErrorMessage({ code: "OTHER", message: "raw" }, "fallback", t)).toBe("raw");
  });

  it("falls back when the message is blank", () => {
    expect(wsStreamErrorMessage({ message: "  " }, "fallback", t)).toBe("fallback");
  });
});
