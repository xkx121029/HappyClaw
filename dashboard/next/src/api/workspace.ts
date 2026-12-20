import { getApiUrl, request, requestBlob, requestUpload } from "./client";

const enc = encodeURIComponent;

export interface FileNode {
  name: string;
  path: string;
  type: "file" | "dir";
  size?: number;
  modified_at?: number;
  children?: FileNode[];
}

export interface FileContent {
  path: string;
  content: string;
  encoding?: string;
  size?: number;
  truncated?: boolean;
}

function threadQuery(threadId?: string | null): string {
  return threadId ? `&thread_id=${enc(threadId)}` : "";
}

export const workspaceApi = {
  tree: (agentId: string, path = ".", threadId?: string | null) =>
    request<FileNode[]>(
      `/agents/${enc(agentId)}/workspace/tree?path=${enc(path)}${threadQuery(threadId)}`,
    ),
  readFile: (agentId: string, path: string, threadId?: string | null) =>
    request<FileContent>(
      `/agents/${enc(agentId)}/workspace/file?path=${enc(path)}${threadQuery(threadId)}`,
    ),
  saveFile: (agentId: string, path: string, content: string, threadId?: string | null) =>
    request<{ ok: boolean }>(
      `/agents/${enc(agentId)}/workspace/file?path=${enc(path)}${threadQuery(threadId)}`,
      { method: "PUT", json: { path, content } },
    ),
  deleteFile: (agentId: string, path: string, threadId?: string | null) =>
    request<void>(
      `/agents/${enc(agentId)}/workspace/file?path=${enc(path)}${threadQuery(threadId)}`,
      { method: "DELETE" },
    ),
  mkdir: (agentId: string, path: string, threadId?: string | null) =>
    request<{ path: string }>(
      `/agents/${enc(agentId)}/workspace/mkdir?path=${enc(path)}${threadQuery(threadId)}`,
      { method: "POST" },
    ),
  move: (agentId: string, path: string, destination: string, threadId?: string | null) =>
    request<{ path: string }>(
      `/agents/${enc(agentId)}/workspace/move?path=${enc(path)}${threadQuery(threadId)}`,
      { method: "POST", json: { destination } },
    ),
  upload: (agentId: string, file: File, path = ".", threadId?: string | null) => {
    const form = new FormData();
    form.append("file", file);
    return requestUpload<{ path: string }>(
      `/agents/${enc(agentId)}/workspace/upload?path=${enc(path)}${threadQuery(threadId)}`,
      form,
    );
  },
  download: (agentId: string, path: string, threadId?: string | null) =>
    requestBlob(
      `/agents/${enc(agentId)}/workspace/download?path=${enc(path)}${threadQuery(threadId)}`,
    ),
  mediaUrl: (agentId: string, path: string, threadId?: string | null) =>
    getApiUrl(
      `/agents/${enc(agentId)}/workspace/download?path=${enc(path)}${threadQuery(threadId)}`,
    ),
  terminalContext: (agentId: string) =>
    request<{ cwd?: string; shell?: string }>(`/agents/${enc(agentId)}/terminal/context`),
};

export interface TerminalHandlers {
  onData: (data: string) => void;
  onExit?: (code?: number) => void;
  onReady?: () => void;
}

export function openTerminal(
  agentId: string,
  handlers: TerminalHandlers,
): { send: (data: string) => void; resize: (cols: number, rows: number) => void; close: () => void } {
  const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
  const url = `${protocol}//${window.location.host}${getApiUrl(
    `/agents/${enc(agentId)}/terminal/ws`,
  )}`;
  const socket = new WebSocket(url);
  socket.onopen = () => handlers.onReady?.();
  socket.onmessage = (event) => {
    try {
      const payload = JSON.parse(event.data as string) as {
        type?: string;
        data?: string;
        code?: number;
      };
      if (payload.type === "exit") {
        handlers.onExit?.(payload.code);
        return;
      }
      if (typeof payload.data === "string") handlers.onData(payload.data);
    } catch {
      handlers.onData(String(event.data));
    }
  };
  return {
    send(data: string) {
      if (socket.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ type: "input", data }));
      }
    },
    resize(cols: number, rows: number) {
      if (socket.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify({ type: "resize", cols, rows }));
      }
    },
    close() {
      socket.close();
    },
  };
}
