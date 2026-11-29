import { getApiUrl } from "./config";
import {
  isLocalDesktopUser,
  registerDeviceSession,
  renewDesktopSession,
} from "./desktopSession";
import i18n from "../i18n";
import { mobileCredentialHeaders } from "../utils/mobileEndpoint";

const AUTH_TOKEN_KEY = "auth_token";
/** sessionStorage handoff for SSO redirects / popups (default = remember). */
const AUTH_REMEMBER_PREF_KEY = "auth_remember_pref";

/**
 * Fired when the session is no longer valid. Cancelable: a listener inside the
 * React tree calls ``preventDefault()`` to route to /login itself, which keeps
 * the SPA alive instead of tearing the document down mid-render.
 */
export const UNAUTHORIZED_EVENT = "happyclaw:unauthorized";
/** Fired when an agent-scoped API request is forbidden. */
export const FORBIDDEN_EVENT = "happyclaw:forbidden";

/** Response header used by the server for JWT sliding renewal. */
export const ACCESS_TOKEN_RESPONSE_HEADER = "X-HappyClaw-Access-Token";

/** Quiet error thrown when setup lockdown blocks a non-wizard API call. */
export class SetupRequiredError extends Error {
  constructor() {
    super("Setup required");
    this.name = "SetupRequiredError";
  }
}

/** Session flag: backend reported no admin yet (setup lockdown active). */
let _setupRequiredKnown = false;

/** Mark that first-run setup is still required (skips further locked APIs). */
export function markSetupRequired(): void {
  _setupRequiredKnown = true;
}

/** Clear the setup-lockdown short-circuit (after admin exists / login). */
export function clearSetupRequired(): void {
  _setupRequiredKnown = false;
}

/** Whether this tab already knows setup lockdown is active. */
export function isSetupRequiredKnown(): boolean {
  return _setupRequiredKnown;
}

/** Stash the login-page "remember me" choice for SSO redirects / popups. */
export function setRememberLoginPreference(remember: boolean): void {
  sessionStorage.setItem(AUTH_REMEMBER_PREF_KEY, remember ? "1" : "0");
}

/** Read the stashed remember preference (defaults to true). */
export function getRememberLoginPreference(): boolean {
  return sessionStorage.getItem(AUTH_REMEMBER_PREF_KEY) !== "0";
}

/**
 * Whether the current token is session-only (not "remember me").
 * Session-only tokens live in ``sessionStorage`` so a new tab does not
 * share — or erase — another tab's login.
 */
export function isSessionOnlyAuth(): boolean {
  return (
    sessionStorage.getItem(AUTH_TOKEN_KEY) != null &&
    localStorage.getItem(AUTH_TOKEN_KEY) == null
  );
}

/**
 * Save JWT token. When ``remember`` is false the token is kept in
 * ``sessionStorage`` (cleared when the tab/window closes). SSO popups must
 * post the token back to the opener — ``sessionStorage`` is not shared.
 */
export function setAuthToken(token: string, remember: boolean = true) {
  if (remember) {
    localStorage.setItem(AUTH_TOKEN_KEY, token);
    sessionStorage.removeItem(AUTH_TOKEN_KEY);
  } else {
    sessionStorage.setItem(AUTH_TOKEN_KEY, token);
    localStorage.removeItem(AUTH_TOKEN_KEY);
  }
  clearSetupRequired();
}

/** Get JWT token from localStorage or (session-only) sessionStorage. */
export function getAuthToken(): string {
  return (
    localStorage.getItem(AUTH_TOKEN_KEY) ||
    sessionStorage.getItem(AUTH_TOKEN_KEY) ||
    ""
  );
}

/** Remove JWT token from both storages. */
export function clearAuthToken() {
  localStorage.removeItem(AUTH_TOKEN_KEY);
  sessionStorage.removeItem(AUTH_TOKEN_KEY);
  sessionStorage.removeItem(AUTH_REMEMBER_PREF_KEY);
  localStorage.removeItem("happyclaw:active-agent");
  setActiveAgentId(null);
}

