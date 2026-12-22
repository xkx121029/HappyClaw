import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  ApiError,
  FORBIDDEN_EVENT,
  SetupRequiredError,
  UNAUTHORIZED_EVENT,
  clearSetupRequired,
  getActiveAgentId,
  getApiUrl,
  getAuthToken,
  getWsUrl,
  isSetupRequired,
  markSetupRequired,
  request,
  setActiveAgentId,
  setAuthToken,
} from "./client";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

beforeEach(() => {
  setAuthToken(null);
  setActiveAgentId(null);
  clearSetupRequired();
  document.documentElement.lang = "zh-CN";
});

afterEach(() => {
  vi.unstubAllGlobals();
  setAuthToken(null);
  setActiveAgentId(null);
  clearSetupRequired();
});

describe("URL helpers", () => {
  it("builds same-origin API URLs", () => {
    expect(getApiUrl("/agents")).toBe("/api/agents");
    expect(getApiUrl("agents")).toBe("/api/agents");
  });

  it("builds WebSocket URLs from the current location", () => {
    expect(getWsUrl("/events/stream")).toBe(`ws://${window.location.host}/api/events/stream`);
  });

  it("appends query parameters to WebSocket URLs", () => {
    expect(getWsUrl("/events/stream", { token: "abc", thread: "t1" })).toBe(
      `ws://${window.location.host}/api/events/stream?token=abc&thread=t1`,
    );
  });
});

describe("auth and scoping state", () => {
  it("stores and clears the auth token", () => {
    setAuthToken("tok");
    expect(getAuthToken()).toBe("tok");
    setAuthToken(null);
    expect(getAuthToken()).toBeNull();
  });

  it("stores and clears the active agent id", () => {
    setActiveAgentId("main");
    expect(getActiveAgentId()).toBe("main");
    setActiveAgentId(null);
    expect(getActiveAgentId()).toBeNull();
  });
});

describe("setup lockdown", () => {
  it("tracks setup-required state", () => {
    expect(isSetupRequired()).toBe(false);
    markSetupRequired();
    expect(isSetupRequired()).toBe(true);
    clearSetupRequired();
    expect(isSetupRequired()).toBe(false);
  });

  it("blocks non-setup requests while setup is required", async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    markSetupRequired();
    await expect(request("/agents")).rejects.toBeInstanceOf(SetupRequiredError);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("still allows setup endpoints while locked down", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(jsonResponse({ ok: true })));
    markSetupRequired();
    await expect(request("/setup/status")).resolves.toEqual({ ok: true });
  });
});

describe("request headers and envelope", () => {
  it("sends auth, locale and agent-scope headers", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ ok: true }));
    vi.stubGlobal("fetch", fetchMock);
    setAuthToken("secret");
    setActiveAgentId("agent-7");
    document.documentElement.lang = "en";
    await request("/agents/agent-7/chat");
    const headers = fetchMock.mock.calls[0][1].headers as Headers;
    expect(headers.get("Authorization")).toBe("Bearer secret");
    expect(headers.get("Accept-Language")).toBe("en");
    expect(headers.get("X-HappyClaw-Agent-Id")).toBe("agent-7");
    expect(headers.get("Content-Type")).toBe("application/json");
  });

  it("does not scope unrelated paths to the active agent", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ ok: true }));
    vi.stubGlobal("fetch", fetchMock);
    setActiveAgentId("agent-7");
    await request("/plugins");
    const headers = fetchMock.mock.calls[0][1].headers as Headers;
    expect(headers.has("X-HappyClaw-Agent-Id")).toBe(false);
  });

  it("serializes a json body", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse({ ok: true }));
    vi.stubGlobal("fetch", fetchMock);
    await request("/agents", { method: "POST", json: { name: "x" } });
    expect(fetchMock.mock.calls[0][1].body).toBe('{"name":"x"}');
  });

  it("constructs ApiError from the error envelope", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(
        jsonResponse({ error: { code: "BAD", message: "wrong", details: { field: "x" } } }, 400),
      ),
    );
    await expect(request("/agents")).rejects.toMatchObject({
      name: "ApiError",
      status: 400,
      code: "BAD",
      message: "wrong",
    });
  });

  it("returns undefined for a 204 response", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(null, { status: 204 })));
    await expect(request("/agents/x", { method: "DELETE" })).resolves.toBeUndefined();
  });

  it("returns text for non-JSON responses", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("plain text")));
    await expect(request("/agents/x/raw")).resolves.toBe("plain text");
  });

  it("dispatches the unauthorized event on 401", async () => {
    const listener = vi.fn();
    window.addEventListener(UNAUTHORIZED_EVENT, listener);
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(jsonResponse({}, 401)));
    await expect(request("/agents")).rejects.toBeInstanceOf(ApiError);
    expect(listener).toHaveBeenCalledTimes(1);
    window.removeEventListener(UNAUTHORIZED_EVENT, listener);
  });

  it("dispatches the forbidden event on scoped 403", async () => {
    const listener = vi.fn();
    window.addEventListener(FORBIDDEN_EVENT, listener);
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(jsonResponse({}, 503)));
    // 503 with setup_required triggers lockdown instead; use a plain 403 for scope.
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(jsonResponse({}, 403)));
    await expect(request("/agents/x")).rejects.toBeInstanceOf(ApiError);
    expect(listener).toHaveBeenCalledTimes(1);
    window.removeEventListener(FORBIDDEN_EVENT, listener);
  });

  it("enters lockdown on a 503 setup_required response", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(jsonResponse({ setup_required: true }, 503)),
    );
    await expect(request("/agents")).rejects.toBeInstanceOf(SetupRequiredError);
    expect(isSetupRequired()).toBe(true);
  });
});
