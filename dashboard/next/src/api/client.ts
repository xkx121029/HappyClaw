/**
 * HTTP transport for the console.
 *
 * One place owns: base URL derivation, locale header, agent scoping, the
 * `{error:{code,message,details}}` envelope, and the 503 setup lockdown.
 * Feature modules only describe paths and payloads.
 */

import i18n from "@/i18n";

const API_PREFIX = "/api";

/** Same-origin by default; honours a sub-path deploy (`VITE_BASE_PATH`). */
function apiOrigin(): string {
  const base = import.meta.env.BASE_URL || "/";
  return base === "/" ? "" : base.replace(/\/$/, "");
}

export function getApiUrl(path: string): string {
  const normalized = path.startsWith("/") ? path : `/${path}`;
  return `${apiOrigin()}${API_PREFIX}${normalized}`;
}

export function getWsUrl(path: string, params?: Record<string, string>): string {
  const normalized = path.startsWith("/") ? path : `/${path}`;
  const query = new URLSearchParams(params);
  const qs = query.toString();
  const httpUrl = `${apiOrigin()}${API_PREFIX}${normalized}${qs ? `?${qs}` : ""}`;
  if (httpUrl.startsWith("http://")) return httpUrl.replace("http://", "ws://");
  if (httpUrl.startsWith("https://")) return httpUrl.replace("https://", "wss://");
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  return `${protocol}//${window.location.host}${httpUrl}`;
}

/* ---- errors ------------------------------------------------------------ */
export class ApiError extends Error {
  readonly status: number;
  readonly code?: string;
  readonly details?: unknown;

  constructor(status: number, message: string, code?: string, details?: unknown) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export class SetupRequiredError extends Error {
  constructor() {
    super("SETUP_REQUIRED");
    this.name = "SetupRequiredError";
  }
}

export const UNAUTHORIZED_EVENT = "hc:unauthorized";
export const FORBIDDEN_EVENT = "hc:forbidden";

/* ---- auth / scoping ---------------------------------------------------- */
let authToken: string | null = null;
let activeAgentId: string | null = null;

export function setAuthToken(token: string | null): void {
  authToken = token;
}

export function getAuthToken(): string | null {
  return authToken;
}

export function setActiveAgentId(id: string | null): void {
  activeAgentId = id;
}

export function getActiveAgentId(): string | null {
  return activeAgentId;
}

function isAgentScopedPath(path: string): boolean {
  return (
    /^\/agents\/[^/]+/.test(path) ||
    path.startsWith("/mbti/") ||
    path.startsWith("/cron/settings") ||
    path.startsWith("/subagent-catalog")
  );
}

function currentLocale(): string {
  const lang = document.documentElement.lang || navigator.language || "zh";
  return lang.toLowerCase().startsWith("en") ? "en" : "zh";
}

function buildHeaders(path: string, extra?: HeadersInit): Headers {
  const headers = new Headers(extra);
  if (!headers.has("Content-Type")) headers.set("Content-Type", "application/json");
  headers.set("Accept-Language", currentLocale());
  if (authToken) headers.set("Authorization", `Bearer ${authToken}`);
  if (isAgentScopedPath(path) && activeAgentId) {
    headers.set("X-HappyClaw-Agent-Id", activeAgentId);
  }
  return headers;
}

/* ---- setup lockdown ---------------------------------------------------- */
let setupRequired = false;

export function markSetupRequired(): void {
  setupRequired = true;
}

export function clearSetupRequired(): void {
  setupRequired = false;
}

export function isSetupRequired(): boolean {
  return setupRequired;
}

/* ---- envelope ---------------------------------------------------------- */
interface ErrorEnvelope {
  error?: { code?: string; message?: string; details?: unknown };
  detail?: unknown;
  message?: string;
}

function fallbackMessage(status: number): string {
  if (status === 400) return i18n.t("api.status400");
  if (status === 403) return i18n.t("api.status403");
  if (status === 404) return i18n.t("api.status404");
  if (status === 409) return i18n.t("api.status409");
  if (status === 429) return i18n.t("api.status429");
  if (status >= 500) return i18n.t("api.status500");
  return i18n.t("api.requestFailed", { status });
}

async function toApiError(response: Response): Promise<ApiError> {
  let body: ErrorEnvelope | null = null;
  try {
    body = (await response.json()) as ErrorEnvelope;
  } catch {
    body = null;
  }
  const code = body?.error?.code;
  const message =
    (typeof body?.error?.message === "string" && body.error.message.trim()) ||
    (typeof body?.message === "string" && body.message.trim()) ||
    (typeof body?.detail === "string" && body.detail.trim()) ||
    fallbackMessage(response.status);
  return new ApiError(response.status, message, code, body?.error?.details);
}

/* ---- request ----------------------------------------------------------- */
export interface RequestOptions extends Omit<RequestInit, "body"> {
  body?: BodyInit | null;
  json?: unknown;
  signal?: AbortSignal;
}

export async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { json, body, headers, ...rest } = options;
  if (setupRequired && !path.startsWith("/setup")) {
    throw new SetupRequiredError();
  }
  const response = await fetch(getApiUrl(path), {
    ...rest,
    headers: buildHeaders(path, headers),
    body: json !== undefined ? JSON.stringify(json) : body,
  });