/** Persist a sliding-renewed access token from an API response, if present. */
export function applyRenewedAccessToken(response: Response): void {
  const renewed = response.headers.get(ACCESS_TOKEN_RESPONSE_HEADER);
  if (renewed) {
    setAuthToken(renewed, !isSessionOnlyAuth());
  }
}

let _redirectingToSetup = false;

/**
 * Hard-redirect once when the backend reports the wizard isn't done.
 * The flag prevents N parallel API calls from each issuing a navigate.
 */
function handleSetupRequired(): void {
  markSetupRequired();
  if (_redirectingToSetup) return;
  // Already on a public bootstrap route — a 503 from a background prefetch
  // must not reload the page or we loop forever.
  const path = window.location.pathname;
  if (
    path.startsWith("/setup") ||
    path.startsWith("/login") ||
    path.startsWith("/invite")
  ) {
    return;
  }
  _redirectingToSetup = true;
  // Full reload drops any in-flight React state.
  window.location.replace("/setup");
}

/** Wizard endpoints stay reachable while lockdown is active. */
function isSetupApiPath(path: string): boolean {
  return path === "/setup/status" || path.startsWith("/setup/");
}

/**
 * Skip the network when this tab already knows setup lockdown is on.
 * Avoids stampeding ``/api/agents`` etc. after the first 503 / status probe.
 */
function assertNotSetupLocked(path: string): void {
  if (_setupRequiredKnown && !isSetupApiPath(path)) {
    handleSetupRequired();
    throw new SetupRequiredError();
  }
}

/**
 * Inspect a response for the lockdown signal (503 + body
 * `{setup_required: true}`) and trigger a one-shot navigate to /setup.
 *
 * Returns ``true`` when the response matched and the caller should
 * abort the normal success/error path. The wizard's own ``/setup/*``
 * calls are exempt to avoid redirect loops.
 */
async function check503ForSetupRequired(
  path: string,
  response: Response,
): Promise<boolean> {
  if (response.status !== 503) return false;
  let body: unknown = null;
  try {
    body = await response.clone().json();
  } catch {
    /* not JSON — fall through to the standard error path. */
    return false;
  }
  if (
    body &&
    typeof body === "object" &&
    (body as Record<string, unknown>).setup_required === true
  ) {
    markSetupRequired();
    clearAuthToken();
    if (!isSetupApiPath(path)) {
      handleSetupRequired();
    }
    return true;
  }
  return false;
}

/**
 * Active agent id — populated by ``AgentProvider`` in ``context/AgentContext.tsx``
 * whenever the user picks a new agent in the top-bar switcher. Stored at
 * module scope so plain functions like ``request()`` can read it without
 * threading a context through every call site.
 *
 * The value is ALSO mirrored to ``localStorage["happyclaw:active-agent"]`` by
 * the provider — but the source of truth at request time is this variable
 * so reactions stay synchronous.
 */
let activeAgentId: string | null = null;

/** Setter used by AgentProvider; also clears when ``null``. */
export function setActiveAgentId(id: string | null) {
  activeAgentId = id;
}

/** Read the active agent id (e.g. from non-React code). */
export function getActiveAgentId(): string | null {
  return activeAgentId;
}

/**
 * Optional ``X-HappyClaw-Agent-Id`` for caller-opted header tunnels (composer
 * GETs, connector lists). Do not auto-attach these on settings pages.
 */
export function bridgeAgentHeaders(
  agentId?: string | null,
): Record<string, string> | undefined {
  const id = (agentId ?? "").trim();
  if (!id) return undefined;
  return { "X-HappyClaw-Agent-Id": id };
}

/**
 * Decide whether a request path is "agent-scoped" — i.e. talking to a
 * concrete agent's resource — and therefore should carry the
 * ``X-HappyClaw-Agent-Id`` header. Health, admin, auth, setup, providers, and
 * personas don't need it.
 *
 * Composer / knowledge / browser host GETs are NOT auto-scoped: those
 * settings pages must keep talking to this instance. Callers that need a
 * remote hop pass ``bridgeAgentHeaders(agentId)`` explicitly.
 */
