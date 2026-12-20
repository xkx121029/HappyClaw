import { useSyncExternalStore } from "react";
import { AlertCircle, CheckCircle2, Info, TriangleAlert, X } from "lucide-react";
import i18n from "@/i18n";
import { IconButton } from "./Button";

export type ToastTone = "success" | "error" | "info" | "warning";

interface ToastItem {
  id: number;
  tone: ToastTone;
  message: string;
}

let items: ToastItem[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

function emit(): void {
  for (const listener of listeners) listener();
}

function push(tone: ToastTone, message: string, ttl = 3600): number {
  const id = nextId++;
  items = [...items, { id, tone, message }];
  emit();
  window.setTimeout(() => dismiss(id), ttl);
  return id;
}

export function dismiss(id: number): void {
  const next = items.filter((item) => item.id !== id);
  if (next.length === items.length) return;
  items = next;
  emit();
}

export const toast = {
  success: (message: string) => push("success", message),
  error: (message: string) => push("error", message, 5200),
  info: (message: string) => push("info", message),
  warning: (message: string) => push("warning", message, 4600),
  dismiss,
};

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function getSnapshot(): ToastItem[] {
  return items;
}

const ICONS = {
  success: CheckCircle2,
  error: AlertCircle,
  info: Info,
  warning: TriangleAlert,
} as const;

export function ToastViewport() {
  const list = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
  if (list.length === 0) return null;
  return (
    <div
      className="hc-toast-viewport"
      role="region"
      aria-live="polite"
      aria-label={i18n.t("shell.notifications")}
    >
      {list.map((item) => {
        const Icon = ICONS[item.tone];
        return (
          <div
            key={item.id}
            className={`hc-toast hc-toast--${item.tone}`}
            role={item.tone === "error" ? "alert" : "status"}
          >
            <span className="hc-toast__icon">
              <Icon size={16} />
            </span>
            <span className="hc-grow">{item.message}</span>
            <IconButton
              label={i18n.t("common.close")}
              size="sm"
              icon={<X size={14} />}
              onClick={() => dismiss(item.id)}
            />
          </div>
        );
      })}
    </div>
  );
}