  if (response.status === 503) {
    let payload: { setup_required?: boolean } | null = null;
    try {
      payload = (await response.clone().json()) as { setup_required?: boolean };
    } catch {
      payload = null;
    }
    if (payload?.setup_required) {
      markSetupRequired();
      throw new SetupRequiredError();
    }
  }

  if (response.status === 401) {
    window.dispatchEvent(new CustomEvent(UNAUTHORIZED_EVENT));
  }
  if (response.status === 403 && isAgentScopedPath(path)) {
    window.dispatchEvent(new CustomEvent(FORBIDDEN_EVENT));
  }

  if (!response.ok) throw await toApiError(response);
  if (response.status === 204) return undefined as T;

  const contentType = response.headers.get("Content-Type") || "";
  if (contentType.includes("application/json")) {
    return (await response.json()) as T;
  }
  return (await response.text()) as unknown as T;
}

export async function requestBlob(
  path: string,
  options: RequestOptions = {},
): Promise<Blob> {
  const { json, body, headers, ...rest } = options;
  const response = await fetch(getApiUrl(path), {
    ...rest,
    headers: buildHeaders(path, headers),
    body: json !== undefined ? JSON.stringify(json) : body,
  });
  if (!response.ok) throw await toApiError(response);
  return response.blob();
}

export async function requestStream(
  path: string,
  options: RequestOptions = {},
): Promise<{ contentType: string; body: ReadableStream<Uint8Array> }> {
  const { json, body, headers, ...rest } = options;
  const response = await fetch(getApiUrl(path), {
    ...rest,
    headers: buildHeaders(path, headers),
    body: json !== undefined ? JSON.stringify(json) : body,
  });
  if (!response.ok) throw await toApiError(response);
  if (!response.body) throw new ApiError(response.status, i18n.t("api.streamEmpty"));
  return {
    contentType: response.headers.get("Content-Type") || "",
    body: response.body,
  };
}

export interface UploadOptions {
  onProgress?: (percent: number) => void;
  signal?: AbortSignal;
}

export function requestUpload<T>(
  path: string,
  form: FormData,
  options: UploadOptions = {},
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", getApiUrl(path));
    xhr.setRequestHeader("Accept-Language", currentLocale());
    if (authToken) xhr.setRequestHeader("Authorization", `Bearer ${authToken}`);
    if (isAgentScopedPath(path) && activeAgentId) {
      xhr.setRequestHeader("X-HappyClaw-Agent-Id", activeAgentId);
    }
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable && options.onProgress) {
        options.onProgress(Math.round((event.loaded / event.total) * 100));
      }
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          resolve(xhr.responseText ? (JSON.parse(xhr.responseText) as T) : (undefined as T));
        } catch {
          resolve(xhr.responseText as unknown as T);
        }
        return;
      }
      let message = fallbackMessage(xhr.status);
      let code: string | undefined;
      try {
        const parsed = JSON.parse(xhr.responseText) as ErrorEnvelope;
        message = parsed.error?.message || parsed.message || message;
        code = parsed.error?.code;
      } catch {
        /* keep fallback */
      }
      reject(new ApiError(xhr.status, message, code));
    };
    xhr.onerror = () => reject(new ApiError(0, i18n.t("api.network")));
    xhr.onabort = () => reject(new ApiError(0, i18n.t("api.uploadCanceled")));
    options.signal?.addEventListener("abort", () => xhr.abort(), { once: true });
    xhr.send(form);
  });
}

/* ---- websocket --------------------------------------------------------- */
export interface SocketHandlers {
  onMessage: (data: unknown) => void;
  onOpen?: () => void;
  onClose?: (event: CloseEvent) => void;
  onError?: () => void;
}

export interface SocketHandle {
  send: (payload: unknown) => void;
  close: () => void;
  readonly readyState: number;
}

/**
 * Reconnecting WebSocket. Exponential backoff capped at 15s; close codes
 * 4403/4404 are terminal (auth / not found) and never retried.
 */
export function openSocket(
  path: string,
  params: Record<string, string>,
  handlers: SocketHandlers,
): SocketHandle {
  let socket: WebSocket | null = null;
  let attempt = 0;
  let closedByUser = false;
  let retryTimer: number | undefined;

  const connect = () => {
    socket = new WebSocket(getWsUrl(path, params));
    socket.onopen = () => {
      attempt = 0;
      handlers.onOpen?.();
    };
    socket.onmessage = (event) => {
      try {
        handlers.onMessage(JSON.parse(event.data as string));
      } catch {
        handlers.onMessage(event.data);
      }
    };
    socket.onerror = () => handlers.onError?.();
    socket.onclose = (event) => {
      handlers.onClose?.(event);
      if (closedByUser || event.code === 4403 || event.code === 4404) return;
      attempt += 1;
      const delay = Math.min(1000 * 2 ** (attempt - 1), 15000);
      retryTimer = window.setTimeout(connect, delay);
    };
  };

  connect();

  return {
    send(payload: unknown) {
      if (socket && socket.readyState === WebSocket.OPEN) {
        socket.send(typeof payload === "string" ? payload : JSON.stringify(payload));
      }
    },
    close() {
      closedByUser = true;
      window.clearTimeout(retryTimer);
      socket?.close();
    },
    get readyState() {
      return socket?.readyState ?? WebSocket.CLOSED;
    },
  };
}
