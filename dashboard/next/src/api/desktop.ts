import { request, requestStream } from "./client";

export interface DesktopStatus {
  ok: boolean;
  desktop_supported: boolean;
  setup_state: string;
  platform: string;
  display: string | null;
  reason: string;
  install_script: string;
  start_command: string;
  geometry: string;
  permissions_needed: string[];
  vnc_localhost_only?: boolean | null;
  active_sessions?: number;
  session_limit?: number;
  native_capture?: boolean;
}

interface SseFrame {
  done?: boolean;
  success?: boolean;
  log?: string;
  error?: string;
}

/** Drain a desktop install/uninstall SSE stream into log lines. */
async function streamDesktop(
  path: string,
  onLog: (line: string) => void,
  onDone: (success: boolean) => void,
  signal?: AbortSignal,
): Promise<void> {
  try {
    const { body } = await requestStream(path, { method: "POST", signal });
    const reader = body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split("\n");
      buffer = lines.pop() ?? "";
      for (const line of lines) {
        if (!line.startsWith("data:")) continue;
        const raw = line.slice(5).trim();
        if (!raw) continue;
        try {
          const frame = JSON.parse(raw) as SseFrame;
          if (frame.log !== undefined) onLog(frame.log);
          if (frame.error) onLog(frame.error);
          if (frame.done) {
            onDone(Boolean(frame.success));
            return;
          }
        } catch {
          /* ignore partial frames */
        }
      }
    }
    onDone(false);
  } catch {
    onDone(false);
  }
}

export const desktopApi = {
  status: () => request<DesktopStatus>("/desktop/status"),
  setGeometry: (geometry: string) =>
    request<{ ok: boolean; geometry: string; width: number; height: number }>(
      "/desktop/geometry",
      { method: "POST", json: { geometry } },
    ),
  install: (onLog: (line: string) => void, onDone: (success: boolean) => void) =>
    streamDesktop("/desktop/install", onLog, onDone),
  uninstall: (onLog: (line: string) => void, onDone: (success: boolean) => void) =>
    streamDesktop("/desktop/uninstall", onLog, onDone),
};