function isAgentScopedPath(path: string): boolean {
  // Match `/agents/<id>/...` (one trailing segment after the id).
  // The path passed to request() is stripped of the /api prefix.
  if (/^\/agents\/[^/]+(\/|$)/.test(path)) return true;
  // MBTI endpoints that read/write the active agent's persona config.
  if (/^\/mbti\//.test(path)) return true;
  if (path === "/cron/settings") return true;
  if (path === "/subagent-catalog" || path.startsWith("/subagent-catalog/")) {
    return true;
  }
  return false;
}

function buildHeaders(path: string, extra?: HeadersInit): HeadersInit {
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    "Accept-Language": i18n.language?.startsWith("zh") ? "zh" : "en",
  };

  // Apply the global JWT first; the caller's `extra` (including a
  // wizard token) can still override it below.
  const token = getAuthToken();
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }

  // Connected phone clients attach the server's optional access credential.
  Object.assign(headers, mobileCredentialHeaders());

  // Caller-supplied headers win — needed so the setup wizard can pass
  // its short-TTL Bearer without being stomped by a stale localStorage
  // JWT.
  if (extra) {
    const extraEntries =
      extra instanceof Headers
        ? Array.from(extra.entries())
        : Array.isArray(extra)
        ? extra
        : Object.entries(extra);
    for (const [k, v] of extraEntries) {
      headers[k] = String(v);
    }
  }

  if (
    activeAgentId &&
    isAgentScopedPath(path) &&
    !headers["X-HappyClaw-Agent-Id"]
  ) {
    headers["X-HappyClaw-Agent-Id"] = activeAgentId;
  }

  return headers;
}

/**
 * Build auth-only headers (no Content-Type — let the browser set it for FormData).
 */
function buildAuthHeaders(path: string): Record<string, string> {
  const headers: Record<string, string> = {
    "Accept-Language": i18n.language?.startsWith("zh") ? "zh" : "en",
  };
  const token = getAuthToken();
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  Object.assign(headers, mobileCredentialHeaders());
  if (
    activeAgentId &&
    isAgentScopedPath(path) &&
    !headers["X-HappyClaw-Agent-Id"]
  ) {
    headers["X-HappyClaw-Agent-Id"] = activeAgentId;
  }
  return headers;
}

let _redirectingToLogin = false;

/** 401 codes that mean this HappyClaw session is no longer valid. */
const SESSION_UNAUTHORIZED_CODES = new Set(["AUTH_FAILED", "TOKEN_EXPIRED"]);

/**
 * 单人本机模式没有登录页。会话失效时不再整页跳转，只广播事件让调用方
 * 展示可读错误；避免用户正在看的页面被刷新掉。
 */
function handleUnauthorized(): void {
  if (_redirectingToLogin) return;
  _redirectingToLogin = true;
  window.dispatchEvent(new CustomEvent(UNAUTHORIZED_EVENT, { cancelable: true }));
  // 同一个页面继续用旧 token 重试没有意义，但也不需要踢回登录页。
  window.setTimeout(() => {
    _redirectingToLogin = false;
  }, 3000);
}

/**
 * Handle 401 responses: clear token, redirect to login, and throw.
 * Shared by request(), requestBlob(), and requestUpload().
 */
async function errorCodeOf(response: Response): Promise<string | undefined> {
  try {
    const body = (await response.clone().json()) as {
      error?: { code?: string };
    };
    const code = body?.error?.code;
    return typeof code === "string" && code.trim() ? code : undefined;
  } catch {
    return undefined;
  }
}

async function throwIfUnauthorized(
  path: string,
  response: Response,
): Promise<void> {
  if (response.status !== 401 || path.startsWith("/auth/")) {
    return;
  }
  const code = await errorCodeOf(response);
  // Business 401s (peer login, etc.) are not a dead local session.
  if (
    code &&
    !SESSION_UNAUTHORIZED_CODES.has(code) &&
    !path.startsWith("/setup/")
  ) {
    return;
  }
  clearAuthToken();
  handleUnauthorized();
  // 单人模式没有登录页；给调用方一条中文可执行信息，而不是裸的英文 401。
  let message = i18n.t(
    "errors.sessionExpired",
    "本机连接已失效：请点击「重新连接」刷新页面；如果仍然失败，请确认本机服务正在运行。",
  );
  if (path.startsWith("/setup/")) {
    try {
      const body = (await response.clone().json()) as {
        error?: { message?: string };
      };
      if (body?.error?.message) {
        message = body.error.message;
      }
    } catch {
      /* keep generic message */
    }
  }
  throw new Error(message);
}

