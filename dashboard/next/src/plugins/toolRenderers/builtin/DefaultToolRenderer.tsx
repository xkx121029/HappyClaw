import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Wrench } from "lucide-react";
import { Tag } from "@/ui";
import type { ToolRenderProps } from "../types";

function pretty(value: unknown): string {
  if (value === undefined || value === null || value === "") return "";
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (!trimmed) return "";
    try {
      return JSON.stringify(JSON.parse(trimmed), null, 2);
    } catch {
      return value;
    }
  }
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

/**
 * First-party fallback renderer: a compact collapsible tool card.
 *
 * Rebuilt for the new console (the legacy version pulled antd and the whole
 * Chat Less bundle into first paint). Plugin renderers registered through
 * ``host.registerRenderer`` take precedence over this default.
 */
export function DefaultToolRenderer({
  toolName,
  displayName,
  status,
  args,
  data,
  textFallback,
  output,
  isStreaming,
}: ToolRenderProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const label = displayName || toolName || "tool";
  const running = status === "running" || isStreaming;

  const argsText = useMemo(() => pretty(args), [args]);
  const resultText = useMemo(() => {
    if (textFallback) return textFallback;
    if (data !== undefined && data !== null) return pretty(data);
    if (output) return pretty(output);
    return "";
  }, [data, output, textFallback]);

  return (
    <div
      className={`hc-toolcard${open ? " hc-toolcard--open" : ""}`}
      data-tool-name={toolName}
    >
      <button
        type="button"
        className="hc-toolcard__summary"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <ChevronRight
          size={12}
          className="hc-toolcard__chevron"
          style={{ transform: open ? "rotate(90deg)" : undefined }}
        />
        <Wrench size={12} />
        <span className="hc-toolcard__name">{label}</span>
        {argsText ? (
          <span className="hc-toolcard__args hc-truncate">{argsText}</span>
        ) : (
          <span className="hc-grow" />
        )}
        <Tag tone={running ? "warning" : status === "error" ? "danger" : "success"}>
          {running
            ? t("toolUi.running")
            : status === "error"
              ? t("toolUi.error")
              : t("toolUi.done")}
        </Tag>
      </button>
      {open ? (
        <div className="hc-toolcard__body">
          {argsText ? (
            <div className="hc-toolcard__section">
              <div className="hc-toolcard__label">{t("toolUi.args")}</div>
              <pre className="hc-toolcard__pre">{argsText}</pre>
            </div>
          ) : null}
          {resultText ? (
            <div className="hc-toolcard__section">
              <div className="hc-toolcard__label">{t("toolUi.result")}</div>
              <pre className="hc-toolcard__pre">{resultText}</pre>
            </div>
          ) : running ? (
            <div className="hc-toolcard__note">{t("toolUi.runningHint")}</div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