/**
 * Retry a 401 once with a JWT minted by the desktop shell.
 *
 * A desktop user has no password to type, so an expired session used to be a
 * dead end. The shell holds a device credential and can issue a new token; on
 * the web this returns null immediately and the caller falls through to the
 * ordinary login redirect.
 */
async function retryWithDesktopSession(
  path: string,
  url: string,
  options: RequestInit,
  response: Response,
): Promise<Response | null> {
  if (response.status !== 401) return null;
  // A rejected login is a credential problem, not an expired session.
  if (path.startsWith("/auth/login") || path.startsWith("/auth/device/")) {
    return null;
  }
  // Business 401s (peer login, setup guards) would only be retried in vain.
  const code = await errorCodeOf(response);
  if (code && !SESSION_UNAUTHORIZED_CODES.has(code)) return null;
  const current = getAuthToken();
  // A password account's expired token must land on the login page. Only the
  // desktop local user is renewed in place.
  if (current && !isLocalDesktopUser(current)) return null;
  const issued = await renewDesktopSession();
  if (!issued?.access_token || !isLocalDesktopUser(issued.access_token)) {
    return null;
  }
  setAuthToken(issued.access_token, !isSessionOnlyAuth());
  return fetch(url, {
    ...options,
    headers: buildHeaders(path, options.headers),
  });
}

/**
 * Failed HTTP response with the payload already parsed.
 *
 * ``message`` is safe to show: either the server's own ``error.message`` or a
 * localized, actionable fallback. ``code`` / ``details`` stay available so
 * ``parseApiError()`` can still map known business codes to translations.
 */
export class ApiHttpError extends Error {
  readonly status: number;
  readonly code?: string;
  readonly details?: Record<string, unknown>;

  constructor(
    status: number,
    message: string,
    code?: string,
    details?: Record<string, unknown>,
  ) {
    super(message);
    this.name = "ApiHttpError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

function httpFallbackMessage(status: number): string {
  if (status === 400) return i18n.t("errors.badRequest", "请求参数有误（400），请检查填写内容后重试。");
  if (status === 403) return i18n.t("errors.forbidden", "没有权限执行这个操作（403）。");
  if (status === 404) return i18n.t("errors.notFound", "没有找到对应的内容（404），它可能已被删除或移动。");
  if (status === 429) return i18n.t("errors.tooManyRequests", "操作太频繁（429），请稍等几秒再试。");
  if (status === 502 || status === 503 || status === 504) {
    return i18n.t(
      "errors.serviceUnavailable",
      "本机服务暂时不可用（{{status}}），请稍等几秒后重试。",
      { status },
    );
  }
  if (status >= 500) {
    return i18n.t(
      "errors.serverError",
      "本机服务处理请求时出错（{{status}}），请重试；如果持续失败，请确认本机服务正在运行。",
      { status },
    );
  }
  return i18n.t("errors.requestFailed", "请求失败（{{status}}），请稍后重试。", {
    status,
  });
}

interface ApiErrorEnvelope {
  error?: {
    code?: string;
    message?: string;
    details?: Record<string, unknown>;
  };
  detail?: unknown;
  message?: string;
}

/**
 * Build a displayable error from a failed response.
 *
 * Only a JSON envelope's own ``error.message`` is trusted as user copy — plain
 * gateway text such as ``Internal Server Error`` is replaced by a localized
 * fallback instead of leaking English internals into the UI.
 */
async function buildHttpError(response: Response): Promise<ApiHttpError> {
  const fallback = httpFallbackMessage(response.status);
  let serverMessage: string | undefined;
  let code: string | undefined;
  let details: Record<string, unknown> | undefined;

  const text = await response.text().catch(() => "");
  if (text) {
    try {
      const body = JSON.parse(text) as ApiErrorEnvelope;
      const envelope = body?.error;
      if (envelope && typeof envelope === "object") {
        if (typeof envelope.message === "string" && envelope.message.trim()) {
          serverMessage = envelope.message.trim();
        }
        if (typeof envelope.code === "string" && envelope.code.trim()) {
          code = envelope.code;
        }
        if (envelope.details && typeof envelope.details === "object") {
          details = envelope.details;
        }
      } else if (typeof body?.detail === "string" && body.detail.trim()) {
        serverMessage = body.detail.trim();
      } else if (typeof body?.message === "string" && body.message.trim()) {
        serverMessage = body.message.trim();
      }
    } catch {
      // Non-JSON bodies are intentionally ignored: they tend to be gateway
      // status lines or HTML, neither of which helps the user.
    }
  }

  return new ApiHttpError(
    response.status,
    serverMessage ?? fallback,
    code,
    details,
  );
}

export async function request<T = unknown>(
  path: string,
  options: RequestInit = {},
): Promise<T> {
  assertNotSetupLocked(path);

  const url = getApiUrl(path);

  const headers = buildHeaders(path, options.headers);

  let response = await fetch(url, {
    ...options,
    headers,
  });

  const retried = await retryWithDesktopSession(path, url, options, response);
  if (retried) response = retried;

  if (await check503ForSetupRequired(path, response)) {
    throw new SetupRequiredError();
  }

  await throwIfUnauthorized(path, response);
  applyRenewedAccessToken(response);
  // Desktop: bind the shell's device credential the first chance we get, so the
  // next cold start can renew instead of landing on /login.
  if (response.ok) void registerDeviceSession(getAuthToken());

  if (!response.ok) {
    if (response.status === 403 && isAgentScopedPath(path)) {
      window.dispatchEvent(
        new CustomEvent(FORBIDDEN_EVENT, { detail: { path } }),
      );
    }
    throw await buildHttpError(response);
  }

  if (response.status === 204) {
    return undefined as T;
  }

  const contentType = response.headers.get("content-type") || "";
  if (!contentType.includes("application/json")) {
    return (await response.text()) as unknown as T;
  }

  return (await response.json()) as T;
}

/**
 * Download a binary resource as a Blob.
 *
 * ``onProgress`` (when the server sends ``Content-Length``) streams the body
 * and reports ``(loaded, total)`` in bytes — used by the PDF preview's
 * download progress bar.
 */
export async function requestBlob(
  path: string,
  options: RequestInit = {},
  onProgress?: (loaded: number, total: number) => void,
): Promise<Blob> {
  assertNotSetupLocked(path);

  const url = getApiUrl(path);
  const headers = buildAuthHeaders(path);
  const response = await fetch(url, {
    ...options,
    headers: { ...headers, ...(options.headers as Record<string, string>) },
  });

  if (await check503ForSetupRequired(path, response)) {
    throw new SetupRequiredError();
  }

  await throwIfUnauthorized(path, response);
  applyRenewedAccessToken(response);

  if (!response.ok) {
    throw await buildHttpError(response);
  }

  const total = Number(response.headers.get("content-length")) || 0;
  if (onProgress && total > 0 && response.body) {
    const reader = response.body.getReader();
    const chunks: BlobPart[] = [];
    let loaded = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value) {
        chunks.push(value as unknown as BlobPart);
        loaded += value.byteLength;
        onProgress(loaded, total);
      }
    }
    return new Blob(chunks);
  }

  return response.blob();
}

/**
 * Authenticated GET that only checks success — cancels the body without
 * buffering it (existence probes for large workspace files).
 */
export async function probeAuthResource(
  path: string,
  options: RequestInit = {},
): Promise<void> {
  assertNotSetupLocked(path);

  const url = getApiUrl(path);
  const headers = buildAuthHeaders(path);
  const response = await fetch(url, {
    ...options,
    headers: { ...headers, ...(options.headers as Record<string, string>) },
  });

  if (await check503ForSetupRequired(path, response)) {
    throw new SetupRequiredError();
  }

  await throwIfUnauthorized(path, response);
  applyRenewedAccessToken(response);

  if (!response.ok) {
    throw await buildHttpError(response);
  }

  try {
    await response.body?.cancel();
  } catch {
    /* ignore cancel failures */
  }
}

/**
 * POST JSON and hand back the response body as a byte stream (chunked TTS).
 * Mirrors requestBlob()'s auth/setup/401 handling but never buffers.
 */
export async function requestStream(
  path: string,
  options: RequestInit = {},
): Promise<{ contentType: string; body: ReadableStream<Uint8Array> }> {
  assertNotSetupLocked(path);

  const url = getApiUrl(path);
  const headers = buildAuthHeaders(path);
  const response = await fetch(url, {
    ...options,
    headers: { ...headers, ...(options.headers as Record<string, string>) },
  });

  if (await check503ForSetupRequired(path, response)) {
    throw new SetupRequiredError();
  }

  await throwIfUnauthorized(path, response);
  applyRenewedAccessToken(response);

  if (!response.ok) {
    throw await buildHttpError(response);
  }

  if (!response.body) {
    throw new Error(
      i18n.t(
        "errors.invalidResponse",
        "本机服务返回了无法解析的数据，请重试；如果持续出现，请更新到最新版本。",
      ),
    );
  }

  return {
    contentType: response.headers.get("content-type") || "",
    body: response.body,
  };
}

export type UploadProgressHandler = (percent: number) => void;

/**
 * Upload a FormData payload (no explicit Content-Type — browser handles boundary).
 * Uses XMLHttpRequest so callers can report upload progress.
 */
export async function requestUpload<T = unknown>(
  path: string,
  body: FormData,
  options: RequestInit = {},
  onProgress?: UploadProgressHandler,
): Promise<T> {
  assertNotSetupLocked(path);

  const url = getApiUrl(path);
  const headers = buildAuthHeaders(path);
  const method = options.method ?? "POST";

  return new Promise<T>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open(method, url);

    for (const [key, value] of Object.entries(headers)) {
      xhr.setRequestHeader(key, value);
    }
    if (options.headers) {
      const extraEntries =
        options.headers instanceof Headers
          ? Array.from(options.headers.entries())
          : Array.isArray(options.headers)
          ? options.headers
          : Object.entries(options.headers);
      for (const [k, v] of extraEntries) {
        xhr.setRequestHeader(k, String(v));
      }
    }

    if (onProgress) {
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable && event.total > 0) {
          onProgress(Math.round((event.loaded / event.total) * 100));
        }
      };
    }

    if (options.signal) {
      if (options.signal.aborted) {
        reject(new DOMException("The operation was aborted.", "AbortError"));
        return;
      }
      options.signal.addEventListener(
        "abort",
        () => {
          xhr.abort();
        },
        { once: true },
      );
    }

    xhr.onload = () => {
      void (async () => {
        const status = xhr.status;
        const responseText = xhr.responseText;
        const responseHeaders = new Headers();
        const renewed = xhr.getResponseHeader(ACCESS_TOKEN_RESPONSE_HEADER);
        if (renewed) {
          responseHeaders.set(ACCESS_TOKEN_RESPONSE_HEADER, renewed);
        }
        const response = new Response(responseText, {
          status,
          headers: responseHeaders,
        });

        if (await check503ForSetupRequired(path, response)) {
          reject(new SetupRequiredError());
          return;
        }

        try {
          await throwIfUnauthorized(path, response);
        } catch (err) {
          reject(err);
          return;
        }

        applyRenewedAccessToken(response);

        if (!response.ok) {
          // Same shape as request() so parseApiError() can read the error envelope.
          reject(await buildHttpError(response));
          return;
        }

        try {
          resolve((await response.json()) as T);
        } catch {
          reject(
            new ApiHttpError(
              status,
              i18n.t(
                "errors.invalidResponse",
                "本机服务返回了无法解析的数据，请重试；如果持续出现，请更新到最新版本。",
              ),
            ),
          );
        }
      })();
    };

    xhr.onerror = () =>
      reject(
        new ApiHttpError(
          0,
          i18n.t(
            "errors.networkError",
            "无法连接本机服务：请确认服务正在运行，或检查网络后重试。",
          ),
          "NETWORK_ERROR",
        ),
      );
    xhr.onabort = () =>
      reject(new DOMException("The operation was aborted.", "AbortError"));

    xhr.send(body);
  });
}
